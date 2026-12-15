//! Issuing commands, and raising events from inside one.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind, FieldValue, Issue, Path};

use super::{Into, Writer};
use crate::names::{aggregate_kind, c_field, c_member_name, c_name, event_kind};

impl<'g, 'a> Writer<'g, 'a> {
    /// Issues a command on an aggregate, given as a value or by its identity.
    pub fn issue(&mut self, value: &Expr, issue: &Issue, ty: &Type, into: Into<'_>) -> String {
        let meaning = self.gen.facts.meaning(value.id).cloned();

        let (aggregate, by_identity) = match meaning {
            Some(Meaning::IssueOnValue(aggregate)) => (aggregate, false),
            Some(Meaning::IssueByIdentity(aggregate)) => (aggregate, true),
            _ => return "0".to_string(),
        };

        let command = c_member_name(&aggregate, &issue.command.name);
        let parameters = self.gen.command_parameters(&aggregate, &issue.command.name);
        let aggregate_type = Type::Named(aggregate.clone());
        let label = format!("{}.{}", aggregate.name, issue.command.name);

        if !by_identity {
            let target = self.value(&issue.target, &aggregate_type);
            let mut passed = vec![format!("&{target}")];
            passed.extend(self.pass_all(&issue.arguments, &parameters, &label));
            return self.call_to(&command, passed, ty, into);
        }

        let ExprKind::Call(_, identity) = &issue.target.kind else {
            return "0".to_string();
        };

        let identity_type = self.gen.model.identity_of(&aggregate);

        let identity = identity
            .first()
            .map_or("0".to_string(), |a| self.value(&a.value, &identity_type));

        let Some(repository) = self.gen.model.repository_for(&aggregate) else {
            return "0".to_string();
        };

        let Some((find, save)) = self.gen.model.find_and_save(&repository) else {
            return "0".to_string();
        };

        let find = c_member_name(&repository, &find.name);
        let save = c_member_name(&repository, &save.name);
        let changed_type = Type::result(aggregate_type, Type::Errors(Vec::new()));
        let found = self.temp(&changed_type);
        let changed = self.temp(&changed_type);
        let result = self.place_for(ty, into);

        self.line(format!("{find}({identity}, &{found});"));
        self.open(format!("if (!{found}.ok)"));
        self.line(format!("{result}.ok = 0;"));
        self.line(format!("{result}.error = {found}.error;"));
        self.close();
        self.open("else");

        let mut passed = vec![format!("&{found}.value")];
        passed.extend(self.pass_all(&issue.arguments, &parameters, &label));
        passed.push(format!("&{changed}"));
        self.line(format!("{command}({});", passed.join(", ")));
        self.open(format!("if (!{changed}.ok)"));
        self.line(format!("{result}.ok = 0;"));
        self.line(format!("{result}.error = {changed}.error;"));
        self.close();

        self.line(format!("else {save}(&{changed}.value, &{result});"));

        self.close();

        result
    }

    /// Sets each of `fields` on `target`, the queued `event`'s data.
    fn set_event_fields(&mut self, event: &Resolved, target: &str, fields: &[FieldValue]) {
        let types = self.field_types(event);

        for given in fields {
            let field = &given.name.name;

            let field_type = types
                .iter()
                .find(|(f, _)| f == field)
                .map_or(Type::Unknown, |(_, t)| t.clone());

            let site = given.value.as_ref();
            self.observe_field(event, field, &field_type, site, given.name.span);

            // A large value is made straight in the field, so it's never
            // copied there.
            let kept_in_own_size = self.gen.own_size(event, field).is_some();

            if let (Some(value), true) = (&given.value, self.gen.is_large(&field_type)) {
                if !kept_in_own_size {
                    let place = format!("{target}.{}", c_field(field));
                    self.value_into(&place, value, &field_type);
                    continue;
                }
            }

            let value = match &given.value {
                Some(value) => self.value(value, &field_type),
                None => self.read_name(field),
            };

            self.write_field(Some(event), target, field, &value);
        }
    }

    /// `emit EnemyDamaged { ... }`: checked against its fields' constraints,
    /// queued until its aggregate is saved, and handed
    /// to policies once the service ends.
    pub fn emit(&mut self, event: &Path, fields: &[FieldValue]) -> String {
        let Some(aggregate) = self.aggregate.clone() else {
            return "0".to_string();
        };

        let Some(found) = self
            .gen
            .model
            .lookup(&self.context, &format!("{aggregate}.{}", event.text()))
        else {
            return "0".to_string();
        };

        let name = c_name(&found);
        let queued = self.raw_variable("event", "croft_event");
        self.note_static_holds(&queued, "the event it raises".to_string());
        self.line(format!("{queued}.kind = {};", event_kind(&found)));

        let target = format!("{queued}.as.{name}");
        self.set_event_fields(&found, &target, fields);

        let starting = self.starting_values(&found, fields);
        let context = found.context.clone();

        self.in_context(&context, |writer| {
            writer.set_event_fields(&found, &target, &starting)
        });

        // An event's fields keep their constraints, as a value's do, so the
        // event is checked once it's filled in, before it's queued.
        self.check_fields(&target, &Type::Named(found.clone()));

        let owner = Resolved {
            context: self.context.clone(),
            name: aggregate,
            kind: SymbolKind::Aggregate,
        };

        self.line(format!("{queued}.aggregate = {};", aggregate_kind(&owner)));

        // A factory's aggregate does not exist yet: its source and key are
        // filled in once the body has made it.
        if self.factory {
            self.line(format!("{queued}.key = 0;"));

            if !self.emitted.contains(&found) {
                self.emitted.push(found.clone());
            }
        } else {
            let identity = self.gen.identity_field(&owner);
            self.line(format!("{queued}.as.{name}.source = self.{identity};"));

            self.line(format!(
                "{queued}.key = {};",
                self.gen.event_key(&owner, &format!("self.{identity}"))
            ));
        }

        self.line(format!("croft_events_push(&{queued});"));

        "0".to_string()
    }
}

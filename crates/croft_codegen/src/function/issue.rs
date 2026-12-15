//! Issuing commands, and raising events from inside one.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind, FieldValue, Issue, Path};

use super::arguments::reads_from;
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

        let never_fails = self.gen.never_fails(&aggregate);

        if !by_identity && never_fails {
            return self.result_never_failing(value, ty, into);
        }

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

        let changed = match never_fails {
            true => String::new(),
            false => self.temp(&changed_type),
        };

        let result = self.place_for(ty, into);

        self.line(format!("{find}({identity}, &{found});"));
        self.open(format!("if (!{found}.ok)"));
        self.line(format!("{result}.ok = 0;"));
        self.line(format!("{result}.error = {found}.error;"));
        self.close();
        self.open("else");

        let mut passed = vec![format!("&{found}.value")];
        passed.extend(self.pass_all(&issue.arguments, &parameters, &label));

        // A command that can't fail changes the aggregate it found where it is.
        if never_fails {
            passed.push(format!("&{found}.value"));
            self.line(format!("{command}({});", passed.join(", ")));
            self.line(format!("{save}(&{found}.value, &{result});"));
            self.close();

            return result;
        }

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

    /// The aggregate `value` makes, when it's an `issue` on an aggregate
    /// held or a call to a factory, and its aggregate can't fail.
    pub fn never_failing(&self, value: &Expr) -> Option<Resolved> {
        let aggregate = match (&value.kind, self.gen.facts.meaning(value.id)) {
            (ExprKind::Issue(_), Some(Meaning::IssueOnValue(aggregate))) => aggregate.clone(),
            (ExprKind::Call(..), Some(Meaning::Declared(found)))
                if found.kind == SymbolKind::Factory =>
            {
                self.gen.factory_aggregate(found)?
            }
            _ => return None,
        };

        self.gen.never_fails(&aggregate).then_some(aggregate)
    }

    /// Writes the aggregate `value` makes, an `issue` or factory call that
    /// `never_failing` names, into `into` unless an argument reads from it,
    /// else a temporary, with no `Result` around it. Gives back where it
    /// was written.
    pub fn made_never_failing(&mut self, value: &Expr, into: Option<&str>) -> String {
        let Some(aggregate) = self.never_failing(value) else {
            return "0".to_string();
        };

        let aggregate_type = Type::Named(aggregate);

        self.call_never_failing(value, |writer, arguments| match into {
            Some(place) if !arguments.iter().any(|a| reads_from(a, place)) => place.to_string(),
            _ => writer.temp(&aggregate_type),
        })
    }

    /// The aggregate `value` makes, as `made_never_failing` writes it, in a
    /// `Result` of type `ty`, for a place that keeps the result rather than
    /// passing it up with `?`.
    pub fn result_never_failing(&mut self, value: &Expr, ty: &Type, into: Into<'_>) -> String {
        let mut result = String::new();

        self.call_never_failing(value, |writer, arguments| {
            let into = into.filter(|(place, _)| !arguments.iter().any(|a| reads_from(a, place)));
            result = writer.place_for(ty, into);
            format!("{result}.value")
        });

        self.line(format!("{result}.ok = 1;"));
        result
    }

    /// Calls the command or factory of `value`, which `never_failing`
    /// names, writing the aggregate where `place` says once it has seen
    /// the C arguments. Gives back that place.
    fn call_never_failing(
        &mut self,
        value: &Expr,
        place: impl FnOnce(&mut Self, &[String]) -> String,
    ) -> String {
        let Some(aggregate) = self.never_failing(value) else {
            return "0".to_string();
        };

        let aggregate_type = Type::Named(aggregate.clone());

        let (function, target, arguments) = match &value.kind {
            ExprKind::Issue(issue) => {
                let parameters = self.gen.command_parameters(&aggregate, &issue.command.name);
                let label = format!("{}.{}", aggregate.name, issue.command.name);
                let target = self.value(&issue.target, &aggregate_type);
                let arguments = self.pass_all(&issue.arguments, &parameters, &label);
                let command = c_member_name(&aggregate, &issue.command.name);
                (command, Some(format!("&{target}")), arguments)
            }
            ExprKind::Call(_, arguments) => {
                let Some(Meaning::Declared(found)) = self.gen.facts.meaning(value.id).cloned()
                else {
                    return "0".to_string();
                };

                let parameters = self.gen.parameters_of(&found);
                let arguments = self.pass_to(arguments, &parameters, &found);
                (c_name(&found), None, arguments)
            }
            _ => return "0".to_string(),
        };

        let place = place(self, &arguments);
        let mut passed: Vec<String> = target.into_iter().collect();
        passed.extend(arguments);
        passed.push(format!("&{place}"));
        self.line(format!("{function}({});", passed.join(", ")));

        place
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
            let prefix = (self.own.as_ref()).map_or("self.".to_string(), |own| own.prefix.clone());
            let identity = format!("{prefix}{}", self.gen.identity_field(&owner));
            self.line(format!("{queued}.as.{name}.source = {identity};"));

            self.line(format!(
                "{queued}.key = {};",
                self.gen.event_key(&owner, &identity)
            ));
        }

        self.line(format!("croft_events_push(&{queued});"));

        "0".to_string()
    }
}

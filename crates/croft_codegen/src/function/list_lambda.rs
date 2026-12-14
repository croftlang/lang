//! List methods that call a lambda with each item.

use croft_analysis::Type;
use croft_syntax::ast::{Argument, ExprKind};

use super::Writer;
use crate::types::bounds::list_item;

impl<'g, 'a> Writer<'g, 'a> {
    /// Methods that call a lambda with each item, giving back where the
    /// value is: `temp`, or for a `map` whose lambda gives strings or `Bytes`
    /// longer than `ty`'s items hold, a list of its own with room for them.
    pub(super) fn list_lambda_method(
        &mut self,
        list: &str,
        item: &Type,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
        (temp, index): (&str, &str),
    ) -> String {
        let current = format!("{list}.items[{index}]");
        let mut temp = temp.to_string();
        let mut ty = ty.clone();

        let result = match (name, list_item(&ty)) {
            ("map", Some(mapped)) => mapped.clone(),
            ("sum" | "min_by" | "max_by", _) => Type::Int,
            _ => Type::Bool,
        };

        let best = self.variable("best", &Type::Int);
        let reset = self.mark();

        match name {
            "all" => self.line(format!("{temp} = 1;")),
            "any" => self.line(format!("{temp} = 0;")),
            "count" | "sum" => self.line(format!("{temp} = 0;")),
            "find" => self.line(format!("{temp}.some = 0;")),
            "min_by" | "max_by" => {
                self.line(format!("{temp}.some = 0;"));
                self.line(format!("{best} = 0;"));
            }
            _ => self.line(format!("{temp}.length = 0;")),
        }

        self.open(format!(
            "for ({index} = 0; {index} < {list}.length; {index}++)"
        ));

        let value = match name {
            "map" => {
                let (value, kept) =
                    self.lambda_with_room(arguments, current.clone(), item, &result);

                // Its items need more room than the checker's type gives
                // them, so the list is made again with room for them.
                if kept != self.gen.owned_type(&result) {
                    ty = self.gen.with_item(&ty, kept);
                    temp = self.temp(&ty);
                    self.restart(reset, format!("{temp}.length = 0;"));
                }

                value
            }
            _ => self.lambda(arguments, current.clone(), item, &result),
        };

        // Once the answer is known, the rest of the items are only looked at
        // when the lambda could do something a user would see with them.
        // `CROFT_END_SEARCH` says so; each line still tests whether it has
        // its answer, for targets that go on.
        let stops = self.lambda_can_skip(arguments);

        match name {
            "all" if stops => {
                self.line(format!("if (!{value}) {{ {temp} = 0; CROFT_END_SEARCH; }}"))
            }
            "all" => self.line(format!("if (!{value}) {temp} = 0;")),
            "any" if stops => {
                self.line(format!("if ({value}) {{ {temp} = 1; CROFT_END_SEARCH; }}"))
            }
            "any" => self.line(format!("if ({value}) {temp} = 1;")),
            "count" => self.line(format!("if ({value}) {temp}++;")),
            "sum" => self.line(format!("{temp} = croft_int_add({temp}, {value});")),
            "find" => {
                let end = if stops { " CROFT_END_SEARCH;" } else { "" };

                self.line(format!(
                    "if (!{temp}.some && {value}) {{ {temp}.some = 1; {temp}.value = {current};{end} }}"
                ));
            }
            "filter" => self.line(format!(
                "if ({value}) {temp}.items[{temp}.length++] = {current};"
            )),
            "map" => self.line(format!("{temp}.items[{temp}.length++] = {value};")),
            _ => {
                let better = if name == "min_by" { "<" } else { ">" };
                self.open(format!("if (!{temp}.some || {value} {better} {best})"));
                self.line(format!("{temp}.some = 1;"));
                self.line(format!("{temp}.value = {current};"));
                self.line(format!("{best} = {value};"));
                self.close();
            }
        }

        self.close();

        if matches!(name, "filter" | "map") {
            self.clear_unused(&temp, &ty);
        }

        temp
    }

    /// Whether the lambda argument's body can be left out for an item with
    /// nothing a user could see changing, as `can_skip` decides.
    fn lambda_can_skip(&self, arguments: &[Argument]) -> bool {
        match arguments.first().map(|argument| &argument.value.kind) {
            Some(ExprKind::Lambda(_, body)) => self.can_skip(body),
            _ => false,
        }
    }

    /// `list.split(lambda)`: the items between those the lambda gives back
    /// `true` for, as one list each. Those items are dropped. Every group is
    /// kept, empty ones too, so there is always one more group than there
    /// are matching items. A group can't outgrow the list, but there can be more groups
    /// than the list of them has room for, which stops a checked build;
    /// otherwise the rest of the items join the last group.
    pub(super) fn split_list(
        &mut self,
        list: &str,
        item: &Type,
        arguments: &[Argument],
        ty: &Type,
        (temp, index): (&str, &str),
    ) {
        let Some(group_type) = list_item(ty).cloned() else {
            return;
        };

        let capacity = self.gen.capacity(ty);
        let current = format!("{list}.items[{index}]");
        let last = format!("{temp}.items[{temp}.length - 1]");

        self.line(format!("{temp}.length = 1;"));
        self.line(format!("{temp}.items[0].length = 0;"));

        self.open(format!(
            "for ({index} = 0; {index} < {list}.length; {index}++)"
        ));

        let value = self.lambda(arguments, current.clone(), item, &Type::Bool);

        self.open(format!("if ({value})"));
        let full = self.full_message(ty, capacity, "a list is full");
        self.line(format!("CROFT_CHECK({temp}.length < {capacity}, {full});"));
        self.open(format!("if ({temp}.length < {capacity})"));
        self.line(format!("{temp}.items[{temp}.length].length = 0;"));
        self.line(format!("{temp}.length++;"));
        self.close();
        self.close();

        self.open("else");
        self.line(format!("{last}.items[{last}.length++] = {current};"));
        self.close();

        self.close();

        let group = self.index_variable();

        self.open(format!(
            "for ({group} = 0; {group} < {temp}.length; {group}++)"
        ));

        self.clear_unused(&format!("{temp}.items[{group}]"), &group_type);
        self.close();
        self.clear_unused(temp, ty);
    }
}

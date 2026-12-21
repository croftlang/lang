//! Calls on the channels a service uses: `send` and `receive`.

use croft_syntax::ast::{Argument, Identifier};

use super::BodyChecker;
use crate::facts::MemberKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `Orders.send(order)`, which gives back `Unit`, or `Orders.receive()`,
    /// which gives back an `Option` of what the channel holds.
    pub(super) fn channel_operation(
        &mut self,
        channel: &Resolved,
        method: &Identifier,
        arguments: &[Argument],
    ) -> Type {
        let scope = self.checker.scope_of(channel);

        let Some(decl) = (scope.context.channels.iter()).find(|c| c.name.name == channel.name)
        else {
            self.unknown_arguments(arguments);
            return Type::Unknown;
        };

        let item = self.checker.lower_type(&scope, &decl.item);

        let (parameters, result) = match method.name.as_str() {
            "send" => (vec![("message".to_string(), item)], Type::Unit),
            "receive" => (Vec::new(), Type::Option(Box::new(item))),
            _ => {
                let message = format!(
                    "channel `{}` has no operation `{}`: it has `send` and `receive`",
                    channel.name, method.name
                );
                self.error(message, method.span);
                self.unknown_arguments(arguments);

                return Type::Unknown;
            }
        };

        self.check_arguments(arguments, &parameters, &method.name, method.span, false);

        // A message known when the program is compiled keeps the
        // constraints in the channel's brackets, `Channel<String &
        // Length(0, 40)>`, as an argument keeps its parameter's.
        if method.name == "send" {
            let message = [(
                "message",
                decl.item.constraints.as_slice(),
                Some(&decl.item),
            )];
            let callee = format!("{}.send", channel.name);

            self.check_known_arguments(arguments, &message, &scope, &callee);
        }

        let receiver = Type::Channel(channel.clone());
        let defined = Some(decl.name.span);
        self.note_member(method, &receiver, &result, MemberKind::Operation, defined);

        result
    }
}

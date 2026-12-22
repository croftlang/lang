//! Channel declarations: what a channel holds, and how many at once.

use croft_syntax::ast::{ChannelDecl, TypeExpr};

use super::evaluate::Bindings;
use super::known::Known;
use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// The most values a channel can hold, as a `Length` keeps its count.
const MOST_HELD: i128 = 65535;

impl<'a> Checker<'a> {
    /// A channel names its message type in brackets, `Channel<Order>`, and
    /// says with one `Length` how many messages it holds at once, a number
    /// known when the program is compiled. That number is kept for code
    /// generation.
    pub(super) fn check_channel(&mut self, scope: &Scope<'a>, channel: &ChannelDecl) {
        self.check_type(scope, &channel.item, false);
        self.check_argument_constraint(scope, &channel.item, false);

        let item = self.lower_type(scope, &channel.item);

        if let Some(holds) = self.holds_signature(&item) {
            let message = format!(
                "channel `{}` can't carry `{item}`, which {holds}: a function can't be sent between tasks",
                channel.name.name
            );
            self.error(message, channel.item.path.span());
            return;
        }

        if matches!(item, Type::Unknown) {
            return;
        }

        let how_many = format!(
            "a channel says how many messages it holds with one `Length`, as in `channel {}: Channel<{}> & Length(0, 8)`",
            channel.name.name,
            message_text(&channel.item)
        );

        let [length] = channel.constraints.as_slice() else {
            self.error(how_many, channel.name.span);
            return;
        };

        if length.each || length.name.text() != "Length" || length.arguments.len() != 2 {
            self.error(how_many, length.name.span());
            return;
        }

        let most = self.known_value(scope, &Bindings::new(), &length.arguments[1]);

        let Some(Known::Number { units, places: 0 }) = most else {
            let message = format!(
                "`{}` needs a whole number the compiler knows, since the channel keeps room for that many",
                length.text()
            );
            self.error(message, length.name.span());
            return;
        };

        if !(1..=MOST_HELD).contains(&units) {
            let message = format!(
                "`{}` lets channel `{}` hold {units} messages, but a channel holds from 1 to {MOST_HELD}",
                length.text(),
                channel.name.name
            );
            self.error(message, length.name.span());
            return;
        }

        let found = Resolved {
            context: scope.context.name.name.clone(),
            name: channel.name.name.clone(),
            kind: SymbolKind::Channel,
        };

        self.facts.channels.insert(found, units as u16);
    }
}

/// The message type as written, with its own constraints: `String &
/// Length(0, 32)`.
pub(super) fn message_text(item: &TypeExpr) -> String {
    let constraints = item.constraints.iter().map(|c| format!(" & {}", c.text()));

    format!("{}{}", item.text(), constraints.collect::<String>())
}

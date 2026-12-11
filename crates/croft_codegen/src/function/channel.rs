//! `send` and `receive` on a channel, waiting until the channel has room or
//! a value.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::Argument;

use super::Writer;
use crate::names::c_name;

/// How a line waits for a channel: the call in brackets gives back whether
/// it's done. A plain function gives the tasks turns until it is, and a
/// task's step gives up its turn and tries again on its next.
pub(crate) const WAIT_FOR: &str = "CROFT_WAIT_FOR(";

impl<'g, 'a> Writer<'g, 'a> {
    /// `Orders.send(order)` or `Orders.receive()`.
    pub(super) fn channel_call(
        &mut self,
        channel: &Resolved,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        let function = c_name(channel);

        if name == "send" {
            let item = self.gen.channel_item(channel);
            let value = self.temp(&item);

            if let Some(argument) = arguments.first() {
                self.value_into(&value, &argument.value, &item);
            }

            self.line(format!("{WAIT_FOR}{function}_send(&{value}));"));

            return "0".to_string();
        }

        let received = self.temp(ty);
        self.line(format!("{WAIT_FOR}{function}_receive(&{received}));"));

        received
    }
}

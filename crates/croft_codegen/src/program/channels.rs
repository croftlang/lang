//! Channels: each one's values, kept in the order they were sent, and the
//! C that sends and receives them. Both give back whether they're done, so
//! the caller can wait: a task gives up its turn, and other code gives the
//! tasks turns, until the channel has room or a value.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;

use crate::names::c_name;
use crate::Generator;

impl<'a> Generator<'a> {
    /// The type of each message `channel` holds, kept in the sizes the
    /// `Length`s in its brackets give: `Channel<String & Length(0, 80)>`
    /// keeps each in 80 characters.
    pub(crate) fn channel_item(&self, channel: &Resolved) -> Type {
        let Some(context) = self.program.contexts.get(&channel.context) else {
            return Type::Unknown;
        };

        let Some(decl) = (context.channels.iter()).find(|c| c.name.name == channel.name) else {
            return Type::Unknown;
        };

        let item = &decl.item;
        let lowered = self.model.lower_type(&channel.context, None, item);

        self.written_parameter_type(&channel.context, lowered, &item.constraints, Some(item))
    }

    /// Every channel the program declares, in name order.
    pub(crate) fn declared_channels(&self) -> Vec<(Resolved, u16)> {
        let mut channels: Vec<(Resolved, u16)> = (self.facts.channels.iter())
            .filter(|(channel, _)| channel.kind == SymbolKind::Channel)
            .map(|(channel, capacity)| (channel.clone(), *capacity))
            .collect();

        channels.sort_by(|a, b| (&a.0.context, &a.0.name).cmp(&(&b.0.context, &b.0.name)));

        channels
    }

    /// Each channel's values and its `send` and `receive`, written after the
    /// scheduler, with their prototypes added to `prototypes`.
    pub(crate) fn channels(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();

        for (channel, capacity) in self.declared_channels() {
            let name = c_name(&channel);
            let item = self.channel_item(&channel);
            let item_type = self.c_type(&item);
            let option_type = self.c_type(&Type::Option(Box::new(item)));
            let full = self.c_text(&format!(
                "channel `{}` is full and no task is left that can take from it",
                channel.name
            ));

            let send = format!("croft_bool {name}_send(const {item_type} *value)");
            let receive = format!("croft_bool {name}_receive({option_type} *out)");

            prototypes.push(format!("{send};"));
            prototypes.push(format!("{receive};"));

            out.push_str(&format!(
                "\
/* {channel_name}: up to {capacity} values, oldest first from `{name}_first`. */
static {item_type} {name}_items[{capacity}];
static croft_u16 {name}_first = 0;
static croft_u16 {name}_count = 0;

/* Adds `value` at the back of {channel_name}. Gives back 0 when it's full
   and a task could still take from it, so the caller waits. */
{send}
{{
    if ({name}_count == {capacity}) {{
        if (!croft_tasks_stalled) {{
            return 0;
        }}
        croft_fail({full});
    }}
    {name}_items[({name}_first + {name}_count) % {capacity}] = *value;
    {name}_count++;
    croft_tasks_stalled = 0;
    croft_tasks_moved = 1;
    return 1;
}}

/* Takes the value at the front of {channel_name}, or None once it's empty
   and no task is left that could send one. Gives back 0 when it's empty and
   a task still could, so the caller waits. */
{receive}
{{
    croft_clear(out, sizeof (*out));
    if ({name}_count == 0) {{
        return croft_tasks_stalled;
    }}
    out->some = 1;
    out->value = {name}_items[{name}_first];
    {name}_first = (croft_u16) (({name}_first + 1) % {capacity});
    {name}_count--;
    croft_tasks_stalled = 0;
    croft_tasks_moved = 1;
    return 1;
}}

",
                channel_name = channel.name,
            ));
        }

        out
    }
}

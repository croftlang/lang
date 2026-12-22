//! Channels: what they hold, how many, and how functions send and receive.

use super::{assert_error, errors};

/// A module with an `Order` value, a `Table` value, `channel` and
/// `extra` beside them.
fn kitchen(channel: &str, extra: &str) -> String {
    format!(
        "module kitchen\n\
         struct Order {{ dish: String & Length(0, 32) }}\n\
         struct TableId: Int & Range(1, 9)\n\
         struct Table {{ id: TableId }}\n\
         {channel}\n\
         {extra}\n"
    )
}

/// The channel most tests use.
const ORDERS: &str = "channel orders: Channel<Order> & Length(0, 4)";

#[test]
fn sends_and_receives() {
    let source = kitchen(
        ORDERS,
        "@io\n\
         fn run() {\n\
         orders.send(Order { dish: \"soup\" })\n\
         let next: Option<Order> = orders.receive()\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn has_only_send_and_receive() {
    assert_error(
        &kitchen(
            ORDERS,
            "@io\n\
             fn run() { orders.peek() }",
        ),
        "channel `orders` has no operation `peek`: it has `send` and `receive`",
    );
}

#[test]
fn says_how_many_it_holds_with_a_length() {
    let how_many = "a channel says how many messages it holds with one `Length`, as in `channel orders: Channel<Order> & Length(0, 8)`";

    assert_error(
        &kitchen("channel orders: Channel<Order> & Range(0, 4)", ""),
        how_many,
    );

    assert_error(
        &kitchen(
            "channel orders: Channel<Order> & Length(0, 4) & Length(0, 2)",
            "",
        ),
        how_many,
    );

    assert_error(
        &kitchen("channel orders: Channel<Order> & Length(0, 0)", ""),
        "`Length(0, 0)` lets channel `orders` hold 0 messages, but a channel holds from 1 to 65535",
    );
}

/// A task waits on a channel in any function it calls, since each one
/// on the way is written as a step.
#[test]
fn is_used_in_operations_a_task_calls() {
    let source = kitchen(
        ORDERS,
        "@io\n\
         fn run() { spawn serve() }\n@io\n@task\n\
         fn serve() { send(\"soup\") }\n@io\n\
         fn send(dish: String) { orders.send(Order { dish: dish }) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

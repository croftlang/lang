//! Channels: what they hold, how many, and how services send and receive.

use super::{assert_error, errors};

/// A context with an `Order` value, an aggregate `Table`, `channel` and
/// `extra` beside them.
fn kitchen(channel: &str, extra: &str) -> String {
    format!(
        "context Kitchen {{\n\
         value Order {{ dish: String }}\n\
         identity TableId for Table: Int where Range(1, 9)\n\
         aggregate Table {{ id: TableId }}\n\
         {channel}\n\
         {extra}\n}}"
    )
}

/// The channel most tests use.
const ORDERS: &str = "channel Orders: Order where Length(0, 4)";

#[test]
fn sends_and_receives() {
    let source = kitchen(
        ORDERS,
        "service Pass {\n\
         export { run }\n\
         calls { Orders }\n\
         fn run() = {\n\
         Orders.send(Order { dish: \"soup\" })\n\
         let next: Option<Order> = Orders.receive()\n\
         }\n}",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn has_only_send_and_receive() {
    assert_error(
        &kitchen(
            ORDERS,
            "service Pass {\n\
             export { run }\n\
             calls { Orders }\n\
             fn run() = Orders.peek()\n}",
        ),
        "channel `Orders` has no operation `peek`: it has `send` and `receive`",
    );
}

#[test]
fn says_how_many_it_holds_with_a_length() {
    let how_many = "a channel says how many values it holds with one `Length`, as in `channel Orders: Order where Length(0, 8)`";

    assert_error(
        &kitchen("channel Orders: Order where Range(0, 4)", ""),
        how_many,
    );

    assert_error(
        &kitchen("channel Orders: Order where Length(0, 4), Length(0, 2)", ""),
        how_many,
    );

    assert_error(
        &kitchen("channel Orders: Order where Length(0, 0)", ""),
        "`Length(0, 0)` lets channel `Orders` hold 0 values, but a channel holds from 1 to 65535",
    );
}

#[test]
fn holds_no_aggregates() {
    assert_error(
        &kitchen("channel Tables: Table where Length(0, 4)", ""),
        "channel `Tables` can't hold `Table`, an aggregate, which stays in its repository: send its identity instead",
    );

    let identities = kitchen("channel Tables: TableId where Length(0, 4)", "");
    assert_eq!(errors(&identities), Vec::<String>::new());
}

#[test]
fn is_used_only_in_the_tasks_own_operation() {
    assert_error(
        &kitchen(
            ORDERS,
            "service Pass {\n\
             export { run }\n\
             calls { Orders }\n\
             fn run() = spawn serve()\n\
             fn serve() = send(\"soup\")\n\
             fn send(dish: String) = Orders.send(Order { dish: dish })\n}",
        ),
        "`Pass.send` can't use a channel, because the task `Pass.serve` calls it. A task only waits on a channel in its own operation, so move the call into `Pass.serve`",
    );
}

//! Services: their operations, `calls` and header lines.

use super::{only_context, parse_error, parse_ok};
use crate::ast::{ContextItem, FunctionKind};

#[test]
fn reads_a_service_with_calls_and_operations() {
    let source = "context Dungeon {\n    service Movement {\n        calls { Rooms, Console as console }\n\n        \
                  fn take(id: RoomId) = describe(id)\n\n        \
                  fn private describe(id: RoomId) {\n            calls { Console }\n        } = Unit\n    }\n}";
    let file = parse_ok(source);

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert_eq!(service.name.name, "Movement");
    assert_eq!(service.calls.len(), 2);

    let names: Vec<&str> = (service.operations.iter())
        .map(|operation| operation.name.name.as_str())
        .collect();

    assert_eq!(names, ["take", "describe"]);
    assert!(service
        .operations
        .iter()
        .all(|o| o.kind == FunctionKind::Service));
    assert!(!service.operations[0].is_private);
    assert!(service.operations[0].calls.is_empty());
    assert!(service.operations[1].is_private);
    assert_eq!(service.operations[1].calls.len(), 1);
}

#[test]
fn reads_a_service_header_that_claims_the_rest_of_the_file() {
    let source = "context World\nservice Movement\ncalls { Rooms }\n\n\
                  // Looks around.\nfn look() = Unit\n\nfn private take(id: Int) = Unit\n";
    let file = parse_ok(source);

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert_eq!(service.calls.len(), 1);
    assert_eq!(service.operations.len(), 2);
    assert_eq!(service.operations[0].doc, ["Looks around."]);
    assert!(service.operations[1].is_private);
}

#[test]
fn keeps_private_a_name_after_fn() {
    let source = "context Dungeon {\n    fn private(a: Int): Int = a\n}";
    let file = parse_ok(source);

    let [ContextItem::Function(function)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(function.name.name, "private");
    assert!(!function.is_private);
}

#[test]
fn shows_the_new_form_for_a_service_written_as_a_function() {
    assert_eq!(
        parse_error("context Dungeon {\n    service PlayTurn(id: Int) = Unit\n}"),
        "a service holds its operations: `service PlayTurn { fn play_turn(...) = ... }`"
    );

    assert_eq!(
        parse_error("context Dungeon {\n    service Play(): Unit = Unit\n}"),
        "a service holds its operations: `service Play { fn play(...) = ... }`"
    );
}

#[test]
fn reports_a_service_written_wrongly() {
    assert_eq!(
        parse_error("context Dungeon {\n    service Movement\n}"),
        "a service inside a braced context must be braced too: `service Movement { ... }`"
    );

    assert_eq!(
        parse_error(
            "context Dungeon {\n    service Movement {\n        value Spot { x: Int }\n    }\n}"
        ),
        "a service holds only its `calls` and its operations, each written with `fn`"
    );

    assert_eq!(
        parse_error(
            "context Dungeon {\n    service Movement {\n        fn look() = Unit\n        calls { Rooms }\n    }\n}"
        ),
        "a service lists its `calls` before its first operation"
    );

    assert_eq!(
        parse_error(
            "context Dungeon {\n    service Movement {\n        calls { Rooms }\n        calls { Screen }\n    }\n}"
        ),
        "`Movement` already lists its `calls`"
    );

    assert_eq!(
        parse_error("context Dungeon {\n    service Movement {\n        fn first<T>(items: List<T>) = Unit\n    }\n}"),
        "a service's operations can't be generic"
    );
}

#[test]
fn allows_private_only_on_a_service_operation() {
    assert_eq!(
        parse_error("context Dungeon {\n    fn private helper() = Unit\n}"),
        "only a service's operations can be private"
    );

    assert_eq!(
        parse_error("context Dungeon {\n    port Screen {\n        fn private clear()\n    }\n}"),
        "only a service's operations can be private"
    );
}

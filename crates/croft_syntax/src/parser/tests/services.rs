//! Services: their operations, `calls` and header lines.

use super::{only_context, parse_error, parse_ok};
use crate::ast::{ContextItem, FunctionKind};

#[test]
fn reads_a_service_with_export_calls_and_operations() {
    let source = "context Dungeon {\n    service Movement {\n        export { take }\n        calls { Rooms, Console as console }\n\n        \
                  fn take(id: RoomId) = describe(id)\n\n        \
                  fn describe(id: RoomId) {
            calls { Console }\n        } = Unit\n    }\n}";
    let file = parse_ok(source);

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert_eq!(service.name.name, "Movement");
    assert_eq!(service.calls.len(), 2);

    let exports: Vec<&str> = service
        .exports
        .iter()
        .map(|name| name.name.as_str())
        .collect();
    assert_eq!(exports, ["take"]);

    let names: Vec<&str> = (service.operations.iter())
        .map(|operation| operation.name.name.as_str())
        .collect();

    assert_eq!(names, ["take", "describe"]);
    assert!(service
        .operations
        .iter()
        .all(|o| o.kind == FunctionKind::Service));
    assert!(service.operations[0].calls.is_empty());
    assert_eq!(service.operations[1].calls.len(), 1);
}

#[test]
fn reads_a_service_header_that_claims_the_rest_of_the_file() {
    let source = "context World\nservice Movement\nexport { look, take }\ncalls { Rooms }\n\n\
                  // Looks around.\nfn look() = Unit\n\n\
                  // Takes it.\nfn take(id: Int) = Unit\n";
    let file = parse_ok(source);

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert_eq!(service.exports.len(), 2);
    assert_eq!(service.calls.len(), 1);
    assert_eq!(service.operations.len(), 2);
    assert_eq!(service.operations[0].doc, ["Looks around."]);
    assert_eq!(service.operations[1].doc, ["Takes it."]);
}

#[test]
fn reads_a_service_with_no_export() {
    let file =
        parse_ok("context Dungeon {\n    service Movement {\n        fn look() = Unit\n    }\n}");

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert!(service.exports.is_empty());
}

#[test]
fn reads_export_and_calls_anywhere_among_the_operations() {
    let braced =
        "context Dungeon {\n  service Movement {\n    fn look() = Unit\n    calls { Rooms }\n    \
                  fn take(id: Int) = Unit\n    export { take }\n  }\n}";
    let header = "context Dungeon\nservice Movement\n\nfn look() = Unit\ncalls { Rooms }\n\n\
                  fn take(id: Int) = Unit\nexport { take }\n";

    for source in [braced, header] {
        let file = parse_ok(source);

        let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
            panic!("expected a service")
        };

        let exports: Vec<&str> = (service.exports.iter())
            .map(|name| name.name.as_str())
            .collect();
        let names: Vec<&str> = (service.operations.iter())
            .map(|operation| operation.name.name.as_str())
            .collect();

        assert_eq!(exports, ["take"], "{source}");
        assert_eq!(service.calls.len(), 1, "{source}");
        assert_eq!(names, ["look", "take"], "{source}");
    }
}

#[test]
fn joins_a_services_export_and_calls_written_more_than_once() {
    let source = "context Dungeon {\n  service Movement {\n    export { look }\n    \
                  calls { Console as console }\n    fn look() = Unit\n    export { take }\n    \
                  calls { Files } from Std.Files\n    fn take() = Unit\n  }\n}";
    let file = parse_ok(source);

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    let exports: Vec<&str> = (service.exports.iter())
        .map(|name| name.name.as_str())
        .collect();
    let calls: Vec<String> = (service.calls.iter())
        .map(|port| port.name.path.text())
        .collect();

    assert_eq!(exports, ["look", "take"]);
    assert_eq!(calls, ["Console", "Files"]);
    assert!(service.calls[0].from.is_none());
    assert!(service.calls[1].from.is_some());
}

#[test]
fn shows_the_export_for_a_private_operation() {
    let message = "`private` is gone: `Movement`'s operations are private unless its `export` \
                   lists them, so drop `private` and leave `describe` out of `export { ... }`";

    for source in [
        "context Dungeon {\n    service Movement {\n        private fn describe(id: RoomId) = Unit\n    }\n}",
        "context Dungeon {\n    service Movement {\n        fn private describe(id: RoomId) = Unit\n    }\n}",
        "context Dungeon\nservice Movement\n\nprivate fn describe(id: Int) = Unit\n",
        "context Dungeon\nservice Movement\nexport { look }\nfn look() = Unit\nprivate fn describe() = Unit\n",
    ] {
        assert_eq!(parse_error(source), message, "{source}");
    }

    assert_eq!(
        parse_error("context Dungeon {\n    service Movement {\n        private fn private() = Unit\n    }\n}"),
        "`private` is gone: `Movement`'s operations are private unless its `export` \
         lists them, so drop `private` and leave `private` out of `export { ... }`"
    );
}

#[test]
fn keeps_private_a_name_after_fn() {
    let source = "context Dungeon {\n    fn private(a: Int): Int = a\n}";
    let file = parse_ok(source);

    let [ContextItem::Function(function)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(function.name.name, "private");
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
        "a service holds its `export`, its `calls`, its operations, each written with `fn`, and its named signatures"
    );

    assert_eq!(
        parse_error(
            "context Dungeon {\n    service Movement {\n        export { Movement.look }\n        fn look() = Unit\n    }\n}"
        ),
        "a service exports its operations by their own names: `export { look }`"
    );

    assert_eq!(
        parse_error("context Dungeon {\n    service Movement {\n        fn first<T>(items: List<T>) = Unit\n    }\n}"),
        "a service's operations can't be generic"
    );
}

#[test]
fn shows_what_to_do_instead_of_private_outside_a_service() {
    let functions = "`private` is gone: `Dungeon`'s functions are private unless its `export` \
                     lists them, so drop `private` and leave `helper` out of `export { ... }`";

    for source in [
        "context Dungeon {\n    private fn helper() = Unit\n}",
        "context Dungeon {\n    private translation helper() = Unit\n}",
        "context Dungeon {\n    fn private helper() = Unit\n}",
        "context Dungeon\n\nprivate fn helper() = Unit\n",
    ] {
        assert_eq!(parse_error(source), functions, "{source}");
    }

    let others = "`private` is gone, so drop it: a context's or a service's `export` \
                  decides what other code can call";

    for source in [
        "context Dungeon {\n    port Screen {\n        private fn clear()\n    }\n}",
        "context Dungeon {\n    adapter Lcd for Screen {\n        private fn clear() = Unit\n    }\n}",
        "context Dungeon {\n    repository Rooms for Room {\n        private fn find(id: Int): Room\n    }\n}",
        "context Dungeon {\n    aggregate Room {\n        id: RoomId\n        private command Enter() = Unit\n    }\n}",
        "context Dungeon {\n    port Screen {\n        fn private clear()\n    }\n}",
    ] {
        assert_eq!(parse_error(source), others, "{source}");
    }
}

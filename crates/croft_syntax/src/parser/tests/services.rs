//! Services: their operations, `calls` and header lines.

use super::{only_context, parse_error, parse_ok};
use crate::ast::{ContextItem, FunctionKind};

#[test]
fn reads_a_service_with_export_calls_and_operations() {
    let source = "module dungeon\nservice Movement {\n    calls { Rooms, Console as console }\n\n    @export \
                  fn take(id: RoomId) = describe(id)\n\n    \
                  fn describe(id: RoomId) {
        calls { Console }\n    } = Unit\n}\n";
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
    let source = "module world\nservice Movement\ncalls { Rooms }\n\n\
                  // Looks around.\n@export fn look() = Unit\n\n\
                  // Takes it.\n@export fn take(id: Int) = Unit\n";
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
    let file = parse_ok("module dungeon\nservice Movement {\n    fn look() = Unit\n}\n");

    let [ContextItem::Service(service)] = &only_context(&file).items[..] else {
        panic!("expected a service")
    };

    assert!(service.exports.is_empty());
}

#[test]
fn reads_export_and_calls_anywhere_among_the_operations() {
    let braced =
        "module dungeon\nservice Movement {\n  fn look() = Unit\n  calls { Rooms }\n  @export \
                  fn take(id: Int) = Unit\n}\n";
    let header = "module dungeon\nservice Movement\n\nfn look() = Unit\ncalls { Rooms }\n\n\
                  @export fn take(id: Int) = Unit\n";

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
    let source = "module dungeon\nservice Movement {\n  \
                  calls { Console as console }\n  @export fn look() = Unit\n  \
                  calls { Files } from std.files\n  @export fn take() = Unit\n}\n";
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
    let message = "`private` is gone: `Movement`'s operations are private unless `@export` \
                   is written above them, so drop `private` from `describe`";

    for source in [
        "module dungeon\nservice Movement {\n    private fn describe(id: RoomId) = Unit\n}\n",
        "module dungeon\nservice Movement {\n    fn private describe(id: RoomId) = Unit\n}\n",
        "module dungeon\nservice Movement\n\nprivate fn describe(id: Int) = Unit\n",
        "module dungeon\nservice Movement\n@export fn look() = Unit\nprivate fn describe() = Unit\n",
    ] {
        assert_eq!(parse_error(source), message, "{source}");
    }

    assert_eq!(
        parse_error("module dungeon\nservice Movement {\n    private fn private() = Unit\n}\n"),
        "`private` is gone: `Movement`'s operations are private unless `@export` \
         is written above them, so drop `private` from `private`"
    );
}

#[test]
fn keeps_private_a_name_after_fn() {
    let source = "module dungeon\nfn private(a: Int): Int = a\n";
    let file = parse_ok(source);

    let [ContextItem::Function(function)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(function.name.name, "private");
}

#[test]
fn shows_the_new_form_for_a_service_written_as_a_function() {
    assert_eq!(
        parse_error("module dungeon\nservice PlayTurn(id: Int) = Unit\n"),
        "a service holds its operations: `service PlayTurn { fn play_turn(...) = ... }`"
    );

    assert_eq!(
        parse_error("module dungeon\nservice Play(): Unit = Unit\n"),
        "a service holds its operations: `service Play { fn play(...) = ... }`"
    );
}

#[test]
fn reports_a_service_written_wrongly() {
    assert_eq!(
        parse_error(
            "module dungeon\nservice Movement {\n    value Spot { x: Int }\n}\n"
        ),
        "a service holds its `calls`, its operations, each written with `fn`, and its named signatures"
    );

    assert_eq!(
        parse_error(
            "module dungeon\nservice Movement {\n    fn first<T>(items: List<T>) = Unit\n}\n"
        ),
        "a service's operations can't be generic"
    );
}

#[test]
fn shows_what_to_do_instead_of_private_outside_a_service() {
    let functions = "`private` is gone: `dungeon`'s functions are private unless `@export` \
                     is written above them, so drop `private` from `helper`";

    for source in [
        "module dungeon\nprivate fn helper() = Unit\n",
        "module dungeon\nfn private helper() = Unit\n",
        "module dungeon\n\nprivate fn helper() = Unit\n",
    ] {
        assert_eq!(parse_error(source), functions, "{source}");
    }

    let others = "`private` is gone, so drop it: `@export` decides what other code can call";

    for source in [
        "module dungeon\nport Screen {\n    private fn clear()\n}\n",
        "module dungeon\nadapter Lcd for Screen {\n    private fn clear() = Unit\n}\n",
        "module dungeon\nport Screen {\n    fn private clear()\n}\n",
    ] {
        assert_eq!(parse_error(source), others, "{source}");
    }
}

//! Parser tests for declarations.

use super::{only_context, parse_error, parse_ok};
use crate::ast::{ContextItem, FunctionKind};

#[test]
fn reads_a_context_header_as_the_rest_of_the_file() {
    let file = parse_ok("context Dungeon\n\nconst MAX: Int = 16\nvalue RoomId: Int");
    let context = only_context(&file);
    assert_eq!(context.name.name, "Dungeon");
    assert_eq!(context.items.len(), 2);
}

#[test]
fn reads_rules_on_fields_and_parameters() {
    let source = "context Dungeon {\n    value Room {\n        enemies: List<Enemy> where Length(0, 16), each Alive\n    }\n\
                  fn heal(amount: Int where Range(1, 50), times: Int): Int\n}";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Value(room) = &items[0] else {
        panic!("expected a value")
    };

    let constraints = &room.fields[0].constraints;
    assert_eq!(constraints.len(), 2);
    assert!(constraints[1].each);

    let ContextItem::Function(heal) = &items[1] else {
        panic!("expected a function")
    };

    let parameters = heal.parameters.as_ref().unwrap();
    assert_eq!(parameters.len(), 2);
    assert_eq!(parameters[0].constraints.len(), 1);
}

#[test]
fn reads_a_signature_with_its_ports() {
    let source = "context Site {\n    signature Handler(request: Request): Response\n    signature Timed(request: Request): Response {\n        calls { Clock }\n    }\n}";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Signature(handler) = &items[0] else {
        panic!("expected a signature")
    };

    assert_eq!(handler.kind, FunctionKind::Signature);
    assert_eq!(handler.name.name, "Handler");
    assert!(handler.body.is_none());

    let ContextItem::Signature(timed) = &items[1] else {
        panic!("expected a signature")
    };

    assert_eq!(timed.calls.len(), 1);
}

#[test]
fn a_signature_has_no_body_or_type_parameters() {
    assert_eq!(
        parse_error("context Site {\n    signature Handler(request: Request): Response = request\n}"),
        "a named signature is a type, so it has no body: take `= ...` off `Handler`, and write a function that fits it to give one"
    );
    assert_eq!(
        parse_error("context Site {\n    signature Pick<T>(item: T): T\n}"),
        "named signature `Pick` can't have type parameters yet: write one for each type it's used with"
    );
    assert_eq!(
        parse_error("context Site {\n    signature Tick: Int\n}"),
        "a named signature lists its parameters, even when it has none: `signature Tick()`"
    );
}

#[test]
fn reads_a_constraint_on_each_type_argument() {
    let source = "context Port {\n    value Manifest {\n        names: Map<String where Length(0, 64), String where Length(0, 256)> where Length(0, 16)\n        crew: List<List<String where Length(1, 8)> where Length(0, 4)>\n    }\n}";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Value(manifest) = &items[0] else {
        panic!("expected a value")
    };

    let names = &manifest.fields[0];
    let lengths: Vec<String> = (names.ty.arguments.iter())
        .map(|argument| {
            argument
                .constraint
                .as_ref()
                .map_or(String::new(), |c| c.text())
        })
        .collect();

    assert_eq!(lengths, ["Length(0, 64)", "Length(0, 256)"]);
    assert_eq!(names.constraints.len(), 1);

    let rows = &manifest.fields[1].ty.arguments[0];
    assert_eq!(
        rows.constraint.as_ref().map(|c| c.text()),
        Some("Length(0, 4)".to_string())
    );
    assert!(rows.arguments[0].constraint.is_some());
}

#[test]
fn explains_that_each_goes_after_the_whole_type() {
    let source = "context Port {\n    value Manifest {\n        names: List<String where each Length(0, 8)>\n    }\n}";

    assert_eq!(
        parse_error(source),
        "`each` can't go inside angle brackets: write it after the whole type, as in `List<String> where each Alive`"
    );
}

#[test]
fn explains_that_a_type_argument_fails_with_no_error() {
    let source = "context Port {\n    fn load(names: List<String where Length(0, 8) or TooLong>): Int = 0\n}";

    assert_eq!(
        parse_error(source),
        "a type argument's constraint can't name an error with `or`: put the constraint after the whole type instead"
    );
}

#[test]
fn reads_a_contract_with_constraints_and_calls() {
    let source = "context Dungeon {\n    service Play {\n        fn run(id: RoomId): Unit {\n            \
                  calls { Keyboard, Screen }\n            id > 0 or NotFound\n        } = Unit\n    }\n}";
    let file = parse_ok(source);

    let ContextItem::Service(service) = &only_context(&file).items[0] else {
        panic!("expected a service")
    };

    let play = &service.operations[0];

    assert_eq!(play.calls.len(), 2);
    assert_eq!(play.preconditions.len(), 1);
}

#[test]
fn reads_enums_with_data_and_includes() {
    let source = "context Dungeon {\n    enum GameError {\n        include Room.Error\n        \
                  Coins(count: Int where Range(1, 99))\n        Flask\n    }\n}";
    let file = parse_ok(source);

    let ContextItem::Enum(error) = &only_context(&file).items[0] else {
        panic!("expected an enum")
    };

    assert_eq!(error.includes[0].text(), "Room.Error");
    assert_eq!(error.variants.len(), 2);
    assert_eq!(error.variants[0].fields[0].constraints.len(), 1);
}

#[test]
fn reads_an_adapter_without_a_target() {
    let file = parse_ok("context Platform {\n    adapter NullScreen for Screen {\n        fn clear() = Unit\n    }\n}");

    let ContextItem::Adapter(adapter) = &only_context(&file).items[0] else {
        panic!("expected an adapter")
    };

    assert_eq!(adapter.port.text(), "Screen");
    assert_eq!(adapter.operations.len(), 1);
}

#[test]
fn keeps_doc_comments() {
    let file = parse_ok(
        "// Rooms and what is in them.\ncontext Dungeon {\n    // Moves the player.\n    fn walk(): Unit\n}",
    );

    assert_eq!(only_context(&file).doc, vec!["Rooms and what is in them."]);

    let ContextItem::Function(walk) = &only_context(&file).items[0] else {
        panic!("expected a function")
    };

    assert_eq!(walk.doc, vec!["Moves the player.".to_string()]);
}

#[test]
fn keeps_block_comments_as_doc() {
    let file = parse_ok(
        "/* Rooms and what is in them. */\ncontext Dungeon {\n  /**\n   * Moves the player.\n   */\n  fn walk(/* how far */ steps: Int): Unit\n}",
    );

    assert_eq!(only_context(&file).doc, vec!["Rooms and what is in them."]);

    let ContextItem::Function(walk) = &only_context(&file).items[0] else {
        panic!("expected a function")
    };

    assert_eq!(walk.doc, vec!["Moves the player.".to_string()]);
}

#[test]
fn a_comment_at_the_end_of_a_line_is_not_the_next_declarations_doc() {
    let file = parse_ok(
        "context Dungeon {\n  const A: Int = 1 // one\n  const B: Int = 2 /* two */\n  \
         fn walk(): Unit\n}",
    );

    let docs: Vec<&Vec<String>> = only_context(&file)
        .items
        .iter()
        .map(|item| match item {
            ContextItem::Const(constant) => &constant.doc,
            ContextItem::Function(function) => &function.doc,
            _ => panic!("expected constants and a function"),
        })
        .collect();

    assert_eq!(docs, [&Vec::<String>::new(); 3]);
}

#[test]
fn reads_the_starting_value_of_an_adapter_field() {
    let source = "context Platform {\n    adapter ScriptedKeyboard for Keyboard {\n        keys: List<Key> where Length(0, 32) = [Up, Fire]\n    }\n}";
    let file = parse_ok(source);

    let ContextItem::Adapter(adapter) = &only_context(&file).items[0] else {
        panic!("expected an adapter")
    };

    let field = &adapter.fields[0];
    assert_eq!(field.constraints.len(), 1);

    assert!(
        matches!(field.value.as_ref().map(|v| &v.kind), Some(crate::ast::ExprKind::List(items)) if items.len() == 2)
    );
}

#[test]
fn explains_that_declarations_go_inside_a_context() {
    assert_eq!(
        parse_error("const LIMIT: Int = 3"),
        "`const` is declared inside a context: `context Name { ... }`"
    );
}

#[test]
fn explains_that_an_adapter_has_no_equals() {
    assert_eq!(
        parse_error(
            "context Platform {\n adapter NullScreen for Screen = {\n fn clear() = Unit\n }\n}"
        ),
        "an adapter's fields and operations go straight in braces, with no `=`: `adapter NullScreen for Screen { ... }`"
    );
}

#[test]
fn explains_that_ports_are_listed_with_calls() {
    assert_eq!(
        parse_error(
            "context Dungeon {\n service Play { fn run(): Unit {\n uses Screen\n } = Unit }\n}"
        ),
        "the ports a body calls are listed with `calls`: `calls { Screen, Keyboard }`"
    );
}

#[test]
fn explains_that_publish_is_now_export() {
    assert_eq!(
        parse_error("context Dungeon {\n publish { RoomId, Room.EnemyDefeated }\n}"),
        "`publish` is now `export`: `export { RoomId, Room.EnemyDefeated }`"
    );
}

#[test]
fn explains_that_use_is_now_import() {
    assert_eq!(
        parse_error("context Scoring {\n use { EnemyId as Enemy } from Dungeon\n}"),
        "`use` is now `import`: `import { EnemyId as Enemy } from Dungeon`"
    );
}

#[test]
fn reads_calls_with_names_after_as_and_the_context_after_from() {
    let source = "context Dungeon {\n    service Play {\n        fn run(from: Int, to: Int): Unit {\n            \
                  calls { Keyboard as keys, Screen } from Platform\n            calls { Console }\n            \
                  from != to\n        } = Unit\n    }\n}";
    let file = parse_ok(source);

    let ContextItem::Service(service) = &only_context(&file).items[0] else {
        panic!("expected a service")
    };

    let play = &service.operations[0];

    let written: Vec<String> = play.calls.iter().map(|c| c.name.text()).collect();
    let from: Vec<Option<String>> = (play.calls.iter())
        .map(|c| c.from.as_ref().map(|path| path.text()))
        .collect();

    assert_eq!(written, ["Keyboard as keys", "Screen", "Console"]);
    assert_eq!(play.calls[0].name.local_name(), "keys");
    assert_eq!(
        from,
        [
            Some("Platform".to_string()),
            Some("Platform".to_string()),
            None
        ]
    );
    assert_eq!(play.preconditions.len(), 1);
}

#[test]
fn reads_names_after_as_in_import() {
    let file = parse_ok(
        "context Scoring {\n import { Room.EnemyDefeated as Defeated, RoomId } from Dungeon\n}",
    );

    let ContextItem::Import(import) = &only_context(&file).items[0] else {
        panic!("expected an import")
    };

    let local: Vec<String> = import.names.iter().map(|n| n.local_name()).collect();
    assert_eq!(local, ["Defeated", "RoomId"]);
}

#[test]
fn explains_that_called_ports_go_in_braces() {
    assert_eq!(
        parse_error(
            "context Dungeon {\n service Play { fn run(): Unit {\n calls Screen\n } = Unit }\n}"
        ),
        "the ports a body calls go in braces: `calls { Screen }`"
    );
}

#[test]
fn adds_rules_written_in_a_contract_to_their_parameter() {
    let file = parse_ok(
        "context Dungeon {\n fn attack(damage: Int where Range(1, 20), target: EnemyId): Int {\n damage where Even\n target where Alive, Near\n damage > 2\n } = damage\n}",
    );

    let ContextItem::Function(attack) = &only_context(&file).items[0] else {
        panic!("expected a function");
    };

    let parameters = attack.parameters.as_ref().expect("parameters");

    let constraints = |index: usize| -> Vec<String> {
        parameters[index]
            .constraints
            .iter()
            .map(|constraint| constraint.name.text())
            .collect()
    };

    assert_eq!(constraints(0), ["Range", "Even"]);
    assert_eq!(constraints(1), ["Alive", "Near"]);
    assert_eq!(attack.preconditions.len(), 1);
}

#[test]
fn reports_rules_in_a_contract_for_a_name_that_is_not_a_parameter() {
    assert_eq!(
        parse_error("context Dungeon {\n fn f(a: Int): Int {\n b where Even\n } = a\n}"),
        "`b` isn't a parameter, so it can't have constraints here"
    );
}

#[test]
fn reads_a_channel() {
    let source = "context Kitchen {\n    channel Orders: Order where Length(0, 8)\n}";
    let file = parse_ok(source);

    let ContextItem::Channel(orders) = &only_context(&file).items[0] else {
        panic!("expected a channel")
    };

    assert_eq!(orders.name.name, "Orders");
    assert_eq!(orders.item.text(), "Order");
    assert_eq!(orders.constraints[0].text(), "Length(0, 8)");
}

/// `channel` is only special where a declaration starts, so a value can
/// still be called `channel`.
#[test]
fn reads_channel_as_a_name_elsewhere() {
    parse_ok("context Mixer {\n    fn louder(channel: Int): Int = channel + 1\n}");
}

#[test]
fn asks_how_many_a_channel_holds() {
    assert_eq!(
        parse_error("context Kitchen {\n    channel Orders: Order\n}"),
        "a channel holds a fixed number of values: write how many after its type, as in `channel Orders: Order where Length(0, 8)`"
    );
}

#[test]
fn keeps_every_name_written_with_dots() {
    let source = "context Shop {\n    fn f(day: Std.Time.Date): Int = hero.health + Std.Time.days_between(day, day) + count\n}";
    let file = parse_ok(source);

    let names: Vec<String> = file.dotted_names.iter().map(|name| name.text()).collect();

    assert_eq!(
        names,
        vec!["Std.Time.Date", "hero.health", "Std.Time.days_between"]
    );
}

/// `from` written inside the braces, after one name, gets one error that
/// says where it goes, not one for each word after it.
#[test]
fn explains_that_from_goes_after_the_braces() {
    assert_eq!(
        parse_error(
            "context Game {\n service Play {\n calls { Console as console, Files from Std.Files }\n }\n}"
        ),
        "`from` goes after the `}` and applies to every port in the list: put `Files` in a `calls` of its own, `calls { Files } from Std.Files`"
    );

    assert_eq!(
        parse_error("context Notes {\n import { Note, FileError from Std.Files } from Library\n}"),
        "`from` goes after the `}` and applies to every name in the list: put `FileError` in an `import` of its own, `import { FileError } from Std.Files`"
    );
}

/// A body written without `=` reads as a contract block, so a statement in
/// it gets a message that names the contract block and shows the `=`.
#[test]
fn explains_a_body_written_without_equals() {
    let starts = [
        "let y = x",
        "set total = 1",
        "loop {\n break\n }",
        "break",
        "if x > 1 { 1 }",
    ];

    for start in starts {
        assert_eq!(
            parse_error(&format!(
                "context Shipping {{\n fn f(x: Int): Int {{\n {start}\n x\n }}\n}}"
            )),
            "`{ ... }` straight after the signature is the contract block, which holds constraints, not a body: write `fn f(...): Int = { ... }`",
            "{start}"
        );
    }

    assert_eq!(
        parse_error("context Shipping {\n fn f(): Int where Range(1, 9) {\n let y = 1\n y\n }\n}"),
        "`{ ... }` straight after the signature is the contract block, which holds constraints, not a body: write `fn f(): Int where Range(1, 9) = { ... }`"
    );
}

/// An operation's form in the message is written as in its service.
#[test]
fn explains_an_operation_body_written_without_equals() {
    assert_eq!(
        parse_error(
            "context Shipping {\n service Run {\n fn describe(x: Int): String {\n let y = x\n \"y\"\n }\n }\n}"
        ),
        "`{ ... }` straight after the signature is the contract block, which holds constraints, not a body: write `fn describe(...): String = { ... }`"
    );
}

/// When the contract block already holds lines, the body goes after it.
#[test]
fn explains_a_body_run_into_its_contract_block() {
    assert_eq!(
        parse_error(
            "context Shipping {\n service Run {\n fn start(x: Int) {\n calls { Console }\n x > 0\n let y = x\n Console.print(\"y\")\n }\n }\n}"
        ),
        "`{ ... }` straight after the signature is the contract block, which holds constraints, not a body: end it before `let` and write the body after `=`: `fn start(...) { ... } = { ... }`"
    );
}

/// A mistake in a contract line itself keeps its own message.
#[test]
fn keeps_the_message_for_a_broken_contract_line() {
    assert_eq!(
        parse_error("context Shipping {\n fn f(x: Int): Int {\n x >\n } = x\n}"),
        "expected an expression, found `}`"
    );
}

/// A constant takes constraints after its type, like a field.
#[test]
fn reads_a_constant_with_constraints() {
    let file = parse_ok("context Shop {\n const MAX_N: Int where Range(0, 9) = 3\n}");

    let [ContextItem::Const(constant)] = &only_context(&file).items[..] else {
        panic!("expected a constant")
    };

    let written: Vec<String> = constant.constraints.iter().map(|c| c.text()).collect();
    assert_eq!(written, vec!["Range(0, 9)"]);
}

/// Each construct Croft no longer has gets an error that says what to
/// write instead.
#[test]
fn explains_what_replaced_a_removed_declaration() {
    assert_eq!(
        parse_error("domain Game {\n contexts { Dungeon }\n} = Unit"),
        "`domain` was removed from Croft: a program starts at the `main` under its target in croft.toml, such as `main = \"Snake.Play.play\"`"
    );

    let removed = [
        ("aggregate Cart {\n id: Int\n }", "`aggregate` was removed from Croft: use a `value` and a service"),
        ("entity Line { at: Int }", "`entity` was removed from Croft: use a `value`"),
        ("identity CartId for Cart: Int", "`identity` was removed from Croft: use a `value` with one field, such as `value RoomId: Int where Range(1, 20)`"),
        ("policy Notify when Cart.Emptied = Unit", "`policy` was removed from Croft: call what it did from the service that needs it"),
        ("repository Carts for Cart", "`repository` was removed from Croft: declare a `port` for what the program saves and loads"),
        ("translation price(cart: Cart): Int = 0", "`translation` was removed from Croft: use a `fn`"),
        ("event Emptied {}", "`event` was removed from Croft: call what should happen next from the service"),
    ];

    for (declaration, message) in removed {
        assert_eq!(
            parse_error(&format!("context Shop {{\n {declaration}\n}}")),
            message
        );
    }
}

/// `issue` and `emit` are statements Croft no longer has.
#[test]
fn explains_what_replaced_a_removed_statement() {
    assert_eq!(
        parse_error("context Shop {\n fn f(cart: Cart) = {\n issue Empty on cart\n }\n}"),
        "`issue` was removed from Croft: call a `fn` that gives back the changed value"
    );
    assert_eq!(
        parse_error("context Shop {\n fn f() = {\n emit Emptied\n }\n}"),
        "`emit` was removed from Croft: call what should happen next from the service"
    );
}

/// The removed words aren't keywords any more, so they can be names.
#[test]
fn reads_a_removed_word_as_a_name() {
    let file = parse_ok(
        "context Shop {\n value Order { event: Int, command: Int, domain: Int }\n fn policy(issue: Int): Int = issue\n}",
    );

    assert_eq!(only_context(&file).items.len(), 2);
}

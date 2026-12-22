//! Parser tests for declarations.

use super::{only_context, parse_error, parse_ok};
use crate::ast::ContextItem;

#[test]
fn reads_a_context_header_as_the_rest_of_the_file() {
    let file = parse_ok("module dungeon\n\nconst MAX: Int = 16\nstruct RoomId: Int\n");
    let context = only_context(&file);
    assert_eq!(context.name.name, "dungeon");
    assert_eq!(context.items.len(), 2);
}

#[test]
fn reads_rules_on_fields_and_parameters() {
    let source =
        "module dungeon\nstruct Room {\n    enemies: List<Enemy & Alive> & Length(0, 16)\n}\n\
                  fn heal(amount: Int & Range(1, 50), times: Int): Int { amount }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Value(room) = &items[0] else {
        panic!("expected a value")
    };

    let constraints = &room.fields[0].constraints;
    assert_eq!(constraints.len(), 1);
    assert_eq!(room.fields[0].ty.arguments[0].constraints.len(), 1);

    let ContextItem::Function(heal) = &items[1] else {
        panic!("expected a function")
    };

    let parameters = heal.parameters.as_ref().unwrap();
    assert_eq!(parameters.len(), 2);
    assert_eq!(parameters[0].constraints.len(), 1);
}

#[test]
fn reads_a_constraint_on_each_type_argument() {
    let source = "module ports\nstruct Manifest {\n    names: Map<String & Length(0, 64), String & Length(0, 256)> & Length(0, 16)\n    crew: List<List<String & Length(1, 8)> & Length(0, 4)>\n}\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Value(manifest) = &items[0] else {
        panic!("expected a value")
    };

    let names = &manifest.fields[0];
    let lengths: Vec<String> = (names.ty.arguments.iter())
        .flat_map(|argument| argument.constraints.iter().map(|c| c.text()))
        .collect();

    assert_eq!(lengths, ["Length(0, 64)", "Length(0, 256)"]);
    assert_eq!(names.constraints.len(), 1);

    let rows = &manifest.fields[1].ty.arguments[0];
    let row_lengths: Vec<String> = rows.constraints.iter().map(|c| c.text()).collect();
    assert_eq!(row_lengths, ["Length(0, 4)"]);
    assert_eq!(rows.arguments[0].constraints.len(), 1);
}

/// Several constraints chain with `&`, inside angle brackets too.
#[test]
fn reads_chained_constraints() {
    let source = "module trips\nstruct Trip {\n  legs: List<Leg & GoesSomewhere & Short> & Length(0, 9)\n}\n";
    let file = parse_ok(source);

    let ContextItem::Value(trip) = &only_context(&file).items[0] else {
        panic!("expected a struct")
    };

    let legs = &trip.fields[0];
    let items: Vec<String> = legs.ty.arguments[0]
        .constraints
        .iter()
        .map(|c| c.text())
        .collect();

    assert_eq!(items, ["GoesSomewhere", "Short"]);
    assert_eq!(legs.ty.text(), "List<Leg & GoesSomewhere & Short>");
    assert_eq!(legs.constraints[0].text(), "Length(0, 9)");
}

#[test]
fn explains_that_each_goes_on_the_item_type() {
    let source = "module ports\nstruct Manifest {\n    names: List<String> & each Short\n}\n";

    assert_eq!(
        parse_error(source),
        "`each` was removed from Croft: a rule for every item goes on the item type, as in `List<Item & Short>`"
    );
}

#[test]
fn explains_that_where_became_an_ampersand() {
    let source = "module ports\nfn f(n: Int where Range(0, 9), Even): Int {\n  n\n}\n";

    assert_eq!(
        parse_error(source),
        "`where` was removed from Croft: constraints follow the type, each after `&`, as in `Int & Range(0, 9) & Even`"
    );
}

/// An item's constraint with `or` on a parameter's list is kept on the
/// parameter as a check of each item, since the call is what fails.
#[test]
fn moves_an_item_error_onto_its_parameter() {
    let source =
        "module ports\nfn load(names: List<String & Length(0, 8) or TooLong>): Int { 0 }\n";
    let file = parse_ok(source);

    let ContextItem::Function(load) = &only_context(&file).items[0] else {
        panic!("expected a function");
    };

    let names = &load.parameters.as_ref().expect("parameters")[0];

    assert!(names.types[0].arguments[0].constraints.is_empty());
    assert_eq!(names.constraints.len(), 1);
    assert!(names.constraints[0].each);
    assert_eq!(names.constraints[0].name.text(), "Length");
    assert!(names.constraints[0].error.is_some());
}

/// The error after `or` in angle brackets stops before the `>`.
#[test]
fn reads_an_item_error_before_the_closing_bracket() {
    let source =
        "module ports\nstruct Doses {\n all: List<Int & Even or OddDose> & Length(0, 4)\n}\n";
    let file = parse_ok(source);

    let ContextItem::Value(doses) = &only_context(&file).items[0] else {
        panic!("expected a struct");
    };

    let item = &doses.fields[0].ty.arguments[0];

    assert_eq!(item.constraints.len(), 1);
    assert!(item.constraints[0].error.is_some());
    assert_eq!(doses.fields[0].constraints.len(), 1);
}

/// The constraints on the only parameter of the only function in `source`,
/// each as written, error included.
fn parameter_constraints(source: &str) -> Vec<String> {
    let file = parse_ok(source);

    let ContextItem::Function(function) = &only_context(&file).items[0] else {
        panic!("expected a function");
    };

    let parameter = &function.parameters.as_ref().expect("parameters")[0];

    parameter
        .constraints
        .iter()
        .map(|constraint| match &constraint.error {
            Some(error) => format!("{} or {}", constraint.text(), error.text()),
            None => constraint.text(),
        })
        .collect()
}

/// The error after `or` ends before the next `&`, so another constraint can
/// follow it, whether the error is a name, a variant call or a struct.
#[test]
fn ends_a_constraint_error_before_the_next_constraint() {
    let cases = [
        ("OffGrid", "OffGrid"),
        ("Grid.Off(column)", "Grid.Off(column)"),
        ("OffGrid { column }", "OffGrid { column }"),
    ];

    for (error, expected) in cases {
        let source = format!(
            "module grid\nfn a(column: Int & Range(0, 9) or {error} & Even): Int {{ column }}\n"
        );

        assert_eq!(
            parameter_constraints(&source),
            vec![format!("Range(0, 9) or {expected}"), "Even".to_string()],
            "{source}"
        );
    }
}

/// In angle brackets, the error after `or` ends before the next `&` too.
#[test]
fn ends_an_item_error_before_the_next_constraint() {
    for error in ["OddDose", "Doses.Odd(1)", "OddDose { dose: 1 }"] {
        let source = format!(
            "module ports\nfn load(all: List<Int & Even or {error} & Small>): Int {{ 0 }}\n"
        );
        let file = parse_ok(&source);

        let ContextItem::Function(load) = &only_context(&file).items[0] else {
            panic!("expected a function");
        };

        let all = &load.parameters.as_ref().expect("parameters")[0];
        let item = &all.types[0].arguments[0];

        assert_eq!(all.constraints.len(), 1, "{source}");
        assert_eq!(all.constraints[0].name.text(), "Even");
        assert_eq!(
            all.constraints[0].error.as_ref().map(|error| error.text()),
            Some(error.to_string())
        );
        assert_eq!(item.constraints.len(), 1, "{source}");
        assert_eq!(item.constraints[0].name.text(), "Small");
    }
}

/// `error` declares an error with fields, with none, or with variants,
/// and stays a name everywhere else.
#[test]
fn reads_each_form_of_error() {
    let source = "module ferries\n\
                  error Overbooked { requested: Int }\n\
                  error Closed\n\
                  error FerryError {\n  Cancelled\n  NoSailing(route: Int)\n  ..Overbooked\n}\n\
                  fn f(error: Int): Int { error }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Error(overbooked) = &items[0] else {
        panic!("expected an error with fields");
    };

    assert_eq!(overbooked.fields.len(), 1);
    assert!(matches!(&items[1], ContextItem::Error(closed) if closed.fields.is_empty()));

    let ContextItem::Enum(ferry) = &items[2] else {
        panic!("expected an error with variants");
    };

    assert!(ferry.error);
    assert_eq!(ferry.variants.len(), 2);
    assert_eq!(ferry.includes[0].text(), "Overbooked");
}

#[test]
fn says_an_error_has_fields_or_variants() {
    let source = "module ferries\nerror FerryError {\n  reason: String\n  Cancelled\n}\n";

    assert_eq!(
        parse_error(source),
        "`FerryError` has both fields and variants, and an error has one or the other: write \
         `error FerryError { reason: String }` for fields, or `error FerryError { Closed, \
         ..Overbooked }` for variants"
    );
}

#[test]
fn reads_enums_with_data_and_includes() {
    let source = "module dungeon\nenum GameError {\n    ..Room.Error\n    \
                  Coins(count: Int & Range(1, 99))\n    Flask\n}\n";
    let file = parse_ok(source);

    let ContextItem::Enum(error) = &only_context(&file).items[0] else {
        panic!("expected an enum")
    };

    assert_eq!(error.includes[0].text(), "Room.Error");
    assert_eq!(error.variants.len(), 2);
    assert_eq!(error.variants[0].fields[0].constraints.len(), 1);
}

#[test]
fn keeps_doc_comments() {
    let file = parse_ok(
        "// Rooms and what is in them.\nmodule dungeon\n// Moves the player.\nfn walk(): Unit { Unit }\n",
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
        "/* Rooms and what is in them. */\nmodule dungeon\n/**\n * Moves the player.\n */\nfn walk(/* how far */ steps: Int): Unit { Unit }\n",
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
        "module dungeon\nconst A: Int = 1 // one\nconst B: Int = 2 /* two */\n\
         fn walk(): Unit { Unit }\n",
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
fn reads_a_file_without_a_header_line_as_the_root_module() {
    let file = parse_ok("// The limit.\nconst LIMIT: Int = 3");
    let module = only_context(&file);

    assert_eq!(module.name.name, "");
    assert_eq!(module.doc, ["The limit."]);
    assert_eq!(module.items.len(), 1);
}

#[test]
fn reads_export_decorators() {
    let file = parse_ok(
        "module fares\n\n// A fare.\n@export\nstruct Fare { pence: Int }\n@export\nfn free(): Fare { Fare { pence: 0 } }\nconst HIDDEN: Int = 1\n",
    );
    let module = only_context(&file);
    let exported: Vec<String> = (module.items.iter())
        .filter_map(|item| match item {
            ContextItem::Export(paths) => Some(paths[0].text()),
            _ => None,
        })
        .collect();

    assert_eq!(module.name.name, "fares");
    assert_eq!(exported, ["Fare", "free"]);

    let ContextItem::Value(fare) = &module.items[0] else {
        panic!("expected the value first");
    };

    assert_eq!(fare.doc, ["A fare."]);
}

#[test]
fn explains_what_replaced_contexts_and_export_lists() {
    let context = "`context` was removed from Croft: start the file with `module name`";

    assert_eq!(
        parse_error("context Dungeon\nconst LIMIT: Int = 3\n"),
        context
    );
    assert_eq!(parse_error("context Dungeon {\n}\n"), context);
    assert_eq!(parse_error("module dungeon\ncontext Rooms {\n}\n"), context);

    assert_eq!(
        parse_error("module dungeon\nexport { LIMIT }\nconst LIMIT: Int = 3\n"),
        "`export { ... }` was removed from Croft: write `@export` on the line above each declaration it listed"
    );
}

#[test]
fn explains_how_modules_and_decorators_are_written() {
    assert_eq!(
        parse_error("module FerryRoutes\n"),
        "module names are written in snake_case: `module ferry_routes`"
    );
    assert_eq!(
        parse_error("module tides.charts\n"),
        "a module's name is one word in snake_case, such as `module fares`"
    );
    assert_eq!(
        parse_error("module match\n"),
        "`match` is a keyword, so it can't name a module"
    );
    assert_eq!(
        parse_error("module fares\n@export(now)\nfn run() { Unit }\n"),
        "`@export` takes no arguments"
    );
    assert_eq!(
        parse_error("module fares\n@export, @export\nfn run() { Unit }\n"),
        "`@export` is written twice here"
    );
    assert_eq!(
        parse_error("module fares\n@export\nimport { trim } from std.text\n"),
        "`@export` goes on a declaration, and an import can't be exported"
    );
}

#[test]
fn explains_that_publish_is_now_export() {
    assert_eq!(
        parse_error("module dungeon\npublish { RoomId, Room.EnemyDefeated }\n"),
        "`export { ... }` was removed from Croft: write `@export` on the line above each declaration it listed"
    );
}

#[test]
fn explains_that_use_is_now_import() {
    assert_eq!(
        parse_error("module scoring\nuse { EnemyId as Enemy } from dungeon\n"),
        "`use` is now `import`: `import { EnemyId as Enemy } from dungeon`"
    );
}

#[test]
fn reads_names_after_as_in_import() {
    let file = parse_ok(
        "module scoring\nimport { Room.EnemyDefeated as Defeated, RoomId } from dungeon\n",
    );

    let ContextItem::Import(import) = &only_context(&file).items[0] else {
        panic!("expected an import")
    };

    let local: Vec<String> = import.names.iter().map(|n| n.local_name()).collect();
    assert_eq!(local, ["Defeated", "RoomId"]);
}

/// A contract block, braces between the signature and an `=`, is gone:
/// its rules go on the parameters.
#[test]
fn explains_that_contract_blocks_were_removed() {
    assert_eq!(
        parse_error("module dungeon\nfn attack(low: Int, high: Int) {\n  low <= high\n} = high\n"),
        "contract blocks were removed from Croft: put each rule on the parameter it checks with `&`, where it can read the parameters before it, as in `high: Int & AtLeast(low)`, and write the body in braces with no `=`"
    );
}

#[test]
fn reads_a_channel() {
    let source = "module kitchen\nchannel orders: Channel<Order> & Length(0, 8)\n";
    let file = parse_ok(source);

    let ContextItem::Channel(orders) = &only_context(&file).items[0] else {
        panic!("expected a channel")
    };

    assert_eq!(orders.name.name, "orders");
    assert_eq!(orders.item.text(), "Order");
    assert_eq!(orders.constraints[0].text(), "Length(0, 8)");
}

/// `channel` is only special where a declaration starts, so a value can
/// still be called `channel`.
#[test]
fn reads_channel_as_a_name_elsewhere() {
    parse_ok("module mixer\nfn louder(channel: Int): Int { channel + 1 }\n");
}

#[test]
fn asks_how_many_a_channel_holds() {
    assert_eq!(
        parse_error("module kitchen\nchannel orders: Channel<Order>\n"),
        "a channel holds a fixed number of messages: write how many after its type, as in `channel orders: Channel<Order> & Length(0, 8)`"
    );
    assert_eq!(
        parse_error("module kitchen\nchannel Orders: Channel<Order> & Length(0, 8)\n"),
        "a channel's name is written in snake_case, as other values are: `channel orders`"
    );
}

/// A channel with no count is reported at its own name, not at whatever
/// comes on the next line.
#[test]
fn reports_a_channel_with_no_count_at_its_name() {
    let source = "module kitchen\nchannel orders: Channel<Order>\n\nfn main() {}\n";
    let error = super::super::parse(source, crate::span::SourceId(0)).expect_err("an error");

    assert_eq!(
        (error.span.line, error.span.column),
        (2, 9),
        "{}",
        error.message
    );
}

/// The old form wrote the message type alone, with the count after it.
#[test]
fn shows_the_bracketed_form_for_the_old_one() {
    assert_eq!(
        parse_error("module kitchen\nchannel orders: Order & Length(0, 8)\n"),
        "a channel names the type of its messages in brackets, as a list does: write `channel orders: Channel<Order> & Length(0, 8)`"
    );
    assert_eq!(
        parse_error("module kitchen\nchannel lines: String & Length(0, 4)\n"),
        "a channel names the type of its messages in brackets, as a list does: write `channel lines: Channel<String & Length(0, 32)> & Length(0, 4)`"
    );
    assert_eq!(
        parse_error("module kitchen\nchannel lines: List<Int>\n"),
        "a channel names the type of its messages in brackets, as a list does: write `channel lines: Channel<List<Int> & Length(0, 16)> & Length(0, 8)`"
    );
}

#[test]
fn keeps_every_name_written_with_dots() {
    let source = "module shop\nfn f(day: std.time.Date): Int { hero.health + std.time.days_between(day, day) + count }\n";
    let file = parse_ok(source);

    let names: Vec<String> = file.dotted_names.iter().map(|name| name.text()).collect();

    assert_eq!(
        names,
        vec!["std.time.Date", "hero.health", "std.time.days_between"]
    );
}

/// `from` written inside the braces, after one name, gets one error that
/// says where it goes, not one for each word after it.
#[test]
fn explains_that_from_goes_after_the_braces() {
    assert_eq!(
        parse_error("module notes\nimport { Note, FileError from std.files } from Library\n"),
        "`from` goes after the `}` and applies to every name in the list: put `FileError` in an `import` of its own, `import { FileError } from std.files`"
    );
}

/// A body goes in braces after the signature, so the old `=` before it
/// gets an error that shows the braces form, for a one-expression body too.
#[test]
fn explains_a_body_written_after_equals() {
    assert_eq!(
        parse_error("module shipping\nfn f(x: Int): Int = {\n  x\n}\n"),
        "a body goes in braces straight after the signature, with no `=`: `fn f(...): Int { ... }`"
    );
    assert_eq!(
        parse_error("module shipping\nfn f(): Int & Range(1, 9) = 3\n"),
        "a body goes in braces straight after the signature, with no `=`: `fn f(): Int & Range(1, 9) { ... }`"
    );
    assert_eq!(
        parse_error("module shipping\n@constraint\nfn Even(n: Int): Bool = n % 2 == 0\n"),
        "a body goes in braces straight after the signature, with no `=`: `fn Even(...): Bool { ... }`"
    );
}

/// A named signature is a type, so braces after it are an error.
#[test]
fn explains_that_a_signature_has_no_body() {
    assert_eq!(
        parse_error("module shipping\nsignature Checked(miles: Int): Int {\n  miles > 0\n}\n"),
        "a named signature is a type, so it has no body: take the braces off `Checked`, and write a function that fits it to give one"
    );
}

/// A `fn` with no body is a port function or a named signature.
#[test]
fn asks_for_a_body_or_a_decorator() {
    assert_eq!(
        parse_error("module shipping\nfn fare(n: Int): Int\n"),
        "`fare` has no body: write it in braces after the signature, `fn fare(...) { ... }`, put `@port` above it for a port function, or write `signature` in place of `fn` for a named signature"
    );
}

/// A constant takes constraints after its type, like a field.
#[test]
fn reads_a_constant_with_constraints() {
    let file = parse_ok("module shop\nconst MAX_N: Int & Range(0, 9) = 3\n");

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
        "`domain` was removed from Croft: a program starts at `fn main()` in its root module"
    );

    let removed = [
        ("aggregate Cart {\n id: Int\n }", "`aggregate` was removed from Croft: use a `struct` and functions"),
        ("entity Line { at: Int }", "`entity` was removed from Croft: use a `struct`"),
        ("identity CartId for Cart: Int", "`identity` was removed from Croft: use a `struct` with one value, such as `struct RoomId: Int & Range(1, 20)`"),
        ("policy Notify when Cart.Emptied = Unit", "`policy` was removed from Croft: call what it did from the function that needs it"),
        ("repository Carts for Cart", "`repository` was removed from Croft: declare `@port` functions for what the program saves and loads"),
        ("translation price(cart: Cart): Int = 0", "`translation` was removed from Croft: use a `fn`"),
        ("event Emptied {}", "`event` was removed from Croft: call what should happen next from the function"),
    ];

    for (declaration, message) in removed {
        assert_eq!(
            parse_error(&format!("module shop\n{declaration}\n")),
            message
        );
    }
}

/// `issue` and `emit` are statements Croft no longer has.
#[test]
fn explains_what_replaced_a_removed_statement() {
    assert_eq!(
        parse_error("module shop\nfn f(cart: Cart) {\nissue Empty on cart\n}\n"),
        "`issue` was removed from Croft: call a `fn` that gives back the changed value"
    );
    assert_eq!(
        parse_error("module shop\nfn f() {\nemit Emptied\n}\n"),
        "`emit` was removed from Croft: call what should happen next from the function"
    );
}

/// The removed words aren't keywords any more, so they can be names.
#[test]
fn reads_a_removed_word_as_a_name() {
    let file = parse_ok(
        "module shop\nstruct Order { event: Int, command: Int, domain: Int }\nfn policy(issue: Int): Int { issue }\n",
    );

    assert_eq!(only_context(&file).items.len(), 2);
}

/// The old `constraint` declaration is an error showing the `@constraint fn`
/// that replaced it, with the constraint's own name and parameters, and
/// `constraint` is a plain name everywhere else.
#[test]
fn explains_the_old_constraint_declaration() {
    assert_eq!(
        parse_error("module shipping\nconstraint Even(n: Int) { n % 2 == 0 }\n"),
        "`constraint` was removed from Croft: a constraint is a function the checker calls, so write `fn Even(n: Int): Bool { ... }` with `@constraint` on the line above"
    );

    assert_eq!(
        parse_error(
            "module shipping\n@export\nconstraint Between(n: Int,\n  low: Int & Range(0, 9), high: Int) = n >= low && n <= high\n"
        ),
        "`constraint` was removed from Croft: a constraint is a function the checker calls, so write `fn Between(n: Int, low: Int & Range(0, 9), high: Int): Bool { ... }` with `@constraint` on the line above"
    );

    parse_ok("module shipping\nstruct Rule { constraint: Int }\nfn constraint(constraint: Int): Int { let checked = constraint\n checked }\n");
}

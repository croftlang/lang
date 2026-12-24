//! Decorators, port and adapter functions, `let mut` and assignment, and
//! the errors for the services, ports, adapters, `calls` and `set` they
//! replaced.

use super::{only_context, parse_error, parse_ok, statements};
use crate::ast::{ContextItem, ExprKind, FunctionKind, Statement};

#[test]
fn reads_decorators_on_one_line_or_stacked() {
    let source = "module console\n@export, @port\nfn print(text: String)\n\n@io\n@export\nfn greet() { print(\"hi\") }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Function(print) = &items[0] else {
        panic!("expected a function")
    };

    assert!(print.has("port") && print.has("export"));
    assert!(print.body.is_none());
    assert!(matches!(&items[1], ContextItem::Export(_)));

    let ContextItem::Function(greet) = &items[2] else {
        panic!("expected a function")
    };

    assert!(greet.has("io") && greet.is_marked_io());
}

#[test]
fn reads_decorators_on_one_line_and_on_the_next() {
    let source = "module jobs\n@export, @io\n@task\nfn run() { Unit }\n";
    let file = parse_ok(source);

    let ContextItem::Function(run) = &only_context(&file).items[0] else {
        panic!("expected a function")
    };

    let names: Vec<&str> = (run.decorators.iter())
        .map(|d| d.name.name.as_str())
        .collect();
    assert_eq!(names, ["export", "io", "task"]);
}

/// Decorators on one line are separated by commas, as fields are, and
/// never share their line with the declaration.
#[test]
fn reports_decorators_written_on_one_line_wrongly() {
    let cases = [
        (
            "module m\n@export @io\nfn my_function() { Unit }\n",
            "decorators on the same line are separated by commas: `@export, @io`",
        ),
        (
            "module m\n@io fn my_function() { Unit }\n",
            "`@io` goes on its own line above `fn my_function`",
        ),
        (
            "module m\n@export, @io fn my_function() { Unit }\n",
            "decorators go on their own line above `fn my_function`, separated by commas: `@export, @io`",
        ),
        (
            "module m\n@task\n@export, @io fn my_function() { Unit }\n",
            "decorators go on their own line above `fn my_function`, separated by commas: `@export, @io`",
        ),
        (
            "module m\n@export struct Edge { from: Int }\n",
            "`@export` goes on its own line above `struct Edge`",
        ),
        (
            "module m\n@adapter(console.print), @io fn print(text: String) { Unit }\n",
            "decorators go on their own line above `fn print`, separated by commas: `@adapter(console.print), @io`",
        ),
        (
            "module m\n@export,\n@io\nfn f() { Unit }\n",
            "decorators on separate lines need no comma: take it off `@export,`, or write `@export, @io` on one line",
        ),
        (
            "module m\n@io,\nfn f() { Unit }\n",
            "`@io,` needs another decorator after it on the same line, such as `@export, @io`",
        ),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

#[test]
fn reads_the_port_an_adapter_fills() {
    let source = "module posix\n@adapter(console.print)\nfn print(text: String) { native posix_print(text) }\n";
    let file = parse_ok(source);

    let [ContextItem::Function(adapter)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(
        adapter.adapted_port().map(|p| p.text()),
        Some("console.print".to_string())
    );
    assert!(adapter.is_marked_io());
}

#[test]
fn reads_a_named_signature_and_a_task() {
    let source = "module site\n@io\nsignature Handler(request: Request): Response\n\n@task\nfn quote(route: Route) { Unit }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Signature(handler) = &items[0] else {
        panic!("expected a signature")
    };

    assert_eq!(handler.kind, FunctionKind::Signature);
    assert!(handler.has("io") && handler.body.is_none());

    let ContextItem::Function(quote) = &items[1] else {
        panic!("expected a function")
    };

    assert!(quote.has("task"));
}

#[test]
fn reads_signature_as_a_name_outside_a_declaration() {
    let source = "module site\nstruct Sent {\n  signature: String & Length(0, 8)\n}\n\nfn signature(signature: Int): Int {\n  let signature = signature + 1\n  signature\n}\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    assert!(matches!(&items[0], ContextItem::Value(_)));
    assert!(matches!(&items[1], ContextItem::Function(f) if f.name.name == "signature"));
}

#[test]
fn shows_the_signature_line_that_replaced_the_decorator() {
    let cases = [
        (
            "module site\n@signature\nfn Handler(request: Request): Response\n",
            "`@signature` was removed from Croft: a named signature is a type, so it has its own keyword: write `signature Handler(request: Request): Response`",
        ),
        (
            "module site\n@io @signature\nfn Note(entry: String): Unit\n",
            "`@signature` was removed from Croft: a named signature is a type, so it has its own keyword: write `signature Note(entry: String): Unit`",
        ),
        (
            "module site\n@signature @export\nfn Fare(\n  miles: Int & Range(0, 500),\n): Int // a fare\n\nfn f() { 1 }\n",
            "`@signature` was removed from Croft: a named signature is a type, so it has its own keyword: write `signature Fare(miles: Int & Range(0, 500)): Int`",
        ),
        (
            "module site\n@signature\nstruct Spot { x: Int }\n",
            "`@signature` was removed from Croft: a named signature is a type, so it has its own keyword: write `signature Handler(request: Request): Response`",
        ),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

#[test]
fn keeps_a_signature_to_io_and_export() {
    let cases = [
        (
            "module m\n@task\nsignature Handler(n: Int): Int\n",
            "`@task` can't go on named signature `Handler`: only `@io` and `@export` go above a `signature`",
        ),
        (
            "module m\n@port\nsignature Handler(n: Int): Int\n",
            "`@port` can't go on named signature `Handler`: only `@io` and `@export` go above a `signature`",
        ),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }

    let file = parse_ok("module m\n@export, @io\nsignature Handler(n: Int): Int\n");
    let items = &only_context(&file).items;

    assert!(matches!(&items[0], ContextItem::Signature(s) if s.has("io")));
    assert!(matches!(&items[1], ContextItem::Export(_)));
}

#[test]
fn reports_decorators_written_wrongly() {
    let cases = [
        (
            "module m\n@pure\nfn f() { 1 }\n",
            "there's no decorator `@pure`: they're `@export`, `@extern`, `@port`, `@adapter(...)`, `@task`, `@io` and `@constraint`",
        ),
        ("module m\n@io(fast)\nfn f() { 1 }\n", "`@io` takes no arguments"),
        (
            "module m\n@adapter(print)\nfn print(text: String) { Unit }\n",
            "`@adapter` names the port function it fills, with its module in front: `@adapter(console.print)`",
        ),
        ("module m\n@io\nstruct Spot { x: Int }\n", "`@io` goes on a `fn`"),
        (
            "module m\n@port, @task\nfn f()\n",
            "a function can't be both `@port` and `@task`",
        ),
        (
            "module m\n@port\nfn f(): Int { 1 }\n",
            "a port function has no body, since each target's adapter gives it one: take the braces off `f`, and put any rule they held on a parameter with `&`, as in `high: Int & AtLeast(low)`",
        ),
        (
            "module m\n@task\nfn f(): Int { 1 }\n",
            "task `f` gives back nothing, so it has no result type",
        ),
        ("module m\n@io, @io\nfn f() { 1 }\n", "`@io` is written twice here"),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

#[test]
fn reads_an_extern_function_with_or_without_export() {
    let source = "module site\n@extern\nfn add(a: Int, b: Int): Int { a + b }\n\n@export, @extern\nfn twice(a: Int): Int { a * 2 }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Function(add) = &items[0] else {
        panic!("expected a function")
    };

    assert!(add.has("extern") && !add.has("export"));
    assert_eq!(add.kind, FunctionKind::Function);

    // `@extern` alone doesn't let other modules use it: only `@export` does.
    assert!(matches!(&items[1], ContextItem::Function(twice) if twice.has("extern")));
    assert!(matches!(&items[2], ContextItem::Export(_)));
    assert_eq!(items.len(), 3);
}

#[test]
fn reports_extern_where_c_cant_call_it() {
    let cases = [
        (
            "module m\n@extern, @port\nfn f(n: Int): Int\n",
            "`@extern` can't go on a `@port` function: C outside the program can only call a plain function with a body, such as `fn f(...) { ... }`",
        ),
        (
            "module m\n@extern\n@adapter(console.print)\nfn print(text: String) { Unit }\n",
            "`@extern` can't go on an `@adapter` function: C outside the program can only call a plain function with a body, such as `fn print(...) { ... }`",
        ),
        (
            "module m\n@extern\nsignature Handler(n: Int): Int\n",
            "`@extern` can't go on a named signature: C outside the program can only call a plain function with a body, such as `fn Handler(...) { ... }`",
        ),
        (
            "module m\n@extern, @task\nfn f(n: Int) { Unit }\n",
            "`@extern` can't go on a `@task` function: C outside the program can only call a plain function with a body, such as `fn f(...) { ... }`",
        ),
        (
            "module m\n@extern\nfn first<T>(items: List<T>): Option<T> { items.first() }\n",
            "`@extern` function `first` can't have type parameters: C outside the program calls it by one C name, and a generic function has one for each type it's used with",
        ),
        ("module m\n@extern\nstruct Spot { x: Int }\n", "`@extern` goes on a `fn`"),
        (
            "module m\n@extern\nlet mut count: Int & Range(0, 9) = 0\n",
            "`@extern` goes on a `fn`",
        ),
        ("module m\n@extern, @extern\nfn f() { 1 }\n", "`@extern` is written twice here"),
        ("module m\n@extern(c)\nfn f() { 1 }\n", "`@extern` takes no arguments"),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

#[test]
fn a_signature_has_no_body_or_type_parameters() {
    assert_eq!(
        parse_error("module site\nsignature Handler(request: Request): Response { request }\n"),
        "a named signature is a type, so it has no body: take the braces off `Handler`, and write a function that fits it to give one"
    );
    assert_eq!(
        parse_error("module site\nsignature Pick<T>(item: T): T\n"),
        "named signature `Pick` can't have type parameters yet: write one for each type it's used with"
    );
    assert_eq!(
        parse_error("module site\nsignature Tick: Int\n"),
        "a named signature lists its parameters, even when it has none: `signature Tick()`"
    );
    assert_eq!(
        parse_error("module site\nsignature Tick(): Int = { 1 }\n"),
        "a named signature is a type, so it has no body: end `Tick` after its result type, and write a function that fits it to give one"
    );
}

#[test]
fn reads_a_module_let_mut() {
    let file = parse_ok("module tally\nlet mut count: Int & Range(0, 9) = 0\n");

    let ContextItem::Const(count) = &only_context(&file).items[0] else {
        panic!("expected a module `let mut`")
    };

    assert!(count.mutable);
    assert_eq!(count.constraints.len(), 1);

    assert_eq!(
        parse_error("module tally\nlet count: Int = 0\n"),
        "a module-level `let` needs `mut`: write `let mut` for a value its functions change, or `const` for one that never changes"
    );
    assert_eq!(
        parse_error("module tally\nlet mut count = 0\n"),
        "a module's `let mut` says its type: `let mut count: Int = ...`"
    );
}

#[test]
fn keeps_a_module_let_mut_to_its_module() {
    assert_eq!(
        parse_error("module tally\n@export\nlet mut count: Int = 0\n"),
        "a module's `let mut` can't be exported: other modules change it by calling an `@io` function in its module"
    );
}

#[test]
fn reads_let_mut_and_assignment() {
    let body = statements("let mut total = 0\ntotal = total + 1\nbooking.children = 2");

    assert!(matches!(&body[0], Statement::Let { mutable: true, .. }));
    assert!(matches!(&body[1], Statement::Set(name, _) if name.name == "total"));

    // A field assignment is the whole value with that field changed.
    let Statement::Set(name, value) = &body[2] else {
        panic!("expected an assignment")
    };

    assert_eq!(name.name, "booking");
    assert!(matches!(&value.kind, ExprKind::With(_, fields) if fields[0].name.name == "children"));
    assert_eq!(value.text(), "{ ..booking, children: 2 }");

    let body = statements("trip.booking.children = 2");
    let Statement::Set(_, value) = &body[0] else {
        panic!("expected an assignment")
    };

    assert_eq!(
        value.text(),
        "{ ..trip, booking: { ..trip.booking, children: 2 } }"
    );
}

#[test]
fn shows_what_replaced_services_ports_adapters_calls_and_set() {
    let cases = [
        (
            "module m\nservice Play {\n  fn play() { Unit }\n}\n",
            "`service` was removed from Croft: write each operation as a `fn` in the module, with `@io` above those that reach a port",
        ),
        (
            "module m\nport Screen {\n  fn clear()\n}\n",
            "`port` was removed from Croft: write each operation as a `fn` with no body and `@port` above it",
        ),
        (
            "module m\nadapter Lcd for Screen {\n  fn clear() { Unit }\n}\n",
            "`adapter` was removed from Croft: write each operation as a `fn` with `@adapter(module.port_function)` above it, and each field as a `let mut` in its module",
        ),
        (
            "module m\nfn play() {\n  calls { Screen }\n} = Unit\n",
            "`calls` was removed from Croft: call a port function by its name, such as `print(text)`, from a function marked `@io`",
        ),
        (
            "module m\nfn play() {\n  set total = 1\n}\n",
            "`set` was removed from Croft: write `total = ...`, with `total` made `let mut`",
        ),
        (
            "module m\nfn play() {\n  f() = 1\n}\n",
            "only a name or one of its fields can be assigned, such as `total = 0` or `booking.children = 2`",
        ),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

#[test]
fn keeps_private_a_name_after_fn() {
    let source = "module dungeon\nfn private(a: Int): Int { a }\n";
    let file = parse_ok(source);

    let [ContextItem::Function(function)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(function.name.name, "private");
}

#[test]
fn shows_what_to_do_instead_of_private() {
    let functions = "`private` is gone: `dungeon`'s functions are private unless `@export` \
                     is written above them, so drop `private` from `helper`";

    for source in [
        "module dungeon\nprivate fn helper() { Unit }\n",
        "module dungeon\nfn private helper() = Unit\n",
        "module dungeon\n\nprivate fn helper() { Unit }\n",
    ] {
        assert_eq!(parse_error(source), functions, "{source}");
    }
}

#[test]
fn reads_a_constraint_function() {
    let source = "module numbers\n// At least `low`.\n@export\n@constraint\nfn AtLeast(value: Int, low: Int): Bool { value >= low }\n";
    let file = parse_ok(source);
    let items = &only_context(&file).items;

    let ContextItem::Constraint(constraint) = &items[0] else {
        panic!("expected a constraint, found {items:?}");
    };

    assert_eq!(constraint.name.name, "AtLeast");
    assert_eq!(constraint.doc, vec!["At least `low`.".to_string()]);
    assert_eq!(constraint.parameters.len(), 2);
    assert!(matches!(&items[1], ContextItem::Export(names) if names[0].text() == "AtLeast"));
}

#[test]
fn reports_a_constraint_function_written_wrongly() {
    let cases = [
        (
            "module m\n@constraint\nfn Even(n: Int): Int { n % 2 }\n",
            "constraint function `Even` gives back `Int`, but a constraint gives back a `Bool`, which is true when the value keeps the rule: write `fn Even(n: Int): Bool { ... }` with `@constraint` on the line above",
        ),
        (
            "module m\n@constraint\nfn Even(n: Int & Range(0, 9)) { n % 2 == 0 }\n",
            "constraint function `Even` must say it gives back a `Bool`, which is true when the value keeps the rule: write `fn Even(n: Int & Range(0, 9)): Bool { ... }` with `@constraint` on the line above",
        ),
        (
            "module m\n@constraint\nfn Even(): Bool { true }\n",
            "constraint function `Even` takes the value it checks as its first parameter, as in `fn Even(value: Int): Bool { ... }` with `@constraint` above it",
        ),
        (
            "module m\n@constraint\nfn Even(n: Int): Bool\n",
            "constraint function `Even` needs a body in braces that checks its value: write `fn Even(n: Int): Bool { ... }` with `@constraint` on the line above",
        ),
        (
            "module m\n@constraint\nfn Even<T>(n: T): Bool { true }\n",
            "constraint function `Even` can't have type parameters: write one for each type it checks",
        ),
        (
            "module m\n@io, @constraint\nfn Even(n: Int): Bool { n % 2 == 0 }\n",
            "`@io` can't go on constraint function `Even`: the compiler runs a constraint to check the values it already knows, so its body must be pure",
        ),
        (
            "module m\n@constraint, @port\nfn Even(n: Int): Bool\n",
            "`@port` can't go on constraint function `Even`: a port function has no body, and a constraint needs one to check its value",
        ),
        (
            "module m\n@constraint, @adapter(console.print)\nfn Even(n: Int): Bool { true }\n",
            "`@adapter` can't go on constraint function `Even`: an adapter gives a port function its body on one target, and a constraint checks its value the same way on every target",
        ),
        (
            "module m\n@constraint, @task\nfn Even(n: Int): Bool { true }\n",
            "`@task` can't go on constraint function `Even`: a task runs beside the program and gives back nothing, and a constraint gives back a `Bool`",
        ),
        (
            "module m\n@constraint, @extern\nfn AtLeast(value: Int, low: Int): Bool { value >= low }\n",
            "`@extern` can't go on constraint function `AtLeast`: C outside the program can only call a plain function, so write one that calls it, such as `fn at_least(value: Int, low: Int): Bool { AtLeast(value, low) }`",
        ),
        (
            "module m\n@constraint\nstruct Even { n: Int }\n",
            "`@constraint` goes on a `fn`",
        ),
        (
            "module m\n@constraint\nsignature Even(n: Int): Bool\n",
            "`@constraint` can't go on named signature `Even`: only `@io` and `@export` go above a `signature`",
        ),
        (
            "module m\n@constraint(1)\nfn Even(n: Int): Bool { true }\n",
            "`@constraint` takes no arguments",
        ),
    ];

    for (source, message) in cases {
        assert_eq!(parse_error(source), message, "{source}");
    }
}

/// The paths an adapter's `native:` names, or its `libraries:`, as written.
fn written(adapter: &crate::ast::FunctionDecl, name: &str) -> Vec<String> {
    let decorator = adapter.decorator("adapter").expect("an adapter");

    (decorator.texts(name).into_iter())
        .map(|text| text.name)
        .collect()
}

/// `@adapter` takes `native:` and `libraries:` after its port, in either
/// order, each a string or a list of strings.
#[test]
fn reads_the_c_an_adapter_names() {
    let cases = [
        (
            "@adapter(engine.screen_clear, native: [\"../platform/desktop_croft.c\", \"../platform/desktop.c\"], libraries: [\"sdl3\"])",
            vec!["../platform/desktop_croft.c", "../platform/desktop.c"],
            vec!["sdl3"],
        ),
        (
            "@adapter(engine.screen_clear, libraries: \"sdl3\", native: \"desktop.c\")",
            vec!["desktop.c"],
            vec!["sdl3"],
        ),
        (
            "@adapter(engine.screen_clear, native: \"desktop.c\")",
            vec!["desktop.c"],
            vec![],
        ),
        (
            "@adapter(\n  engine.screen_clear,\n  native: [\n    \"desktop.c\",\n  ],\n)",
            vec!["desktop.c"],
            vec![],
        ),
    ];

    for (decorator, native, libraries) in cases {
        let source = format!(
            "module engine\n{decorator}\nfn desktop_screen_clear(color: Int) {{ native desktop_screen_clear(color) }}\n"
        );
        let file = parse_ok(&source);

        let [ContextItem::Function(adapter)] = &only_context(&file).items[..] else {
            panic!("expected a function")
        };

        assert_eq!(
            adapter.adapted_port().map(|p| p.text()),
            Some("engine.screen_clear".to_string()),
            "{decorator}"
        );
        assert_eq!(written(adapter, "native"), native, "{decorator}");
        assert_eq!(written(adapter, "libraries"), libraries, "{decorator}");
    }
}

/// `@adapter` takes `assembly:` beside `native:` and `libraries:`, a
/// string or a list of strings, and an adapter can name only `assembly:`.
#[test]
fn reads_the_assembly_an_adapter_names() {
    let cases = [
        (
            "@adapter(engine.screen_clear, native: [\"c64.c\"], assembly: [\"c64_cells.s\", \"c64_map.s\"])",
            vec!["c64.c"],
            vec!["c64_cells.s", "c64_map.s"],
        ),
        (
            "@adapter(engine.screen_clear, assembly: \"beep.s\")",
            vec![],
            vec!["beep.s"],
        ),
    ];

    for (decorator, native, assembly) in cases {
        let source =
            format!("module engine\n{decorator}\nfn clear() {{ native screen_clear() }}\n");
        let file = parse_ok(&source);

        let [ContextItem::Function(adapter)] = &only_context(&file).items[..] else {
            panic!("expected a function")
        };

        assert_eq!(written(adapter, "native"), native, "{decorator}");
        assert_eq!(written(adapter, "assembly"), assembly, "{decorator}");
    }
}

/// The span of each path is the string's, so errors and the editor can
/// point at it.
#[test]
fn places_each_native_path_at_its_string() {
    let source = "module engine\n@adapter(engine.screen_clear, native: [\"a.c\", \"b.c\"])\nfn clear() { native clear() }\n";
    let file = parse_ok(source);

    let [ContextItem::Function(adapter)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    let spans: Vec<(u32, u32)> = (adapter.decorator("adapter").unwrap().texts("native"))
        .iter()
        .map(|text| (text.span.line, text.span.column))
        .collect();

    assert_eq!(spans, [(2, 40), (2, 47)]);
}

/// Anything but a string or a list of them, an unknown name, a repeat, a
/// named argument before the port, or a named argument on another
/// decorator is an error saying what `@adapter` takes.
#[test]
fn reports_the_c_an_adapter_names_written_wrongly() {
    let cases = [
        (
            "@adapter(engine.screen_clear, native: desktop)",
            "`native:` takes a file's path in quotes, or a list of them, such as `native: \"desktop.c\"` or `native: [\"desktop.c\", \"art.c\"]`",
        ),
        (
            "@adapter(engine.screen_clear, native: [\"a.c\", 3])",
            "`native:` takes a file's path in quotes, or a list of them, such as `native: \"desktop.c\"` or `native: [\"desktop.c\", \"art.c\"]`",
        ),
        (
            "@adapter(engine.screen_clear, native: \"{name}.c\")",
            "`native:` takes a file's path in quotes, or a list of them, such as `native: \"desktop.c\"` or `native: [\"desktop.c\", \"art.c\"]`",
        ),
        (
            "@adapter(engine.screen_clear, assembly: beep)",
            "`assembly:` takes a file's path in quotes, or a list of them, such as `assembly: \"beep.s\"` or `assembly: [\"cells.s\", \"map.s\"]`",
        ),
        (
            "@adapter(engine.screen_clear, assembly: \"a.s\", assembly: \"b.s\")",
            "`assembly:` is written twice on `@adapter(engine.screen_clear, ...)`: put every file in one list, as in `assembly: [\"a.s\", \"b.s\"]`",
        ),
        (
            "@adapter(engine.screen_clear, libraries: sdl3)",
            "`libraries:` takes a C library's name in quotes, or a list of them, such as `libraries: \"sdl3\"` or `libraries: [\"sdl3\", \"m\"]`",
        ),
        (
            "@adapter(engine.screen_clear, files: [\"desktop.c\"])",
            "`@adapter` has no `files:`: it takes the port it fills, then `native:` for its C files, `assembly:` for its assembly files and `libraries:` for the C libraries they call, as in `@adapter(engine.screen_clear, native: [\"desktop.c\"], libraries: [\"sdl3\"])`",
        ),
        (
            "@adapter(engine.screen_clear, native: \"a.c\", native: \"b.c\")",
            "`native:` is written twice on `@adapter(engine.screen_clear, ...)`: put every file in one list, as in `native: [\"a.c\", \"b.c\"]`",
        ),
        (
            "@adapter(engine.screen_clear, libraries: \"sdl3\", libraries: \"m\")",
            "`libraries:` is written twice on `@adapter(engine.screen_clear, ...)`: put every library in one list, as in `libraries: [\"sdl3\", \"m\"]`",
        ),
        (
            "@adapter(native: \"desktop.c\", engine.screen_clear)",
            "`@adapter` names the port it fills first, then `native:` and `libraries:`, as in `@adapter(engine.screen_clear, native: [\"desktop.c\"])`",
        ),
        (
            "@adapter(native: \"desktop.c\")",
            "`@adapter` names the port it fills first, then `native:` and `libraries:`, as in `@adapter(engine.port, native: [\"desktop.c\"])`",
        ),
        (
            "@adapter(engine.screen_clear, native = \"desktop.c\")",
            "a named argument takes `:`, as in `native: \"desktop.c\"`",
        ),
        (
            "@io(native: \"desktop.c\")",
            "`@io` takes no arguments: only `@adapter` takes `native:`, `assembly:` and `libraries:`",
        ),
    ];

    for (decorator, message) in cases {
        let source = format!("module engine\n{decorator}\nfn clear(color: Int) {{ Unit }}\n");
        assert_eq!(parse_error(&source), message, "{decorator}");
    }
}

/// The decorator's text, for messages, keeps its named arguments.
#[test]
fn writes_out_a_decorator_with_named_arguments() {
    let source = "module engine\n@adapter(engine.screen_clear, native: [\"a.c\", \"b.c\"], libraries: \"sdl3\")\nfn clear() { native clear() }\n";
    let file = parse_ok(source);

    let [ContextItem::Function(adapter)] = &only_context(&file).items[..] else {
        panic!("expected a function")
    };

    assert_eq!(
        adapter.decorator("adapter").unwrap().text(),
        "@adapter(engine.screen_clear, native: [\"a.c\", \"b.c\"], libraries: \"sdl3\")"
    );
}

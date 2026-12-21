//! Lists, maps and sets built up with no `Length` of their own. A literal
//! says how many items it holds, and so does a list made from another
//! (`map`, `filter`, `take`) or one a port gives back, but a value built up
//! by `fold`, or by `set` and `add` on a map or set, can hold any number.
//! Unless the `let`, the result or the field it goes straight into writes a
//! `Length`, the compiler can't work out how much room it needs, so it asks
//! for one, naming the `let` or the result that keeps the value, as it does
//! for a growing `let mut`. A `Length` on some other value of the same type
//! doesn't size it. Like the checks `croft check` makes, it reads every
//! function, whether `main` reaches it or not, and each value is its own
//! error, at the `let`, the result or the call that builds it.

use croft_analysis::{Model, Program, Type};
use croft_syntax::ast::{ConstraintUse, Expr, ExprKind, FunctionDecl, Statement, TypeExpr};
use croft_syntax::span::Span;

use crate::types::bounds::unbounded;
use crate::TargetError;

/// What keeps a value: a `let`, a function's result or a field.
#[derive(Clone, Copy)]
enum Keeper<'p> {
    /// The `let` named here, written `let mut` when `mutable`, with its
    /// type as written, if it's written, and its constraints.
    Let {
        name: &'p str,
        span: Span,
        mutable: bool,
        written: Option<&'p TypeExpr>,
        constraints: &'p [ConstraintUse],
    },
    /// The result of the function declared here.
    Result(&'p FunctionDecl),
    /// A field or a `let mut` with a `Length` of its own, which sizes
    /// what it's given.
    Sized,
    /// A call further along a chain, `x.set(a, 1).set(b, 2)`, that's
    /// already reported for building this value up.
    Reported,
}

impl Keeper<'_> {
    /// Whether it writes a `Length` that says how many items the value
    /// it keeps can hold.
    fn has_length(&self) -> bool {
        match self {
            Keeper::Let {
                written,
                constraints,
                ..
            } => sized_by(constraints, *written),
            Keeper::Result(function) => {
                sized_by(&function.return_constraints, function.return_type.as_ref())
            }
            Keeper::Sized | Keeper::Reported => true,
        }
    }
}

/// Finds the values one program builds up with no size.
struct Finder<'g> {
    /// The program, whose facts give each call's type.
    program: &'g Program,
    /// The program's declarations, which give each record's fields.
    model: Model<'g>,
    /// What keeps the result of the function being read, which a guard's
    /// block gives back too.
    result: Option<Keeper<'g>>,
    /// Where each error goes, and what it says.
    found: Vec<(Span, String)>,
}

/// The errors for every list, map or set `program` builds up with no
/// `Length` of its own, each asking for one where the value is kept, or
/// where it's built when nothing keeps it.
pub(crate) fn built_up_errors(program: &Program) -> Vec<TargetError> {
    let mut finder = Finder {
        program,
        model: Model::new(program),
        result: None,
        found: Vec::new(),
    };

    for context in program.contexts.values() {
        let adapters = (context.adapters.iter()).flat_map(|a| a.operations.iter());

        for function in context.functions.iter().chain(adapters) {
            if !function.type_parameters.is_empty() {
                continue;
            }

            if let Some(body) = &function.body {
                finder.body(function, body);
            }
        }
    }

    let mut found = finder.found;
    found.sort_by_key(|(span, _)| (span.source.0, span.line, span.column));
    found.dedup_by(|a, b| a.0 == b.0);

    (found.into_iter())
        .map(|(span, message)| TargetError {
            message,
            span: Some(span),
        })
        .collect()
}

impl<'g> Finder<'g> {
    /// Reads the body of `function`, whose last value is its result.
    fn body(&mut self, function: &'g FunctionDecl, body: &'g Expr) {
        let keeper = (function.return_type.is_some()).then_some(Keeper::Result(function));
        self.result = keeper;

        self.read(body, keeper);
    }

    /// Reads `expr`, kept by `keeper` when it has one.
    fn read(&mut self, expr: &'g Expr, keeper: Option<Keeper<'g>>) {
        match &expr.kind {
            ExprKind::Block(statements) => {
                for (index, statement) in statements.iter().enumerate() {
                    let last = index + 1 == statements.len();

                    match statement {
                        Statement::Let {
                            mutable,
                            name,
                            ty,
                            constraints,
                            value,
                        } => {
                            let keeper = Keeper::Let {
                                name: &name.name,
                                span: name.span,
                                mutable: *mutable,
                                written: ty.as_ref(),
                                constraints,
                            };

                            self.read(value, Some(keeper));
                        }
                        // A `let mut` that's set again has a `Length` of its
                        // own, or analysis asks for one.
                        Statement::Set(_, value) => self.read(value, Some(Keeper::Sized)),
                        Statement::Expr(value) => self.read(value, keeper.filter(|_| last)),
                    }
                }
            }
            ExprKind::Call(callee, arguments) => {
                // `Ok(value)` and `Some(value)` hold what's built up, kept
                // where they are.
                if matches!(&callee.kind, ExprKind::Name(name) if name == "Ok" || name == "Some") {
                    for argument in arguments {
                        self.read(&argument.value, keeper);
                    }

                    return;
                }

                let mut step = None;

                if let ExprKind::Field(receiver, method) = &callee.kind {
                    let reported = self.method(expr, &method.name, method.span, keeper);
                    let keeper = keeper.or(reported.then_some(Keeper::Reported));

                    // What `fold`'s lambda gives back is the value being
                    // built up, kept where the `fold`'s answer is.
                    if method.name == "fold" {
                        step = keeper;
                    }

                    // The receiver is the value being built up only when
                    // the call gives back one of its type, as each `set` in
                    // a chain does. `length()` or `fold` only read it.
                    let passes = method.name != "fold" && self.same_type(expr, receiver);

                    self.read(receiver, keeper.filter(|_| passes));
                } else {
                    self.read(callee, None);
                }

                for (index, argument) in arguments.iter().enumerate() {
                    match &argument.value.kind {
                        ExprKind::Lambda(_, body) if index == 1 && step.is_some() => {
                            self.read(body, step);
                        }
                        _ => self.read(&argument.value, None),
                    }
                }
            }
            ExprKind::Try(inside) => self.read(inside, keeper),
            ExprKind::If(condition, block) => {
                self.read(condition, None);
                self.read(block, self.result);
            }
            ExprKind::Match(subject, arms) => {
                self.read(subject, None);

                for arm in arms {
                    self.read(&arm.value, keeper);
                }
            }
            ExprKind::Record(_, fields) | ExprKind::With(_, fields) => {
                if let ExprKind::With(base, _) = &expr.kind {
                    self.read(base, None);
                }

                for field in fields {
                    let Some(value) = &field.value else {
                        continue;
                    };

                    let sized = self.field_has_length(expr, &field.name.name);

                    self.read(value, sized.then_some(Keeper::Sized));
                }
            }
            _ => {
                for child in expr.children() {
                    self.read(child, None);
                }
            }
        }
    }

    /// Whether `call` gives back a value of the type `receiver` has.
    fn same_type(&self, call: &Expr, receiver: &Expr) -> bool {
        let types = &self.program.facts.types;

        match (types.get(&call.id), types.get(&receiver.id)) {
            (Some(given), Some(read)) => unbounded(given) == unbounded(read),
            _ => false,
        }
    }

    /// Whether the field `field` of the record or copy `record` makes
    /// writes a `Length` of its own.
    fn field_has_length(&self, record: &Expr, field: &str) -> bool {
        let Some(Type::Named(named)) = self.program.facts.types.get(&record.id) else {
            return false;
        };

        (self.model.fields(named).into_iter())
            .find(|(name, _, _)| name == field)
            .is_some_and(|(_, _, field)| sized_by(&field.constraints, Some(&field.ty)))
    }

    /// Reports the call `call` to the method `method`, written at `at`,
    /// when it builds up a list, map or set that `keeper` gives no
    /// `Length`, and says whether it did.
    fn method(&mut self, call: &Expr, method: &str, at: Span, keeper: Option<Keeper>) -> bool {
        let Some(ty) = self.program.facts.types.get(&call.id).map(unbounded) else {
            return false;
        };

        let builds = matches!(
            (method, &ty),
            ("fold", Type::List(_) | Type::Map(..) | Type::Set(_))
                | ("set" | "add", Type::Map(..) | Type::Set(_))
        );

        if !builds || keeper.is_some_and(|keeper| keeper.has_length()) {
            return false;
        }

        let items = match ty {
            Type::Map(..) => "entries",
            _ => "items",
        };

        let (span, message) = match keeper {
            Some(Keeper::Let {
                name,
                span,
                mutable,
                written,
                ..
            }) => {
                let written = written.map_or_else(|| ty.to_string(), |t| t.text());
                let mutable = if mutable { "mut " } else { "" };

                let message = format!(
                    "`{name}` is built up by `{method}`, so say how many {items} it can hold \
                     with a `Length`, such as `let {mutable}{name}: {written} & Length(0, 100) \
                     = ...`"
                );

                (span, message)
            }
            Some(Keeper::Result(function)) => {
                let written =
                    (function.return_type.as_ref()).map_or_else(|| ty.to_string(), |t| t.text());
                let name = &function.name.name;

                let message = format!(
                    "`{name}`'s result is built up by `{method}`, so say how many {items} it \
                     can hold with a `Length`, such as `fn {name}(...): {written} & Length(0, \
                     100)`"
                );

                (function.name.span, message)
            }
            Some(Keeper::Sized | Keeper::Reported) => return true,
            None => {
                let message = format!(
                    "this `{method}` builds up a `{ty}` with no `Length` of its own, so the \
                     compiler can't work out how many {items} it holds: keep it in a `let` \
                     with a `Length` first, such as `: {ty} & Length(0, 100)`"
                );

                (at, message)
            }
        };

        self.found.push((span, message));

        true
    }
}

/// Whether `constraints`, written beside the type `written`, hold a
/// `Length`, or `written` is an `Option` or `Result` whose value has one,
/// as in `Result<List<Int> & Length(0, 9), Full>`.
fn sized_by(constraints: &[ConstraintUse], written: Option<&TypeExpr>) -> bool {
    let is_length =
        |constraint: &ConstraintUse| !constraint.each && constraint.name.text() == "Length";

    if constraints.iter().any(is_length) {
        return true;
    }

    let Some(written) = written else {
        return false;
    };

    let wraps = matches!(written.path.text().as_str(), "Option" | "Result");

    wraps
        && (written.arguments.first()).is_some_and(|value| value.constraints.iter().any(is_length))
}

/// Tests for lists, maps and sets built up with no `Length`, and the ones
/// whose size comes from their values.
#[cfg(test)]
mod tests {
    use croft_syntax::SourceId;

    /// What building `source`, the one file `main.croft` of a program
    /// starting at `grow.run`, gives: nothing, or the errors.
    fn build(source: &str) -> Result<(), String> {
        let file = croft_syntax::parse(source, SourceId(0)).expect("valid syntax");
        let toml = "[package]\nname = \"grow\"\n\n[target.test]\nmain = \"grow.run\"\n";
        let manifest = croft_analysis::Manifest::parse(toml, SourceId(999)).expect("valid");

        let mut program = croft_analysis::check(vec![file], Some(manifest))
            .unwrap_or_else(|errors| panic!("{errors:#?}"));
        program.sources = vec!["main.croft".to_string()];

        crate::generate(&program, "test").map(|_| ())
    }

    /// A list, map or set built up by `fold` or `set` with no `Length` on
    /// its type is an error naming the `let` or result that keeps it, or
    /// the call itself when nothing does.
    #[test]
    fn asks_for_a_length_on_what_is_built_up() {
        let source = "module grow\n\n\
                      import { print } from std.console\n\
                      import { Map } from std.collections\n\n\
                      fn total(xs: List<Int>): Int {\n  xs.fold(0, (sum, x) -> sum + x)\n}\n\n\
                      fn evens(n: Int & Range(0, 10)): List<Int> {\n  \
                        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].take(n).fold([], (all, x) -> all.add(x * 2))\n\
                      }\n\n\
                      fn table(): Map<String, Int> {\n  \
                        let empty: Map<String, Int> = [:]\n  \
                        empty.set(\"a\", 1).set(\"b\", 2)\n\
                      }\n\n\
                      @io\nfn run() {\n  \
                        let doubled: List<Int> = [1, 2].fold([], (all, x) -> all.add(x * 2))\n  \
                        print(\"{total(evens(4))} {table().length()} {total(doubled)}\")\n  \
                        print(\"{total([3].fold([], (all, x) -> all.add(x)))}\")\n\
                      }\n";

        assert_eq!(
            build(source),
            Err(
                "main.croft:10:4: `evens`'s result is built up by `fold`, so say how many items \
                 it can hold with a `Length`, such as `fn evens(...): List<Int> & Length(0, \
                 100)`\n\
                 main.croft:14:4: `table`'s result is built up by `set`, so say how many \
                 entries it can hold with a `Length`, such as `fn table(...): Map<String, Int> \
                 & Length(0, 100)`\n\
                 main.croft:21:7: `doubled` is built up by `fold`, so say how many items it can \
                 hold with a `Length`, such as `let doubled: List<Int> & Length(0, 100) = ...`\n\
                 main.croft:23:21: this `fold` builds up a `List<Int>` with no `Length` of its \
                 own, so the compiler can't work out how many items it holds: keep it in a `let` \
                 with a `Length` first, such as `: List<Int> & Length(0, 100)`"
                    .to_string()
            )
        );
    }

    /// A `Length` on another value of the same type doesn't size a value
    /// built up by `fold` or `set`: each asks for its own, even beside a
    /// field, a `let` and a result of its type that have one.
    #[test]
    fn asks_for_a_length_beside_other_sized_values_of_its_type() {
        let source = "module grow\n\n\
                      import { print } from std.console\n\
                      import { Map } from std.collections\n\n\
                      struct Shelf {\n  counts: List<Int> & Length(0, 100),\n  \
                        names: Map<String & Length(0, 8), Int> & Length(0, 10),\n}\n\n\
                      fn total(xs: List<Int>): Int {\n  xs.fold(0, (sum, x) -> sum + x)\n}\n\n\
                      fn kept(): List<Int> & Length(0, 50) {\n  [1, 2]\n}\n\n\
                      fn evens(xs: List<Int>): List<Int> {\n  \
                        xs.fold([], (all, x) -> all.add(x * 2))\n\
                      }\n\n\
                      @io\nfn run() {\n  \
                        let shelf = Shelf { counts: [1], names: [\"a\": 1] }\n  \
                        let sized: List<Int> & Length(0, 20) = [3, 4]\n  \
                        let doubled: List<Int> = sized.fold([], (all, x) -> all.add(x * 2))\n  \
                        let more = shelf.names.set(\"b\", 2)\n  \
                        print(\"{total(evens(kept()))} {total(doubled)} {more.length()}\")\n  \
                        print(\"{shelf.counts.length()} {shelf.names.set(\"c\", 3).length()}\")\n\
                      }\n";

        assert_eq!(
            build(source),
            Err(
                "main.croft:19:4: `evens`'s result is built up by `fold`, so say how many items \
                 it can hold with a `Length`, such as `fn evens(...): List<Int> & Length(0, \
                 100)`\n\
                 main.croft:27:7: `doubled` is built up by `fold`, so say how many items it can \
                 hold with a `Length`, such as `let doubled: List<Int> & Length(0, 100) = ...`\n\
                 main.croft:28:7: `more` is built up by `set`, so say how many entries it can \
                 hold with a `Length`, such as `let more: Map<String, Int> & Length(0, 100) = \
                 ...`\n\
                 main.croft:30:47: this `set` builds up a `Map<String, Int>` with no `Length` \
                 of its own, so the compiler can't work out how many entries it holds: keep it \
                 in a `let` with a `Length` first, such as `: Map<String, Int> & Length(0, 100)`"
                    .to_string()
            )
        );
    }

    /// A value built up by `fold` or `set` is sized by a `Length` on the
    /// `let`, the result or the field it goes straight into, on a `let mut`
    /// it's given to again, on an `Option` or `Result` it's held in, and
    /// through a guard's block, a `match` arm and the `fold`'s own lambda.
    #[test]
    fn sizes_what_is_built_up_from_its_own_length() {
        let source = "module grow\n\n\
                      import { print } from std.console\n\
                      import { Map, Set } from std.collections\n\n\
                      struct Shelf {\n  counts: List<Int> & Length(0, 100),\n}\n\n\
                      error Full\n\n\
                      fn total(xs: List<Int>): Int {\n  xs.fold(0, (sum, x) -> sum + x)\n}\n\n\
                      fn evens(xs: List<Int>): List<Int> & Length(0, 8) {\n  \
                        if xs.is_empty() {\n    [0].fold([], (all, x) -> all.add(x))\n  }\n\n  \
                        xs.fold([], (all, x) -> all.add(x * 2))\n\
                      }\n\n\
                      fn picked(xs: List<Int>): Result<List<Int> & Length(0, 8), Full> {\n  \
                        Ok(xs.fold([], (all, x) -> all.add(x)))\n\
                      }\n\n\
                      fn seen(xs: List<Int>): Set<Int> & Length(0, 4) {\n  \
                        xs.fold([], (all, x) -> all.add(x))\n\
                      }\n\n\
                      @io\nfn run() {\n  \
                        let shelf = Shelf { counts: [1, 2].fold([], (all, x) -> all.add(x)) }\n  \
                        let mut table: Map<String, Int> & Length(0, 4) = [:]\n  \
                        table = table.set(\"a\", 1).set(\"b\", 2)\n  \
                        let chosen: List<Int> & Length(0, 6) = match shelf.counts.length() {\n    \
                          0 -> []\n    \
                          _ -> shelf.counts.fold([], (all, x) -> all.add(x))\n  \
                        }\n  \
                        print(\"{total(evens(chosen))} {table.length()} {seen([1]).length()}\")\n\
                      }\n";

        assert_eq!(build(source), Ok(()));
    }

    /// Lists sized by their values need no `Length`: literals, lists made
    /// from them by `map`, `filter`, `take` and `drop`, parts split from a
    /// text, a map literal, and a port's results, even passed on to a
    /// list parameter with no `Length` of its own.
    #[test]
    fn sizes_lists_from_their_values() {
        let source = "module grow\n\n\
                      import { max } from std.numbers\n\
                      import { split } from std.text\n\
                      import { Map } from std.collections\n\
                      import { arguments, print } from std.console\n\n\
                      fn total(xs: List<Int>): Int {\n  xs.fold(0, (sum, x) -> sum + x)\n}\n\n\
                      fn longest(words: List<String>): Int {\n  \
                        words.fold(0, (most, word) -> max(most, word.length()))\n\
                      }\n\n\
                      @io\nfn run() {\n  \
                        let numbers = [1, 2, 3, 4, 5, 6]\n  \
                        let picked = numbers.map(n -> n * 3).filter(n -> n > 4).take(4).drop(1)\n  \
                        let ages: Map<String, Int> = [\"ann\": 31, \"bo\": 4]\n  \
                        let words = \"one two three four five six seven\".split(\" \")\n  \
                        print(\"{total(numbers)} {total(picked)} {ages.length()}\")\n  \
                        print(\"{longest(words)} {longest(arguments())}\")\n\
                      }\n";

        assert_eq!(build(source), Ok(()));
    }
}

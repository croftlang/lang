//! Lists, maps and sets built up with no `Length` anywhere on their type.
//! A literal says how many items it holds, and so does a list made from
//! another (`map`, `filter`, `take`) or one a port gives back, but a value
//! built up by `fold`, or by `set` and `add` on a map or set, can hold any
//! number. With no `Length` on its type, the compiler can't work out how
//! much room it needs, so it asks for one, naming the `let` or the result
//! that keeps the value, as it does for a growing `let mut`.

use croft_analysis::Type;
use croft_syntax::ast::{Expr, ExprKind, FunctionDecl, Statement};
use croft_syntax::span::Span;

use crate::types::bounds::unbounded;
use crate::Generator;

/// What keeps a value: a `let` or a function's result.
#[derive(Clone, Copy)]
enum Keeper<'p> {
    /// The `let` named here, written `let mut` when `mutable`, with its
    /// type as written, if it's written.
    Let {
        name: &'p str,
        span: Span,
        mutable: bool,
        written: Option<&'p croft_syntax::ast::TypeExpr>,
    },
    /// The result of the function declared here.
    Result(&'p FunctionDecl),
    /// A call further along a chain, `x.set(a, 1).set(b, 2)`, that's
    /// already reported for building this value up.
    Reported,
}

/// Finds the values one program builds up with no size.
struct Finder<'g, 'a> {
    /// The generator, whose sizes say which types have a `Length`.
    gen: &'g Generator<'a>,
    /// Where each error goes, and what it says.
    found: Vec<(Span, String)>,
}

impl<'a> Generator<'a> {
    /// The errors for every list, map or set the program builds up with no
    /// `Length` anywhere on its type, each asking for one.
    pub(crate) fn built_up_errors(&self) -> Vec<(Span, String)> {
        let mut finder = Finder {
            gen: self,
            found: Vec::new(),
        };

        for context in self.program.contexts.values() {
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

        finder.found
    }
}

impl<'g, 'a> Finder<'g, 'a> {
    /// Reads the body of `function`, whose last value is its result.
    fn body(&mut self, function: &FunctionDecl, body: &Expr) {
        let keeper = (function.return_type.is_some()).then_some(Keeper::Result(function));

        self.read(body, keeper);
    }

    /// Reads `expr`, kept by `keeper` when it has one.
    fn read(&mut self, expr: &Expr, keeper: Option<Keeper>) {
        match &expr.kind {
            ExprKind::Block(statements) => {
                for (index, statement) in statements.iter().enumerate() {
                    let last = index + 1 == statements.len();

                    match statement {
                        Statement::Let {
                            mutable,
                            name,
                            ty,
                            value,
                            ..
                        } => {
                            let keeper = Keeper::Let {
                                name: &name.name,
                                span: name.span,
                                mutable: *mutable,
                                written: ty.as_ref(),
                            };

                            self.read(value, Some(keeper));
                        }
                        Statement::Set(_, value) => self.read(value, None),
                        Statement::Expr(value) => self.read(value, keeper.filter(|_| last)),
                    }
                }
            }
            ExprKind::Call(callee, arguments) => {
                if let ExprKind::Field(receiver, method) = &callee.kind {
                    let reported = self.method(expr, &method.name, method.span, keeper);
                    let keeper = keeper.or(reported.then_some(Keeper::Reported));

                    self.read(receiver, keeper);
                } else {
                    self.read(callee, None);
                }

                for argument in arguments {
                    self.read(&argument.value, None);
                }
            }
            ExprKind::Try(inside) => self.read(inside, keeper),
            _ => {
                for child in expr.children() {
                    self.read(child, None);
                }
            }
        }
    }

    /// Reports the call `call` to the method `method`, written at `at`,
    /// when it builds up a list, map or set with no `Length` on its type,
    /// and says whether it did.
    fn method(&mut self, call: &Expr, method: &str, at: Span, keeper: Option<Keeper>) -> bool {
        let Some(ty) = self.gen.facts.types.get(&call.id).map(unbounded) else {
            return false;
        };

        let builds = matches!(
            (method, &ty),
            ("fold", Type::List(_) | Type::Map(..) | Type::Set(_))
                | ("set" | "add", Type::Map(..) | Type::Set(_))
        );

        if !builds || self.has_length(&ty) {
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
            Some(Keeper::Reported) => return true,
            None => {
                let message = format!(
                    "this `{method}` builds up a `{ty}` with no `Length` anywhere on its type, \
                     so the compiler can't work out how many {items} it holds: keep it in a \
                     `let` with a `Length` first, such as `: {ty} & Length(0, 100)`"
                );

                (at, message)
            }
        };

        self.found.push((span, message));

        true
    }

    /// Whether a `Length` anywhere in the program is on a list, map or set
    /// of `ty`'s type, which then sizes it.
    fn has_length(&self, ty: &Type) -> bool {
        match ty {
            Type::List(item) => self.gen.sizes.has_list_length(item),
            _ => self.gen.sizes.has_length(ty),
        }
    }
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
                 main.croft:23:21: this `fold` builds up a `List<Int>` with no `Length` \
                 anywhere on its type, so the compiler can't work out how many items it holds: \
                 keep it in a `let` with a `Length` first, such as `: List<Int> & Length(0, \
                 100)`"
                    .to_string()
            )
        );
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

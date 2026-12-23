//! The syntax tree produced by the parser.

mod declaration;
mod expression;
mod function;
mod visit;

pub use declaration::*;
pub use expression::*;
pub use function::*;
pub use visit::each_constraint_use;

use crate::span::Span;

/// A name as written, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Identifier {
    pub name: String,
    pub span: Span,
}

/// A possibly dotted name, such as `Room` or `Dungeon.Room.EnemyDefeated`.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub segments: Vec<Identifier>,
}

impl Path {
    /// Where the path starts.
    pub fn span(&self) -> Span {
        self.segments[0].span
    }

    /// The last segment: `EnemyDefeated` in `Room.EnemyDefeated`.
    pub fn last(&self) -> &Identifier {
        self.segments
            .last()
            .expect("a path has at least one segment")
    }

    /// The path as written, its segments joined with `.`.
    pub fn text(&self) -> String {
        let names: Vec<&str> = self.segments.iter().map(|s| s.name.as_str()).collect();
        names.join(".")
    }
}

/// A type as written, such as `Int` or `List<Room.Enemy>`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeExpr {
    pub path: Path,
    pub arguments: Vec<TypeExpr>,
    /// A number in place of type arguments, such as the places in `Decimal<2>`.
    pub number: Option<i64>,
    /// The constraints a type argument has inside the angle brackets: the
    /// `Length(0, 8)` in `List<String & Length(0, 8)>`, which every item
    /// keeps to. Only type arguments have them here; a type on its own
    /// keeps its constraints beside it, in the declaration that writes it.
    pub constraints: Vec<ConstraintUse>,
}

impl TypeExpr {
    /// A type with no type arguments and no constraint: `Int`, `Room.Enemy`.
    pub fn named(path: Path) -> TypeExpr {
        TypeExpr {
            path,
            arguments: Vec::new(),
            number: None,
            constraints: Vec::new(),
        }
    }

    /// The type as written, with one space after each comma: `Map<String, Int>`,
    /// or `List<String & Length(0, 8)>` with a type argument's constraints.
    pub fn text(&self) -> String {
        let mut text = String::new();
        self.write_text(&mut text);

        text
    }

    /// Writes the type as written onto the end of `text`, into one string
    /// however deep its type arguments nest.
    fn write_text(&self, text: &mut String) {
        text.push_str(&self.path.text());

        if let Some(number) = self.number {
            text.push_str(&format!("<{number}>"));
            return;
        }

        if self.arguments.is_empty() {
            return;
        }

        text.push('<');

        for (index, argument) in self.arguments.iter().enumerate() {
            if index > 0 {
                text.push_str(", ");
            }

            argument.write_text(text);

            for constraint in &argument.constraints {
                text.push_str(" & ");
                text.push_str(&constraint.text());
            }
        }

        text.push('>');
    }
}

/// A constraint applied to a value after `&`: `Range(0, 100)`. The value is
/// its first argument.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintUse {
    /// Checks each item of a parameter's list rather than the list: an item
    /// constraint with `or`, `List<Int & Even or OddDose>`, is kept on the
    /// parameter so the call can fail with its error.
    pub each: bool,
    pub name: Path,
    /// The arguments after the value it checks. Analysis puts named ones in
    /// the order of the constraint's parameters, so they're read by place.
    pub arguments: Vec<Expr>,
    /// The name written before each argument, if any: `high` in
    /// `Range(low: 0, high: 99)`. One for each of `arguments`.
    pub names: Vec<Option<Identifier>>,
    /// The error after `or`: `& Overdose(4000) or Overdosed`. A broken
    /// constraint with one fails the call with it; one without is a mistake.
    pub error: Option<Expr>,
}

impl ConstraintUse {
    /// The constraint as written, for messages: `Range(1, 50)` or
    /// `Range(low: 1, high: 50)`.
    pub fn text(&self) -> String {
        let name = self.name.text();
        let names = self.names.iter().chain(std::iter::repeat(&None));
        let arguments: Vec<String> = (self.arguments.iter().zip(names))
            .map(|(argument, name)| match name {
                Some(name) => format!("{}: {}", name.name, argument.text()),
                None => argument.text(),
            })
            .collect();

        if arguments.is_empty() {
            name
        } else {
            format!("{name}({})", arguments.join(", "))
        }
    }
}

impl Expr {
    /// The expressions directly inside this one, in the order written, to
    /// change: a call's callee and arguments, a block's statements' values.
    pub fn children_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::String(_)
            | ExprKind::Bool(_)
            | ExprKind::Name(_)
            | ExprKind::Break => Vec::new(),
            ExprKind::Map(entries) => (entries.iter_mut())
                .flat_map(|(key, value)| [key, value])
                .collect(),
            ExprKind::Interpolated(parts) => {
                parts.iter_mut().filter_map(|p| p.value_mut()).collect()
            }
            ExprKind::Field(inner, _)
            | ExprKind::Unary(_, inner)
            | ExprKind::Try(inner)
            | ExprKind::Spawn(inner)
            | ExprKind::Lambda(_, inner)
            | ExprKind::Loop(_, inner) => vec![&mut **inner],
            ExprKind::Call(callee, arguments) => {
                let mut children = vec![&mut **callee];
                children.extend(arguments.iter_mut().map(|a| &mut a.value));
                children
            }
            ExprKind::Native(_, arguments) => arguments.iter_mut().map(|a| &mut a.value).collect(),
            ExprKind::Record(_, fields) => {
                fields.iter_mut().filter_map(|f| f.value.as_mut()).collect()
            }
            ExprKind::With(base, fields) => {
                let mut children = vec![&mut **base];
                children.extend(fields.iter_mut().filter_map(|f| f.value.as_mut()));
                children
            }
            ExprKind::List(items) => items.iter_mut().collect(),
            ExprKind::Binary(_, left, right)
            | ExprKind::OrElse(left, right)
            | ExprKind::If(left, right) => vec![&mut **left, &mut **right],
            ExprKind::Match(subject, arms) => {
                let mut children = vec![&mut **subject];
                children.extend(arms.iter_mut().map(|arm| &mut arm.value));
                children
            }
            ExprKind::Block(statements) => (statements.iter_mut())
                .map(|statement| match statement {
                    Statement::Let { value, .. }
                    | Statement::Set(_, value)
                    | Statement::Expr(value) => value,
                })
                .collect(),
        }
    }

    /// The expressions directly inside this one, in the order written, a
    /// block's statements' values included.
    pub fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::String(_)
            | ExprKind::Bool(_)
            | ExprKind::Name(_)
            | ExprKind::Break => Vec::new(),
            ExprKind::Map(entries) => entries
                .iter()
                .flat_map(|(key, value)| [key, value])
                .collect(),
            ExprKind::Interpolated(parts) => parts.iter().filter_map(|p| p.value()).collect(),
            ExprKind::Field(inner, _)
            | ExprKind::Unary(_, inner)
            | ExprKind::Try(inner)
            | ExprKind::Spawn(inner)
            | ExprKind::Lambda(_, inner)
            | ExprKind::Loop(_, inner) => vec![&**inner],
            ExprKind::Call(callee, arguments) => std::iter::once(&**callee)
                .chain(arguments.iter().map(|a| &a.value))
                .collect(),
            ExprKind::Native(_, arguments) => arguments.iter().map(|a| &a.value).collect(),
            ExprKind::Record(_, fields) => fields.iter().filter_map(|f| f.value.as_ref()).collect(),
            ExprKind::With(base, fields) => std::iter::once(&**base)
                .chain(fields.iter().filter_map(|f| f.value.as_ref()))
                .collect(),
            ExprKind::List(items) => items.iter().collect(),
            ExprKind::Binary(_, left, right)
            | ExprKind::OrElse(left, right)
            | ExprKind::If(left, right) => vec![&**left, &**right],
            ExprKind::Match(subject, arms) => std::iter::once(&**subject)
                .chain(arms.iter().map(|arm| &arm.value))
                .collect(),
            ExprKind::Block(statements) => (statements.iter())
                .map(|statement| match statement {
                    Statement::Let { value, .. }
                    | Statement::Set(_, value)
                    | Statement::Expr(value) => value,
                })
                .collect(),
        }
    }

    /// A dotted name written as an expression, such as `console.print`,
    /// as a path, or nothing for any other expression.
    pub fn as_path(&self) -> Option<Path> {
        match &self.kind {
            ExprKind::Name(name) => Some(Path {
                segments: vec![Identifier {
                    name: name.clone(),
                    span: self.span,
                }],
            }),
            ExprKind::Field(receiver, field) => {
                let mut path = receiver.as_path()?;
                path.segments.push(field.clone());
                Some(path)
            }
            _ => None,
        }
    }

    /// The expression as written, for messages and `debug`: `MAX_ENEMIES - 1`,
    /// `!numbers.is_empty()` or `{ ..dose, mg: 500 }`. Blocks, matches and
    /// the like are `...`. The
    /// tree keeps no brackets, so they are put back wherever the operators
    /// need them: `n % (2 - 2)`.
    pub fn text(&self) -> String {
        let list = |values: &mut dyn Iterator<Item = &Expr>| {
            values.map(Expr::text).collect::<Vec<_>>().join(", ")
        };

        match &self.kind {
            ExprKind::Int(number) => number.to_string(),
            ExprKind::Float(text) => text.clone(),
            ExprKind::String(text) => format!("\"{}\"", string_text(text)),
            ExprKind::Interpolated(parts) => {
                let parts: String = (parts.iter())
                    .map(|part| match part {
                        InterpolatedPart::Text(text) => string_text(text),
                        InterpolatedPart::Value(value, None) => format!("{{{}}}", value.text()),
                        InterpolatedPart::Value(value, Some(codes)) => {
                            format!("{{{}:{}}}", value.text(), codes.text)
                        }
                    })
                    .collect();

                format!("\"{parts}\"")
            }
            ExprKind::Bool(value) => value.to_string(),
            ExprKind::Name(name) => name.clone(),
            ExprKind::Field(receiver, field) => {
                format!("{}.{}", receiver.operand_text(), field.name)
            }
            ExprKind::Call(callee, arguments) => {
                let arguments: Vec<String> = (arguments.iter())
                    .map(|argument| match &argument.name {
                        Some(name) => format!("{}: {}", name.name, argument.value.text()),
                        None => argument.value.text(),
                    })
                    .collect();

                format!("{}({})", callee.operand_text(), arguments.join(", "))
            }
            ExprKind::List(items) => format!("[{}]", list(&mut items.iter())),
            ExprKind::Map(entries) if entries.is_empty() => "[:]".to_string(),
            ExprKind::Map(entries) => {
                let entries: Vec<String> = (entries.iter())
                    .map(|(key, value)| format!("{}: {}", key.text(), value.text()))
                    .collect();

                format!("[{}]", entries.join(", "))
            }
            ExprKind::Record(path, fields) => format!("{} {}", path.text(), fields_text(fields)),
            ExprKind::With(base, fields) => {
                let mut parts = vec![format!("..{}", base.text())];
                parts.extend(fields.iter().map(field_text));

                format!("{{ {} }}", parts.join(", "))
            }
            ExprKind::Unary(op, inner) => format!("{}{}", op.symbol(), inner.unary_operand_text()),
            ExprKind::Binary(op, left, right) => {
                let left = left.binary_operand_text(op.precedence());
                let right = right.binary_operand_text(op.precedence() + 1);

                format!("{left} {} {right}", op.symbol())
            }
            _ => "...".to_string(),
        }
    }

    /// The text of an expression before `.` or `(`, bracketed when it's an
    /// operator: `(a + b).abs()`.
    pub fn operand_text(&self) -> String {
        match &self.kind {
            ExprKind::Unary(..) | ExprKind::Binary(..) => format!("({})", self.text()),
            _ => self.text(),
        }
    }

    /// The text of an expression after `!`, `-` or `~`, bracketed when it is
    /// a binary operator: `-(a + b)`.
    fn unary_operand_text(&self) -> String {
        match &self.kind {
            ExprKind::Binary(..) => format!("({})", self.text()),
            _ => self.text(),
        }
    }

    /// The text of one side of a binary operator, bracketed when its own
    /// operator binds less tightly than `min_precedence`. The right side asks
    /// for one more than the operator's own, since operators group from the
    /// left: `a - (b - c)`.
    fn binary_operand_text(&self, min_precedence: u8) -> String {
        match &self.kind {
            ExprKind::Binary(op, ..) if op.precedence() < min_precedence => {
                format!("({})", self.text())
            }
            _ => self.text(),
        }
    }
}

/// Text as it's written between quotes, escapes and all: `a \"b\" \{c}`.
fn string_text(text: &str) -> String {
    let quoted = format!("{text:?}").replace('{', "\\{");

    quoted[1..quoted.len() - 1].to_string()
}

/// The fields of a struct being made, as written: `{ mg: 250, name }`, or `{}`.
fn fields_text(fields: &[FieldValue]) -> String {
    if fields.is_empty() {
        return "{}".to_string();
    }

    let fields: Vec<String> = fields.iter().map(field_text).collect();

    format!("{{ {} }}", fields.join(", "))
}

/// One field as written: `mg: 250`, or `name` on its own.
fn field_text(field: &FieldValue) -> String {
    match &field.value {
        Some(value) => format!("{}: {}", field.name.name, value.text()),
        None => field.name.name.clone(),
    }
}

impl UnaryOp {
    /// The operator as written: `!`, `-` or `~`.
    pub fn symbol(&self) -> &'static str {
        match self {
            UnaryOp::Not => "!",
            UnaryOp::Negate => "-",
            UnaryOp::BitNot => "~",
        }
    }
}

impl BinaryOp {
    /// How tightly the operator binds: higher binds tighter. Bit operators bind
    /// tighter than comparisons, so `bits & FIRE != 0` means `(bits & FIRE) != 0`,
    /// unlike in C.
    pub fn precedence(&self) -> u8 {
        match self {
            BinaryOp::Or => 1,
            BinaryOp::And => 2,
            BinaryOp::Equal | BinaryOp::NotEqual => 3,
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => 4,
            BinaryOp::BitOr => 5,
            BinaryOp::BitXor => 6,
            BinaryOp::BitAnd => 7,
            BinaryOp::ShiftLeft | BinaryOp::ShiftRight => 8,
            BinaryOp::Add | BinaryOp::Subtract => 9,
            BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Remainder => 10,
        }
    }

    /// The operator as written: `+`, `<=`, `&&`.
    pub fn symbol(&self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
            BinaryOp::BitAnd => "&",
            BinaryOp::BitOr => "|",
            BinaryOp::BitXor => "^",
            BinaryOp::ShiftLeft => "<<",
            BinaryOp::ShiftRight => ">>",
        }
    }
}

/// A field of a struct or enum variant.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub doc: Vec<String>,
    pub name: Identifier,
    pub ty: TypeExpr,
    pub constraints: Vec<ConstraintUse>,
    /// The value it starts with when it's left out: `cancelled: Bool = false`.
    pub value: Option<Expr>,
}

/// A parameter. Adapter operations leave out the type, which comes from the port.
/// A constraint parameter may accept several types: `items: String or List<T>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: Identifier,
    pub types: Vec<TypeExpr>,
    /// Its constraints, whose arguments may read the parameters before it:
    /// `high: Int & AtLeast(low)`.
    pub constraints: Vec<ConstraintUse>,
}

/// Everything read from one source file: the contexts, or parts of
/// contexts, it declares.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct File {
    pub contexts: Vec<ContextDecl>,
    /// Every name written with dots, such as `std.time.Date` or
    /// `hero.health`, in the order written, so the contexts a file names in
    /// full can be found without walking its tree.
    pub dotted_names: Vec<Path>,
    /// The name a package's contexts are imported by, such as `Money` for
    /// the package `money`, when the file is part of a package the program
    /// uses. Nothing for the program's own files. The parser leaves it
    /// empty; whoever reads the package fills it in.
    pub package: Option<String>,
    /// The prefixes of the packages the file's package, or the program for
    /// its own files, lists in `[dependencies]`: the only packages it may
    /// use. `None` when nothing says, and then any package may be used.
    pub uses_packages: Option<Vec<String>>,
    /// Where the file is, which the paths written in it, such as an
    /// adapter's `native:` files, are read from. The parser leaves it
    /// empty; whoever reads the file fills it in.
    pub location: Option<FileLocation>,
}

/// Where a source file is: its path inside the folder of the program or
/// package it's part of, and that folder.
#[derive(Debug, Clone, PartialEq)]
pub struct FileLocation {
    /// The file's path from its program's or package's folder, with `/`
    /// between parts, such as `src/engine/renderer.croft`.
    pub path: String,
    /// That folder on this machine, when the files are read from one, so
    /// the files the source names can be looked for. `None` for a program
    /// held only in memory.
    pub folder: Option<std::path::PathBuf>,
}

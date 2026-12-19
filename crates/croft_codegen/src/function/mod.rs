//! Writing one C function. Croft bodies are expressions; C89 needs statements
//! and every variable declared first, so each value is worked out into a
//! temporary and the declarations are gathered at the top.

/// Passing call arguments.
mod arguments;
/// Blocks and their statements.
mod block;
/// Built-in functions.
mod builtin;
/// `Bytes` literals and methods.
mod bytes;
/// Calls to declared functions, variants and native C.
mod call;
/// Chains: `next(ctx)` and `middleware.run(ctx, last)`.
pub(crate) mod chain;
/// Sending and receiving on channels.
pub(crate) mod channel;
/// Testing values against constraints.
mod constraint;
/// `Decimal` arithmetic.
mod decimal;
/// Turning expressions into C.
mod expression;
/// `?` and `or`.
mod failure;
/// Finding a key in a map or an item in a set.
mod find;
/// Values written as their format codes say.
mod formatting;
/// Records written straight into the place they're kept.
mod in_place;
/// A value of an included enum becoming the enum that includes it.
mod included_enums;
/// `let`s kept in their inferred size.
mod inferred;
/// Strings with values put in them.
mod interpolation;
/// Issuing commands and raising events.
mod issue;
/// Places a list is known to have.
mod known;
/// Copies of large values, which are errors.
mod large;
/// The `Length` of the place a value is written to.
mod length;
/// List methods and literals.
mod list;
/// List methods that take a lambda.
mod list_lambda;
/// Map literals and methods.
mod map;
/// `match`.
mod matching;
/// Method calls.
mod method;
/// Noting what fields are given, for size hints.
mod observe;
/// Operators.
mod operator;
/// Option methods.
mod option;
/// Writing lines and the finished function.
mod output;
/// Names and properties.
mod property;
/// Which whole numbers an expression can be.
pub(crate) mod range;
/// Records, `with` and variants with data.
mod record;
/// Loops.
mod repeat;
/// Result methods.
mod result;
/// Names, variables and temporaries in a function.
mod scope;
/// Set literals and methods.
mod set;
/// Expressions whose work can be left out unseen.
mod skip;
/// String methods.
mod string;
/// Tasks: `spawn`, and operations written as steps.
pub(crate) mod task;
/// Fields kept in a size of their own.
mod text;
/// Tidying the finished C.
mod unused;
/// Borrowed strings.
mod view;

pub(crate) use constraint::has_contents_constraint;
pub(crate) use unused::mentions;
/// Whether a name is read or set, and where guards are.
pub(crate) mod usage;

use std::collections::{HashMap, HashSet};

use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, TypeExpr};

pub use length::TargetLength;
pub(crate) use scope::MOST_ON_STACK;

use crate::Generator;

/// Where a value can be written straight to, rather than to a temporary of
/// its own: a place and its type.
pub type Into<'t> = Option<(&'t str, &'t Type)>;

/// How a function gives back its value or a failure.
pub enum Returns {
    /// `*out = value;` and failures as `out->ok = 0`.
    Value(Type),
    /// A command gives back its changed aggregate, or fails and undoes its events.
    Command,
    /// A policy gives nothing back; a failure just stops it.
    Nothing,
}

/// The fields a body can read and `set` without naming their owner.
pub struct OwnFields {
    pub prefix: String,
    pub fields: Vec<(String, Type)>,
    /// The aggregate whose fields these are, for a command; `None` for an adapter.
    pub owner: Option<croft_analysis::types::Resolved>,
    /// How messages name the fields' owner: `Pack` or `ListShelf`.
    pub label: String,
    /// The constraints each field was declared with, by its name.
    pub constraints: HashMap<String, Vec<ConstraintUse>>,
}

/// Writes the C for one function: its declarations, its lines, and what
/// each Croft name in scope refers to.
pub struct Writer<'g, 'a> {
    pub gen: &'g Generator<'a>,
    pub context: String,
    /// What runtime checks call the function in their messages, such as
    /// `heal` or `Room.enter`, or nothing for code outside one.
    pub label: String,
    /// What the checks of the result call the function, when it isn't
    /// `label`: an adapter's operation is named by its port, as
    /// `Screen.fill`, since the port declares the result's constraints.
    pub result_label: Option<String>,
    pub aggregate: Option<String>,
    pub own: Option<OwnFields>,
    pub returns: Returns,
    /// Writing a factory, whose events learn their source once the body ends.
    pub factory: bool,
    /// The events a factory raised, to be given their source.
    pub emitted: Vec<croft_analysis::types::Resolved>,
    /// Where a factory's events start, kept to give them their source
    /// wherever it gives back its aggregate.
    pub events_mark: Option<String>,
    /// Writing a command or factory that can't fail, which gives back its
    /// aggregate in `out` with no `Result` around it.
    pub never_fails: bool,
    /// Writing a command or factory that marks where its events start in
    /// `mark`, so a failure can undo them.
    pub undoes_events: bool,
    declarations: Vec<String>,
    lines: Vec<String>,
    depth: usize,
    names: HashSet<String>,
    /// C parameters, marked as used in `finish` if the body never reads them.
    parameters: Vec<String>,
    scopes: Vec<HashMap<String, (String, Type)>>,
    /// C names holding a `croft_string_view`: the function's string
    /// parameters, borrowed rather than copied.
    pub(crate) views: HashSet<String>,
    /// C names and places whose strings have a bound, and their types:
    /// `t_3` is a `List<Text(32)>`, `p_line` a `Text(32)`.
    pub(crate) bounded: HashMap<String, Type>,
    /// What the function was seen to give back: its result type, with the
    /// bounds of every value written to `out`.
    pub(crate) returned: Option<Type>,
    /// Temporaries that keep what was first written to them until the
    /// function returns, so a string can be borrowed from one.
    pub(crate) stable: HashSet<String>,
    /// For each block being written, from the outermost in, the names its
    /// statements from the one being written on `set`. A `let` name none of
    /// them sets stays put while any `let` made now is kept.
    changing: Vec<HashSet<String>>,
    /// Every temporary handed out, in order, with its C type.
    handed: Vec<(String, String)>,
    /// Temporaries nothing uses any more, by C type, to be handed out again.
    free: Vec<(String, String)>,
    /// C names holding a whole number whose values are known, such as a
    /// parameter with a `Range` or a `let` of a sum of two of them.
    pub(crate) ranges: HashMap<String, range::Span>,
    /// C names holding a whole number whose own `Range` has constant ends:
    /// a parameter, a `let` or a loop counter. A native given one takes it
    /// in a type that holds that `Range` (`written_range`).
    pub(crate) written_ranges: HashMap<String, range::Span>,
    /// C names holding a list known to have at least so many items, such
    /// as a parameter whose `Length` is checked.
    fewest: HashMap<String, i64>,
    /// What's known of each whole-number expression's values, so arithmetic
    /// that reads a long sum doesn't work the whole sum out again. Names
    /// and ranges coming or going forget it all.
    known_ranges: std::cell::RefCell<HashMap<croft_syntax::ast::ExprId, Option<range::Known>>>,
    /// The constraints each `let` name in the body wrote, checked on its
    /// first value and on each value `set` gives it.
    let_constraints: HashMap<String, Vec<ConstraintUse>>,
    /// The type each `let` name in the body wrote, when its type arguments
    /// have constraints of their own, checked as its constraints are.
    let_types: HashMap<String, TypeExpr>,
    /// For each `let` name, the C variables its constraints' arguments were
    /// worked out into when it was named, one list for each constraint, with
    /// `None` for an argument known when the program is compiled.
    let_arguments: HashMap<String, Vec<Vec<Option<String>>>>,
    /// The `Length` of the `let`, result or field whose value is being
    /// written, so a step that grows it past that says so rather than only
    /// that a list is full.
    growing: Option<TargetLength>,
    /// Each `let` name kept in its inferred size, so a round of
    /// `settle_sizes` notes what each `set` gives it.
    tracked_lets: HashMap<String, inferred::TrackedLet>,
    /// The C name of the function being written, when it's a function,
    /// translation or operation, for messages about its stack frame.
    pub function: String,
    /// Writing an operation a task can pause in, so each port call is
    /// marked as a place its task pauses, and each call to another such
    /// operation as a step call.
    pub task: bool,
    /// The calls to operations written as steps, which the lines mark by
    /// their place in this list.
    pub(crate) step_calls: Vec<task::StepCall>,
    /// Whether the body spawned a task, so it waits for its tasks before it
    /// ends.
    pub(crate) spawns: bool,
    /// When the function's last parameter is a `Next`, what calling it
    /// takes and gives back.
    pub(crate) chain: Option<chain::Shape>,
    /// The C name of the function being written, when it may keep values
    /// larger than `scope::MOST_ON_STACK` in static storage: no call of it
    /// can start while another is still going (see
    /// `Generator::keeps_static`). Otherwise every value is on the stack.
    pub(crate) keeps_static: Option<String>,
    /// The statement being written, where an error about a copy it makes
    /// is reported.
    pub(crate) at: Option<croft_syntax::Span>,
    /// What an error about a copy the statement being written makes says
    /// to do instead, when the statement knows better than the general
    /// advice.
    pub(crate) copy_advice: Option<String>,
    /// How an error about a copy the statement being written makes names
    /// what's copied, when the statement knows better than the C name.
    pub(crate) copy_what: Option<String>,
    /// What an error about the copy of a `with`'s base says to do, while
    /// the `with` is written.
    pub(crate) with_advice: Option<String>,
    /// The `let` kept in the function's own result, `(*out)`, while it's
    /// in scope, so what's written to it isn't noted as a result of its own.
    pub(crate) result_let: Option<String>,
    /// Whether the next block written into `(*out)` is the function's body,
    /// whose last `let` may be kept in `(*out)` from the start.
    pub(crate) body_block: bool,
    /// The function that checks the result against its constraints, called
    /// wherever the function gives its value back: at the end, and at each
    /// guard that returns early.
    pub(crate) result_check: Option<String>,
    /// Variables on the stack holding a large map or set, cleared when the
    /// function starts, so they always hold one.
    pub(crate) cleared_first: Vec<String>,
    /// The key `set m = m.set(k, ...)` looked up before working out the
    /// new value, so a `get` or `contains` of the same key in it reads
    /// where that found it (see `map::set_key_in_place`).
    looked_up: Option<map::LookedUp>,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// A writer for a function in `context` that gives back its value as
    /// `returns` says.
    pub fn new(gen: &'g Generator<'a>, context: &str, returns: Returns) -> Self {
        Writer {
            gen,
            context: context.to_string(),
            label: String::new(),
            result_label: None,
            aggregate: None,
            own: None,
            returns,
            factory: false,
            emitted: Vec::new(),
            events_mark: None,
            never_fails: false,
            undoes_events: false,
            declarations: Vec::new(),
            lines: Vec::new(),
            depth: 1,
            names: HashSet::new(),
            parameters: Vec::new(),
            scopes: vec![HashMap::new()],
            views: HashSet::new(),
            bounded: HashMap::new(),
            returned: None,
            stable: HashSet::new(),
            changing: Vec::new(),
            handed: Vec::new(),
            free: Vec::new(),
            ranges: HashMap::new(),
            written_ranges: HashMap::new(),
            fewest: HashMap::new(),
            known_ranges: Default::default(),
            let_constraints: HashMap::new(),
            let_types: HashMap::new(),
            let_arguments: HashMap::new(),
            growing: None,
            tracked_lets: HashMap::new(),
            function: String::new(),
            task: false,
            step_calls: Vec::new(),
            spawns: false,
            chain: None,
            keeps_static: None,
            at: None,
            copy_advice: None,
            copy_what: None,
            with_advice: None,
            result_let: None,
            body_block: false,
            result_check: None,
            cleared_first: Vec::new(),
            looked_up: None,
        }
    }
}

/// The name an expression spells, if it is just a name: `ExitBlocked`, `Room.NotFound`.
pub fn path_of(value: &croft_syntax::ast::Expr) -> Option<croft_syntax::ast::Path> {
    use croft_syntax::ast::{ExprKind, Identifier, Path};

    match &value.kind {
        ExprKind::Name(name) => Some(Path {
            segments: vec![Identifier {
                name: name.clone(),
                span: value.span,
            }],
        }),
        ExprKind::Field(inner, field) => {
            let mut path = path_of(inner)?;
            path.segments.push(field.clone());
            Some(path)
        }
        _ => None,
    }
}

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
/// A `match` whose arms each give back a constant, written as a table.
mod lookup;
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
/// What `contains` and the lookups of maps and sets look for.
mod sought;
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

pub(crate) use block::{given_back, kept_result};
pub(crate) use constraint::has_contents_constraint;
pub(crate) use unused::mentions;
/// Whether a name is read or set, and where guards are.
pub(crate) mod usage;

use std::collections::{HashMap, HashSet};

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, TypeExpr};

pub use length::TargetLength;

use crate::Generator;

/// Where a value can be written straight to, rather than to a temporary of
/// its own: a place and its type.
pub type Into<'t> = Option<(&'t str, &'t Type)>;

/// How a function gives back its value or a failure.
pub enum Returns {
    /// `*out = value;` and failures as `out->ok = 0`.
    Value(Type),
    /// Nothing is given back, as from a check, and a failure just stops it.
    Nothing,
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
    /// The adapter function being written, named in full, as
    /// `quayside.all`, if it is one.
    pub adapter: Option<String>,
    /// The port function the adapter function being written fills, named
    /// in full, as `engine.screen_setup`, if it is one.
    pub port: Option<String>,
    /// The most characters each string parameter holds, by its C name,
    /// from the `Length` its port gives it, for copying it into a C string.
    pub string_lengths: HashMap<String, i64>,
    /// The parameter the function's own result `Length` names, such as
    /// `most`, whose room a `let` naming it in its `Length` is kept in.
    pub result_length: Option<String>,
    /// The result's value, `(*out).value`, when a `let` the body gives back
    /// as `Ok(data)` is made there, so making the result never clears it.
    pub(crate) kept_value: Option<String>,
    /// The C variable holding the most a `let`'s `Length` allows, while a
    /// native writes that `let`'s `Bytes`: the native is given that much
    /// room, or the room they have when that's less.
    pub(crate) bytes_room: Option<String>,
    /// The `let` names whose `Length` a native's room already kept to, so
    /// it isn't checked again.
    room_kept: HashSet<String>,
    /// The `let` names a native gave their value, held in the C type it
    /// wrote, so a `Length` that type can't break isn't checked.
    native_lets: HashSet<String>,
    pub returns: Returns,
    declarations: Vec<String>,
    lines: Vec<String>,
    depth: usize,
    /// The depth of the C block a `loop` that never ends was just written
    /// in, while it's still open: nothing after that loop can run, so
    /// lines are left out until the block closes.
    ended_at: Option<usize>,
    names: HashSet<String>,
    /// C parameters, marked as used in `finish` if the body never reads them.
    parameters: Vec<String>,
    scopes: Vec<HashMap<String, (String, Type)>>,
    /// C names holding a `croft_string_view`: the function's string
    /// parameters, borrowed rather than copied.
    pub(crate) views: HashSet<String>,
    /// String views standing for a string literal, while a port call that
    /// passes one writes its adapter's `native` call in place, each with
    /// the C literal C is given for it rather than a copy.
    pub(crate) c_strings: HashMap<String, String>,
    /// C names and places whose strings have a bound, and their types:
    /// `t_3` is a `List<Text(32)>`, `p_line` a `Text(32)`.
    pub(crate) bounded: HashMap<String, Type>,
    /// What the function was seen to give back: its result type, with the
    /// bounds of every value written to `out`.
    pub(crate) returned: Option<Type>,
    /// For a whole-number result, the lowest and highest number written to
    /// `out` so far, or `Some(None)` once one was written whose range isn't
    /// known. `None` while nothing has been.
    pub(crate) given_back: Option<Option<range::Span>>,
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
    /// The C type of each variable the function declares, such as
    /// `croft_i8` for `v_step`, so arithmetic can tell a `signed char`
    /// from an `unsigned char`.
    pub(crate) c_types: HashMap<String, String>,
    /// C names holding a whole number whose values are known, such as a
    /// parameter with a `Range` or a `let` of a sum of two of them.
    pub(crate) ranges: HashMap<String, range::Span>,
    /// The values the whole number being checked against a `let`'s
    /// constraints can be, when they're known, while its check is written.
    pub(crate) checking_range: Option<range::Span>,
    /// C names holding a whole number whose own `Range` has constant ends:
    /// a parameter, a `let` or a loop counter. A native given one takes it
    /// in a type that holds that `Range` (`written_range`).
    pub(crate) written_ranges: HashMap<String, range::Span>,
    /// The Croft names of parameters whose range comes from every call
    /// rather than a `Range` the program wrote.
    pub(crate) inferred_parameters: HashSet<String>,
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
    /// The C variable of each whole-number `let` that's `set` later but
    /// kept in the narrow C type its `Range` gives it, and that type. Each
    /// value `set` gives it is checked as a whole `croft_int` first.
    narrow_lets: HashMap<String, &'static str>,
    /// The `Length` of the `let`, result or field whose value is being
    /// written, so a step that grows it past that says so rather than only
    /// that a list is full.
    growing: Option<TargetLength>,
    /// Each `let` name kept in its inferred size, so a round of
    /// `settle_sizes` notes what each `set` gives it.
    tracked_lets: HashMap<String, inferred::TrackedLet>,
    /// The C name of the function being written, when it's a function or
    /// operation, for messages about its stack frame.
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
    /// The declaration whose constraints the result keeps, and those
    /// constraints, when a value given back could be known to keep them
    /// (see `kept_result`). One that `croft check` worked out and found
    /// keeps them all isn't checked again.
    pub(crate) result_kept: Option<(Resolved, Vec<ConstraintUse>)>,
    /// What a broken result check calls the result, such as `next: the
    /// result`, when the function has `result_check`.
    pub(crate) result_what: String,
    /// Variables on the stack holding a large map or set, cleared when the
    /// function starts, so they always hold one.
    pub(crate) cleared_first: Vec<String>,
    /// The key `m = m.set(k, ...)` looked up before working out the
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
            adapter: None,
            port: None,
            string_lengths: HashMap::new(),
            result_length: None,
            kept_value: None,
            bytes_room: None,
            room_kept: HashSet::new(),
            native_lets: HashSet::new(),
            returns,
            declarations: Vec::new(),
            lines: Vec::new(),
            depth: 1,
            ended_at: None,
            names: HashSet::new(),
            parameters: Vec::new(),
            scopes: vec![HashMap::new()],
            views: HashSet::new(),
            c_strings: HashMap::new(),
            bounded: HashMap::new(),
            returned: None,
            given_back: None,
            stable: HashSet::new(),
            changing: Vec::new(),
            handed: Vec::new(),
            free: Vec::new(),
            c_types: HashMap::new(),
            ranges: HashMap::new(),
            checking_range: None,
            written_ranges: HashMap::new(),
            inferred_parameters: HashSet::new(),
            fewest: HashMap::new(),
            known_ranges: Default::default(),
            let_constraints: HashMap::new(),
            let_types: HashMap::new(),
            let_arguments: HashMap::new(),
            narrow_lets: HashMap::new(),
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
            result_kept: None,
            result_what: String::new(),
            cleared_first: Vec::new(),
            looked_up: None,
        }
    }
}

//! `croft size`: how much memory a program's types and functions take on
//! one target, worked out from the C it generates, and where to shrink it.
//! The report is data; the command line lays it out.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use croft_analysis::manifest::LayoutSource;
use croft_analysis::symbols::SymbolKind;
use croft_analysis::{Program, Type};

use crate::c_source::{self, Declaration, Function};
use crate::generator::Defaults;
use crate::names::c_name;
use crate::types::memory::{round_up, Layout};
use crate::{GeneratedFile, Generator};

/// How many of the largest function frames the report lists.
const FRAMES_SHOWN: usize = 10;

/// What `croft size` reports for one target, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeReport {
    pub target: String,
    /// The bytes a pointer takes on the target.
    pub pointer_size: i64,
    /// The most bytes a value is aligned to on the target.
    pub alignment: i64,
    /// The least bytes a struct is aligned to on the target.
    pub struct_alignment: i64,
    /// Where the three sizes above come from: the target's compiler or
    /// its settings in `croft.toml`.
    pub layout_source: LayoutSource,
    /// Each aggregate, entity and value, largest first.
    pub types: Vec<TypeSize>,
    /// The functions whose own variables take the most stack, largest first.
    pub frames: Vec<FrameSize>,
    /// The bytes the variables kept outside any function take, with the
    /// values functions keep in static storage, worked out from the
    /// generated C alone, without the C library's.
    pub static_data: i64,
    /// The values functions keep in static storage rather than on the
    /// stack, largest first.
    pub static_values: Vec<StaticValue>,
    /// The most stack the program's own variables can take at once.
    pub stack: Stack,
    /// How many characters strings hold.
    pub strings: Capacities,
    /// How many values a `Bytes` holds, if the program uses any.
    pub bytes: Option<Capacities>,
    /// How many items lists of each item type hold, by list type.
    pub lists: Vec<(String, Capacities)>,
}

impl SizeReport {
    /// The bytes the program's own data takes: its static data and its
    /// deepest stack, or nothing when the stack has no limit.
    pub fn data_bytes(&self) -> Option<i64> {
        match &self.stack {
            Stack::Deepest { bytes, .. } => Some(self.static_data + bytes),
            Stack::Recursive { .. } => None,
        }
    }
}

/// The bytes one aggregate, entity or value takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeSize {
    /// The type with its context, such as `Shop.Shelf`.
    pub name: String,
    pub in_memory: i64,
    /// The bytes a repository's aggregate takes when saved, for one that
    /// has a repository.
    pub stored: Option<i64>,
}

/// The bytes the variables at the top of one generated C function take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSize {
    pub function: String,
    pub bytes: i64,
}

/// One value a generated C function keeps in static storage rather than on
/// the stack, as larger than `MOST_ON_STACK` on a target with 32-bit
/// lengths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticValue {
    /// The C function it's in, as stack frames name them.
    pub function: String,
    /// What it holds: each `let` it holds with where it's written, such as
    /// `` `counts` at runs.croft:21 ``, or `a temporary`.
    pub holds: String,
    pub bytes: i64,
}

/// A value the generator kept in static storage, as it wrote it: the C
/// function and variable, and what it holds, such as `` `counts` at
/// runs.croft:21 ``, when that has a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StaticDeclared {
    pub function: String,
    pub variable: String,
    pub held: Vec<String>,
}

/// The most stack the variables of the generated C functions take at once:
/// along the chain of calls from `main` whose frames add up to the most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stack {
    /// The deepest chain: the bytes its frames take, its functions from
    /// `main` on, and the one whose own frame takes the most, if any takes
    /// some.
    Deepest {
        bytes: i64,
        calls: Vec<String>,
        largest: Option<FrameSize>,
        /// The `let` kept in its inferred size that takes the most of the
        /// largest frame, when it holds more than the target's default.
        inferred: Option<InferredValue>,
    },
    /// A function calls itself, directly or through others, so the stack
    /// has no limit: the functions round the loop, the first again at the end.
    Recursive { calls: Vec<String> },
}

/// A `let` kept in its inferred size in a generated C function, so a stack
/// too deep for the target can name it and the `Length` that would shrink it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredValue {
    /// The C function it's in, as stack frames name them.
    pub function: String,
    /// The `let`'s name.
    pub name: String,
    /// The characters or `Bytes` values it holds.
    pub holds: i64,
    /// The bytes it takes.
    pub bytes: i64,
    /// What a string or `Bytes` with no `Length` holds on the target.
    pub default: i64,
    /// Whether it's `Bytes` rather than a string.
    pub is_bytes: bool,
    /// The value, as written, that gave it its size.
    pub from: String,
    /// Its first value, as written, or `...` when long.
    pub first: String,
}

/// How much one kind of string, `Bytes` or list holds: the target's default
/// for one with no `Length`, and each size a `Length` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capacities {
    /// What one with no `Length` holds.
    pub default: i64,
    /// The bytes one with no `Length` takes.
    pub default_bytes: i64,
    /// What those with a `Length` of their own hold, smallest first.
    pub sized: Vec<i64>,
}

/// The report for one target.
pub fn size_report(program: &Program, target: &str) -> Result<SizeReport, String> {
    let (_, report) = generate_with_report(program, target)?;

    Ok(report)
}

/// The C files for one target, and the report on them, from one pass, so
/// `croft compile` and `croft run` can check the stack for little more
/// than writing the C costs.
pub fn generate_with_report(
    program: &Program,
    target: &str,
) -> Result<(Vec<GeneratedFile>, SizeReport), String> {
    generate_with_defaults(program, target, Defaults::default())
}

/// The C files and report for one target, as `generate_with_report` gives
/// them, with `defaults` in place of the target's own.
pub(crate) fn generate_with_defaults(
    program: &Program,
    target: &str,
    defaults: Defaults,
) -> Result<(Vec<GeneratedFile>, SizeReport), String> {
    let generator = Generator::with_defaults(program, target, defaults)?;

    // The generator found the target, so the manifest has it.
    let layout_source = (program.manifest.as_ref())
        .and_then(|manifest| manifest.target(target))
        .map(|config| config.layout_source.clone())
        .ok_or_else(|| format!("croft.toml has no target `{target}`"))?;
    let files = generator.generate()?;

    let c: Vec<&str> = (files.iter())
        .filter(|file| file.name.ends_with(".c"))
        .map(|file| file.contents.as_str())
        .collect();

    let headers: String = (files.iter())
        .map(|file| file.contents.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let counts = c_source::defines(&headers);

    let functions: Vec<Function> = c.iter().flat_map(|c| c_source::functions(c)).collect();
    let globals: Vec<Declaration> = c.iter().flat_map(|c| c_source::globals(c)).collect();

    let pointer = generator.scalar(generator.sizes.pointer_size);
    let typedefs: HashMap<String, (bool, Vec<Declaration>)> =
        c.iter().flat_map(|c| c_source::typedefs(c)).collect();
    let layout = |c_type: &str| c_layout(&generator, &typedefs, pointer, &counts, c_type);
    let frames = frames(&functions, pointer, &counts, layout);
    let static_values = static_values(
        &functions,
        &generator.static_values.borrow(),
        pointer,
        &counts,
        layout,
    );

    let kept_static: Vec<Declaration> = (functions.iter())
        .flat_map(|function| function.variables.iter())
        .filter(|declared| declared.is_static)
        .cloned()
        .collect();

    let report = SizeReport {
        target: target.to_string(),
        pointer_size: generator.sizes.pointer_size,
        alignment: generator.sizes.alignment,
        struct_alignment: generator.sizes.struct_alignment,
        layout_source,
        types: generator.type_sizes(),
        frames: largest_frames(&frames),
        static_data: variables_size(&globals, pointer, &counts, layout)
            + variables_size(&kept_static, pointer, &counts, layout),
        static_values,
        stack: with_inferred(
            deepest_stack(&functions, &frames, &generator.through_calls()),
            &generator.inferred_values.borrow(),
        ),
        strings: generator.string_capacities(),
        bytes: generator.bytes_capacities(),
        lists: generator.list_capacities(),
    };

    Ok((files, report))
}

impl<'a> Generator<'a> {
    /// Each aggregate, entity and value, in memory and, for a repository's
    /// aggregate, saved.
    fn type_sizes(&self) -> Vec<TypeSize> {
        let mut types = Vec::new();

        for kind in [SymbolKind::Aggregate, SymbolKind::Entity, SymbolKind::Value] {
            for named in self.model.all(kind) {
                if named.context.starts_with("Std.") {
                    continue;
                }

                let ty = Type::Named(named.clone());
                let stored = (kind == SymbolKind::Aggregate
                    && self
                        .storages
                        .keys()
                        .any(|r| self.model.repository_aggregate(r).as_ref() == Some(&named)))
                .then(|| 4 + self.serialized_size(&ty));

                types.push(TypeSize {
                    name: format!("{}.{}", named.context, named.name),
                    in_memory: self.memory_size(&ty),
                    stored,
                });
            }
        }

        types.sort_by(|a, b| b.in_memory.cmp(&a.in_memory).then(a.name.cmp(&b.name)));

        types
    }

    /// How many characters strings hold: one with nothing to bound it, and
    /// those kept in sizes of their own.
    fn string_capacities(&self) -> Capacities {
        Capacities {
            default: self.sizes.string_capacity,
            default_bytes: self.memory_size(&Type::String),
            sized: self.texts.borrow().iter().copied().collect(),
        }
    }

    /// How many values each `Bytes` holds, as for strings, or nothing for a
    /// program that uses no `Bytes`.
    fn bytes_capacities(&self) -> Option<Capacities> {
        let sized: Vec<i64> = self.byte_sizes.borrow().iter().copied().collect();
        let full = self.used_types.borrow().0.contains(&Type::Bytes);

        if sized.is_empty() && !full {
            return None;
        }

        Some(Capacities {
            default: self.sizes.bytes_capacity,
            default_bytes: self.memory_size(&Type::Bytes),
            sized,
        })
    }

    /// How many items the lists of each item type hold: one with nothing
    /// to bound it, and those kept in sizes of their own.
    fn list_capacities(&self) -> Vec<(String, Capacities)> {
        let mut lists: BTreeMap<String, (Type, BTreeSet<i64>)> = BTreeMap::new();

        for ty in self.used_types.borrow().0.iter() {
            let (item, sized) = match ty {
                Type::List(item) => (item, None),
                Type::SizedList(item, length) => (item, Some(i64::from(*length))),
                _ => continue,
            };

            let entry = (lists.entry(format!("List<{item}>")))
                .or_insert_with(|| (Type::list((**item).clone()), BTreeSet::new()));

            entry.1.extend(sized);
        }

        (lists.into_iter())
            .map(|(name, (list, sized))| {
                let Type::List(item) = &list else {
                    unreachable!("made as a list above");
                };

                let capacities = Capacities {
                    default: self.sizes.list_capacity(item),
                    default_bytes: self.memory_size(&list),
                    sized: sized.into_iter().collect(),
                };

                (name, capacities)
            })
            .collect()
    }
}

/// How the C type `c_type` sits in memory: a type of the program's, a whole
/// number passed in a narrow type (`CROFT_RANGED(croft_u8)`, which is a
/// `croft_int` when checks are on), or a struct or union the C names with
/// `typedef` itself, such as a task's frame, laid out from its fields.
fn c_layout(
    generator: &Generator,
    typedefs: &HashMap<String, (bool, Vec<Declaration>)>,
    pointer: Layout,
    counts: &HashMap<String, i64>,
    c_type: &str,
) -> Option<Layout> {
    if let Some(layout) = generator.c_type_layout(c_type) {
        return Some(layout);
    }

    if let Some(inner) = (c_type.strip_prefix("CROFT_RANGED(")).and_then(|t| t.strip_suffix(')')) {
        let kept = if generator.checks() {
            "croft_int"
        } else {
            inner
        };

        return generator.c_type_layout(kept);
    }

    let (union, fields) = typedefs.get(c_type)?;

    let laid_out: Vec<Layout> = (fields.iter())
        .map(|field| {
            let item = c_layout(generator, typedefs, pointer, counts, &field.c_type)
                .unwrap_or(Layout { size: 0, align: 1 });

            variable_layout(&field.variable, item, pointer, counts)
        })
        .collect();

    Some(match union {
        true => generator.union(laid_out),
        false => generator.record(laid_out),
    })
}

/// The functions whose own variables take the most stack, largest first,
/// leaving out those with none.
fn largest_frames(frames: &[FrameSize]) -> Vec<FrameSize> {
    let mut largest: Vec<FrameSize> = (frames.iter())
        .filter(|frame| frame.bytes > 0)
        .cloned()
        .collect();

    largest.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.function.cmp(&b.function)));
    largest.truncate(FRAMES_SHOWN);

    largest
}

/// Each function with the bytes of the variables it declares at its top
/// on the stack, leaving out those it keeps in static storage, using
/// `layout` for each C type.
fn frames(
    functions: &[Function],
    pointer: Layout,
    counts: &HashMap<String, i64>,
    layout: impl Fn(&str) -> Option<Layout>,
) -> Vec<FrameSize> {
    (functions.iter())
        .map(|function| {
            let on_stack: Vec<Declaration> = (function.variables.iter())
                .filter(|declared| !declared.is_static)
                .cloned()
                .collect();

            FrameSize {
                function: function.name.clone(),
                bytes: variables_size(&on_stack, pointer, counts, &layout),
            }
        })
        .collect()
}

/// The values the functions keep in static storage, the largest first and
/// at most `FRAMES_SHOWN` of them, each named as `declared`, the generator's
/// notes, say, using `layout` for each C type.
fn static_values(
    functions: &[Function],
    declared: &[StaticDeclared],
    pointer: Layout,
    counts: &HashMap<String, i64>,
    layout: impl Fn(&str) -> Option<Layout>,
) -> Vec<StaticValue> {
    let mut values: Vec<StaticValue> = Vec::new();

    for function in functions {
        for variable in function
            .variables
            .iter()
            .filter(|declared| declared.is_static)
        {
            let item = layout(&variable.c_type).unwrap_or(Layout { size: 0, align: 1 });
            let bytes = variable_layout(&variable.variable, item, pointer, counts).size;
            let name = variable.variable.split('[').next().unwrap_or_default();

            let noted = (declared.iter())
                .find(|noted| noted.function == function.name && noted.variable == name)
                .filter(|noted| !noted.held.is_empty());

            values.push(StaticValue {
                function: function.name.clone(),
                holds: noted
                    .map_or_else(|| "a temporary".to_string(), |noted| noted.held.join(", ")),
                bytes,
            });
        }
    }

    values.sort_by(|a, b| {
        (b.bytes.cmp(&a.bytes))
            .then(a.function.cmp(&b.function))
            .then(a.holds.cmp(&b.holds))
    });
    values.truncate(FRAMES_SHOWN);

    values
}

/// The bytes `variables` take side by side, using `layout` for each C type:
/// a variable such as `*from` takes a `pointer`, and an array such as
/// `croft_length order[500]` as many items as it holds, its length a number or
/// a name in `counts`. Each variable starts at a multiple of its alignment,
/// as a compiler lays them out.
fn variables_size(
    variables: &[Declaration],
    pointer: Layout,
    counts: &HashMap<String, i64>,
    layout: impl Fn(&str) -> Option<Layout>,
) -> i64 {
    let mut total = 0;

    for declared in variables {
        let item = layout(&declared.c_type).unwrap_or(Layout { size: 0, align: 1 });
        let variable = variable_layout(&declared.variable, item, pointer, counts);

        total = round_up(total, variable.align) + variable.size;
    }

    total
}

/// How a variable declared as `variable`, such as `t`, `*from` or
/// `order[500]`, sits in memory when one of its C type is laid out as
/// `item`.
fn variable_layout(
    variable: &str,
    item: Layout,
    pointer: Layout,
    counts: &HashMap<String, i64>,
) -> Layout {
    if variable.starts_with('*') {
        return pointer;
    }

    let Some((_, lengths)) = variable.split_once('[') else {
        return item;
    };

    let count: i64 = (lengths.split('['))
        .map(|length| {
            let length = length.trim_end_matches(']').trim();

            (length.parse::<i64>().ok())
                .or_else(|| counts.get(length).copied())
                .unwrap_or(1)
        })
        .product();

    Layout::array(item, count)
}

/// The most stack the generated functions' own variables take at once:
/// the chain of calls from `main` whose frames add up to the most, or from
/// any function when there's no `main`. A call through a value of a named
/// signature counts by `through`: each function it can run, from the
/// function whose frame it runs above, with the frames of the functions it
/// was passed through between. Return addresses and saved registers aren't
/// counted.
fn deepest_stack(functions: &[Function], frames: &[FrameSize], through: &[Through]) -> Stack {
    let mut bytes: HashMap<&str, i64> = (frames.iter())
        .map(|frame| (frame.function.as_str(), frame.bytes))
        .collect();

    let mut calls: HashMap<&str, Vec<&str>> = (functions.iter())
        .map(|function| {
            let called = (function.calls.iter())
                .map(String::as_str)
                .filter(|name| bytes.contains_key(name))
                .collect();

            (function.name.as_str(), called)
        })
        .collect();

    // A list run as a chain can hold as many of its items on the stack as
    // it holds, so it's reached through a step that takes that many of the
    // largest, each with the `croft_next` it's given.
    let mut chains: HashMap<&str, (&Chain, Vec<&str>)> = HashMap::new();

    // A function passed through others runs above their frames too, so
    // it's reached through a step that takes their bytes together.
    for (from, to, between, between_name, chain) in through {
        if !bytes.contains_key(from.as_str()) || !bytes.contains_key(to.as_str()) {
            continue;
        }

        let to = match chain {
            Some(chain) => {
                let entry = chains.entry(chain.name.as_str());
                let (_, items) = entry.or_insert((chain, Vec::new()));
                items.push(String::as_str(to));
                chain.name.as_str()
            }
            None => to.as_str(),
        };

        if between.is_empty() {
            let from_calls = calls.entry(from.as_str()).or_default();

            if !from_calls.contains(&to) {
                from_calls.push(to);
            }

            continue;
        }

        let taken = (between.iter())
            .map(|name| bytes.get(name.as_str()).copied().unwrap_or(0))
            .sum();

        bytes.insert(between_name.as_str(), taken);

        let between_calls = calls.entry(between_name.as_str()).or_default();

        if !between_calls.contains(&to) {
            between_calls.push(to);
        }

        let from_calls = calls.entry(from.as_str()).or_default();

        if !from_calls.contains(&between_name.as_str()) {
            from_calls.push(between_name.as_str());
        }
    }

    for (name, (chain, items)) in chains {
        let frame = |item: &str| bytes.get(item).copied().unwrap_or(0) + chain.link;

        let taken = match &chain.lists {
            Some(lists) => (lists.iter())
                .map(|list| list.iter().map(|item| frame(item)).sum())
                .max()
                .unwrap_or(0),
            None => chain.levels * items.iter().map(|item| frame(item)).max().unwrap_or(0),
        };

        bytes.insert(name, taken);
        calls.insert(name, items);
    }

    let has_main = bytes.contains_key("main");

    let starts: Vec<&str> = (functions.iter())
        .map(|function| function.name.as_str())
        .filter(|name| !has_main || *name == "main")
        .collect();

    let mut walk = Walk {
        bytes: &bytes,
        calls: &calls,
        deepest: HashMap::new(),
        open: Vec::new(),
        turning: false,
    };

    let mut found: (i64, Vec<String>) = (0, Vec::new());

    for start in starts {
        match walk.deepest_from(start) {
            Err(calls) => return Stack::Recursive { calls },
            Ok(chain) if chain.0 > found.0 => found = chain,
            Ok(_) => {}
        }
    }

    let (bytes_taken, calls) = found;

    Stack::Deepest {
        bytes: bytes_taken,
        largest: largest_on(&calls, &bytes),
        calls,
        inferred: None,
    }
}

/// `stack` with the `let` in its largest frame that takes the most and is
/// kept in an inferred size longer than the target's default, among
/// `inferred`.
fn with_inferred(stack: Stack, inferred: &[InferredValue]) -> Stack {
    let Stack::Deepest {
        bytes,
        calls,
        largest: Some(largest),
        ..
    } = stack
    else {
        return stack;
    };

    let found = (inferred.iter())
        .filter(|value| value.function == largest.function && value.holds > value.default)
        .max_by_key(|value| value.bytes)
        .cloned();

    Stack::Deepest {
        bytes,
        calls,
        largest: Some(largest),
        inferred: found,
    }
}

/// A function run through a value of a named signature, as C names: the
/// function whose frame it runs above, the function, the functions it was
/// passed through between, and the name the report shows for those.
pub(crate) type Through = (String, String, Vec<String>, String, Option<Chain>);

/// A list run as a chain, which a function run through a value is an item
/// or the end of: the name the report shows for it, how many items can be
/// on the stack at once, and what each takes besides its own frame, the
/// `croft_next` it's given.
#[derive(Clone)]
pub(crate) struct Chain {
    name: String,
    levels: i64,
    link: i64,
    /// Every list the chain can run, each as the functions in it, when
    /// they're known: the stack takes the frames of the longest of them.
    lists: Option<Vec<Vec<String>>>,
}

impl<'a> Generator<'a> {
    /// Each function run through a value of a named signature, as C names.
    fn through_calls(&self) -> Vec<Through> {
        (self.facts.through.iter())
            .map(|call| {
                let between: Vec<String> = call.via.iter().map(c_name).collect();
                let from = c_name(&call.from);
                let shown = format!("{} (given by {from})", between.join(" > "));

                let chain = call.chain.map(|list| {
                    let levels = self.capacity(self.facts.type_of(list));
                    let lists = (self.facts.chain_lists.get(&list)).map(|lists| {
                        (lists.iter())
                            .map(|list| list.iter().map(c_name).collect())
                            .collect()
                    });

                    Chain {
                        name: format!("chain of up to {levels} (run by {from})"),
                        levels,
                        link: self.memory_size(&Type::Next(None)),
                        lists,
                    }
                });

                (from, c_name(&call.to), between, shown, chain)
            })
            .collect()
    }
}

/// The function on a chain of `calls` whose own frame takes the most, the
/// first of them on a tie, or nothing when none takes any.
fn largest_on(calls: &[String], bytes: &HashMap<&str, i64>) -> Option<FrameSize> {
    let mut largest: Option<FrameSize> = None;

    for function in calls {
        let taken = bytes.get(function.as_str()).copied().unwrap_or(0);
        let larger = largest
            .as_ref()
            .map_or(taken > 0, |most| taken > most.bytes);

        if larger {
            largest = Some(FrameSize {
                function: function.clone(),
                bytes: taken,
            });
        }
    }

    largest
}

/// The scheduler's function that gives the tasks a turn. Code waiting
/// outside the tasks calls it, but a task's step never does while it has
/// its turn, even through the same wait functions, since the scheduler
/// checks `croft_tasks_turning` first. The walk keeps to that rule.
const TURN: &str = "croft_tasks_turn";

/// A walk through the calls between functions, remembering the deepest
/// chain from each function already seen, inside a turn and outside one.
struct Walk<'a> {
    bytes: &'a HashMap<&'a str, i64>,
    calls: &'a HashMap<&'a str, Vec<&'a str>>,
    deepest: HashMap<(&'a str, bool), (i64, Vec<String>)>,
    /// The functions on the chain being walked, and whether each runs
    /// inside a turn, to catch one calling back into itself.
    open: Vec<(&'a str, bool)>,
    /// Whether the chain being walked is inside a turn.
    turning: bool,
}

impl<'a> Walk<'a> {
    /// The bytes and functions of the deepest chain from `function`, or the
    /// functions round a loop of calls when it reaches one.
    fn deepest_from(&mut self, function: &'a str) -> Result<(i64, Vec<String>), Vec<String>> {
        let turning = self.turning;
        let key = (function, turning);

        if let Some(found) = self.deepest.get(&key) {
            return Ok(found.clone());
        }

        if let Some(at) = self.open.iter().position(|open| *open == key) {
            let mut round: Vec<String> = self.open[at..]
                .iter()
                .map(|(name, _)| name.to_string())
                .collect();
            round.push(function.to_string());

            return Err(round);
        }

        self.open.push(key);
        self.turning = turning || function == TURN;

        let mut below = (0, Vec::new());

        for called in self.calls.get(function).into_iter().flatten() {
            // A turn never starts inside another.
            if *called == TURN && self.turning {
                continue;
            }

            let chain = self.deepest_from(called)?;

            if chain.0 > below.0 || below.1.is_empty() {
                below = chain;
            }
        }

        self.turning = turning;
        self.open.pop();

        let mut calls = vec![function.to_string()];
        calls.extend(below.1);

        let found = (
            self.bytes.get(function).copied().unwrap_or(0) + below.0,
            calls,
        );
        self.deepest.insert(key, found.clone());

        Ok(found)
    }
}

/// Tests for working out function frame sizes.
#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{deepest_stack, FrameSize, Layout, Stack, StaticDeclared, StaticValue};
    use crate::c_source;

    /// Each function in `c` with the bytes of its own variables.
    fn frames(c: &str, pointer: Layout, layout: impl Fn(&str) -> Option<Layout>) -> Vec<FrameSize> {
        let counts = HashMap::from([("CAPACITY".to_string(), 3)]);

        super::frames(&c_source::functions(c), pointer, &counts, layout)
    }

    /// A two-byte pointer with no padding, as on the Z80 and 6502.
    const POINTER: Layout = Layout { size: 2, align: 1 };

    /// Lays out the C types the tests use as an 8-bit compiler does: each
    /// takes its own size, with no padding.
    fn packed(c_type: &str) -> Option<Layout> {
        let size = match c_type {
            "croft_int" => 4,
            "croft_u16" | "croft_length" => 2,
            "croft_u8" => 1,
            _ => return None,
        };

        Some(Layout { size, align: 1 })
    }

    /// A frame for `function` taking `bytes`.
    fn frame(function: &str, bytes: i64) -> FrameSize {
        FrameSize {
            function: function.to_string(),
            bytes,
        }
    }

    /// Each function's frame is the sum of the variables declared at its top.
    #[test]
    fn adds_up_the_variables_at_the_top_of_each_function() {
        let c = "void Shop_open(croft_u8 p_day, croft_bool *out)\n{\n    croft_int t;\n    croft_u8 t_2;\n\n    t = 1;\n}\n\n\
                 static croft_bool croft_check(void)\n{\n    return 1;\n}\n";

        assert_eq!(
            frames(c, POINTER, packed),
            vec![frame("Shop_open", 5), frame("croft_check", 0)]
        );
    }

    /// An array counts each item it holds, and a pointer its own size
    /// whatever it points to, as a sort's index arrays and its places do.
    #[test]
    fn counts_each_item_of_an_array_and_a_pointer_as_a_pointer() {
        let c = "void Shop_sort(croft_list_int *out)\n{\n    croft_length index;\n    \
                 croft_length order[500];\n    croft_int keys[500];\n    croft_int *from;\n\n    index = 0;\n}\n";

        assert_eq!(
            frames(c, POINTER, packed),
            vec![frame("Shop_sort", 2 + 1000 + 2000 + 2)]
        );
    }

    /// On a machine that aligns values, each variable starts at a multiple
    /// of its alignment, as on the 68000, where a byte before a number
    /// leaves a byte of padding.
    #[test]
    fn pads_each_variable_to_its_alignment() {
        let c = "void Shop_open(void)\n{\n    croft_u8 day;\n    croft_int t;\n    croft_int *from;\n\n    t = 1;\n}\n";

        let aligned = |c_type: &str| {
            packed(c_type).map(|layout| Layout {
                align: layout.size.min(2),
                ..layout
            })
        };

        let pointer = Layout { size: 4, align: 2 };

        assert_eq!(
            frames(c, pointer, aligned),
            vec![frame("Shop_open", 1 + 1 + 4 + 4)]
        );
    }

    /// An array whose length is a name counts as many items as `#define`
    /// gives it.
    #[test]
    fn counts_an_array_whose_length_is_a_name() {
        let c = "void Shop_open(void)\n{\n    croft_int kept[CAPACITY];\n\n    kept[0] = 1;\n}\n";

        assert_eq!(frames(c, POINTER, packed), vec![frame("Shop_open", 12)]);
    }

    /// A variable a function keeps in static storage isn't in its frame,
    /// and it's listed with what the generator noted it holds, the largest
    /// first.
    #[test]
    fn counts_a_static_value_apart_from_the_frame() {
        let c =
            "void Shop_count(croft_int *out)\n{\n    static croft_length order[CAPACITY];\n    \
                 static croft_int t;\n    croft_u8 day;\n\n    t = 0;\n}\n";

        let functions = c_source::functions(c);
        let counts = HashMap::from([("CAPACITY".to_string(), 3)]);

        let declared = [StaticDeclared {
            function: "Shop_count".to_string(),
            variable: "order".to_string(),
            held: vec!["`order` at shop.croft:4".to_string()],
        }];

        assert_eq!(frames(c, POINTER, packed), vec![frame("Shop_count", 1)]);
        assert_eq!(
            super::static_values(&functions, &declared, POINTER, &counts, packed),
            vec![
                StaticValue {
                    function: "Shop_count".to_string(),
                    holds: "`order` at shop.croft:4".to_string(),
                    bytes: 6,
                },
                StaticValue {
                    function: "Shop_count".to_string(),
                    holds: "a temporary".to_string(),
                    bytes: 4,
                },
            ]
        );
    }

    /// The deepest stack follows the calls from `main` whose frames add up
    /// to the most, not the single largest frame.
    #[test]
    fn follows_the_deepest_chain_of_calls_from_main() {
        let c = "int main(void)\n{\n    croft_u8 day;\n\n    Shop_open();\n    Shop_close();\n    return 0;\n}\n\n\
                 void Shop_open(void)\n{\n    croft_int t;\n\n    Shop_count();\n}\n\n\
                 void Shop_count(void)\n{\n    croft_int t;\n\n    t = 1;\n}\n\n\
                 void Shop_close(void)\n{\n    croft_length order[3];\n\n    order[0] = 1;\n}\n\n\
                 void Shop_unused(void)\n{\n    croft_length order[100];\n\n    order[0] = 1;\n}\n";

        let functions = c_source::functions(c);
        let frames = frames(c, POINTER, packed);

        assert_eq!(
            deepest_stack(&functions, &frames, &[]),
            Stack::Deepest {
                bytes: 1 + 4 + 4,
                calls: vec![
                    "main".to_string(),
                    "Shop_open".to_string(),
                    "Shop_count".to_string()
                ],
                largest: Some(frame("Shop_open", 4)),
                inferred: None,
            }
        );
    }

    /// A function run through a value counts above the function that gave
    /// it and every function it was passed through, though the C only
    /// calls it through a pointer.
    #[test]
    fn counts_a_function_run_through_a_value_above_those_it_was_passed_through() {
        let c = "int main(void)\n{\n    croft_u8 day;\n\n    Shop_apply(Shop_price);\n    return 0;\n}\n\n\
                 void Shop_apply(Shop_Fare p_fare)\n{\n    croft_int t;\n\n    p_fare();\n}\n\n\
                 void Shop_price(void)\n{\n    croft_length order[3];\n\n    order[0] = 1;\n}\n";

        let functions = c_source::functions(c);
        let frames = frames(c, POINTER, packed);

        let through = [(
            "main".to_string(),
            "Shop_price".to_string(),
            vec!["Shop_apply".to_string()],
            "Shop_apply (given by main)".to_string(),
            None,
        )];

        assert_eq!(
            deepest_stack(&functions, &frames, &through),
            Stack::Deepest {
                bytes: 1 + 4 + 6,
                calls: vec![
                    "main".to_string(),
                    "Shop_apply (given by main)".to_string(),
                    "Shop_price".to_string()
                ],
                largest: Some(frame("Shop_price", 6)),
                inferred: None,
            }
        );
    }

    /// A function that calls back into itself through another leaves the
    /// stack with no limit, and the report names the loop.
    #[test]
    fn finds_a_function_that_calls_itself() {
        let c = "int main(void)\n{\n    Shop_open();\n    return 0;\n}\n\n\
                 void Shop_open(void)\n{\n    Shop_count();\n}\n\n\
                 void Shop_count(void)\n{\n    Shop_open();\n}\n";

        let functions = c_source::functions(c);
        let frames = frames(c, POINTER, packed);

        assert_eq!(
            deepest_stack(&functions, &frames, &[]),
            Stack::Recursive {
                calls: vec![
                    "Shop_open".to_string(),
                    "Shop_count".to_string(),
                    "Shop_open".to_string()
                ],
            }
        );
    }

    /// Code outside the tasks gives them a turn while it waits, and a
    /// task waits through the same function, but a turn never starts
    /// inside another. The deepest stack goes through one turn, with no
    /// loop.
    #[test]
    fn follows_one_turn_through_a_wait() {
        let c = "int main(void)\n{\n    croft_u8 day;\n\n    croft_wait();\n    return 0;\n}\n\n\
                 void croft_wait(void)\n{\n    croft_int t;\n\n    croft_tasks_turn();\n}\n\n\
                 static void croft_tasks_turn(void)\n{\n    croft_int t;\n\n    Shop_step();\n}\n\n\
                 static int Shop_step(void)\n{\n    croft_length order[3];\n\n    croft_wait();\n    return 0;\n}\n";

        let functions = c_source::functions(c);
        let frames = frames(c, POINTER, packed);

        assert_eq!(
            deepest_stack(&functions, &frames, &[]),
            Stack::Deepest {
                bytes: 1 + 4 + 4 + 6 + 4,
                calls: vec![
                    "main".to_string(),
                    "croft_wait".to_string(),
                    "croft_tasks_turn".to_string(),
                    "Shop_step".to_string(),
                    "croft_wait".to_string()
                ],
                largest: Some(frame("Shop_step", 6)),
                inferred: None,
            }
        );
    }
}

//! The state shared by everything generated for one program and target.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use croft_analysis::symbols::{split_name, SymbolKind};
use croft_analysis::types::Resolved;
use croft_analysis::{Facts, Model, Program, Type};

use crate::program::inference::{Inferred, Seen};
use crate::program::natives::NativeCall;
use crate::program::serialize::Serializer;
use crate::report::{InferredValue, StaticDeclared};
use crate::size_hints::Observed;
use crate::target_rules::{program_rules, TargetError};
use crate::types::memory::Layout;
use crate::types::sizes::{Sizes, DEFAULT_LIST_CAPACITY};
use crate::value_sizes::{SizeSource, ValueSizes};

/// The standard context whose `BODY_LENGTH`, `PATH_LENGTH`, `QUERY_LENGTH`
/// and `HEADER_LENGTH` a target's `server` table sets.
const HTTP: &str = "Std.Http";

/// Generates the C for one program on one target.
pub struct Generator<'a> {
    pub(crate) program: &'a Program,
    pub(crate) model: Model<'a>,
    pub(crate) facts: &'a Facts,
    pub(crate) target: String,
    /// Whether a failure prints a short code in place of its message: the
    /// target's `error_short_codes`.
    pub(crate) error_short_codes: bool,
    /// Which adapter fills each port on this target.
    pub(crate) bindings: HashMap<Resolved, Resolved>,
    /// The adapter for `Storage` that keeps each repository's aggregates.
    pub(crate) storages: HashMap<Resolved, Resolved>,
    /// Types that need a function to turn them into bytes, or back, in the
    /// order first asked for.
    pub(crate) serialized: RefCell<(Vec<Serializer>, HashSet<Serializer>)>,
    /// What runs first: the domain's body, or the target's `main` service.
    pub(crate) start: Resolved,
    pub(crate) sizes: Sizes,
    /// Every C type used, in the order first seen; defined later in dependency order.
    pub(crate) used_types: RefCell<(Vec<Type>, HashSet<Type>)>,
    /// Types that need an equality function.
    pub(crate) equalities: RefCell<(Vec<Type>, HashSet<Type>)>,
    /// Types copied in parts, by C type, each needing a copy function.
    pub(crate) copies: RefCell<(Vec<Type>, HashSet<String>)>,
    /// Types that need a hash function, for large maps' and sets' indexes.
    pub(crate) hashes: RefCell<(Vec<Type>, HashSet<Type>)>,
    /// Whether each function asked about may write its result in parts.
    pub(crate) made_in_parts: RefCell<HashMap<Resolved, bool>>,
    /// Types `debug` writes with a function of their own, and those
    /// functions' names.
    pub(crate) debugged: RefCell<(Vec<Type>, HashSet<String>)>,
    /// Sort functions asked for: each one's name, signature and body.
    pub(crate) sorts: RefCell<Vec<(String, String, String)>>,
    /// Debug-build constraint checks: each one's prototype and definition.
    pub(crate) checks: RefCell<Vec<(String, String)>>,
    /// How each check function declares its parameters, by its name (see
    /// `inline_checks.rs`).
    pub(crate) check_parameters:
        RefCell<HashMap<String, Vec<crate::program::inline_checks::CheckParameter>>>,
    /// The argument check of each function whose calls may prove some of
    /// it, put in place once every call is written.
    pub(crate) proven_ranges: RefCell<Vec<crate::program::proven_ranges::ProvenCheck>>,
    /// Calls that may check those functions' `Range`s themselves, settled
    /// with them.
    pub(crate) checked_calls: RefCell<Vec<crate::program::proven_ranges::CheckedCall>>,
    /// Types whose field-constraint check has been generated.
    pub(crate) checked_types: RefCell<HashSet<Resolved>>,
    /// The capacities of the `croft_text_N` structs string fields are kept in.
    pub(crate) texts: RefCell<std::collections::BTreeSet<i64>>,
    /// Texts too long for one C string literal, each kept in an array of
    /// its own, `croft_long_text_N` for the text at `N`, in the order first
    /// asked for.
    pub(crate) long_texts: RefCell<Vec<String>>,
    /// The sizes of `croft_bytes_N` the program uses, as `texts` for strings.
    pub(crate) byte_sizes: RefCell<std::collections::BTreeSet<i64>>,
    /// Each call an adapter makes to native C, which its prototype is
    /// written from.
    pub(crate) natives: RefCell<Vec<NativeCall>>,
    /// What each function and translation gives back, with the bounds of its
    /// strings worked out from its body. One that isn't here gives back
    /// its declared type.
    pub(crate) results: RefCell<HashMap<Resolved, Type>>,
    /// Copies of constraints for strings and `Bytes` longer than their
    /// parameters, in the order first asked for, and whether each name
    /// looked at needs its copy written.
    pub(crate) constraint_copies: RefCell<(Vec<ConstraintCopy>, HashMap<String, bool>)>,
    /// How many tasks can run at once on this target: its `tasks`.
    pub(crate) task_slots: u16,
    /// How long a server's client gets, from the target's `server` table.
    pub(crate) server: croft_analysis::manifest::ServerSettings,
    /// The C for each operation that `spawn` starts, by its C name, written
    /// beside its plain function.
    pub(crate) tasks:
        RefCell<std::collections::BTreeMap<String, crate::function::task::TaskFunctions>>,
    /// Each lambda given as a value of a signature, written as a function
    /// of its own: its prototype and its C, by its C name.
    pub(crate) lifted: RefCell<std::collections::BTreeMap<String, (String, String)>>,
    /// The C function that runs the rest of a chain, for each shape of
    /// chain the program runs, by how its parameters and result are
    /// written in C: its name, prototype and code.
    pub(crate) chains: RefCell<std::collections::BTreeMap<String, (String, String, String)>>,
    /// What each closure copies, by its C name, for the struct of its named
    /// signature.
    pub(crate) closures: RefCell<crate::program::closure::Closures>,
    /// The C function each named function is called through as a value of
    /// a named signature with closures: its prototype and code.
    pub(crate) adapters: RefCell<std::collections::BTreeMap<String, (String, String)>>,
    /// The size each `let` was kept in, by where its name is written, for
    /// the editor's hover.
    pub(crate) noted_sizes: RefCell<ValueSizes>,
    /// How each type sits in memory, once worked out. Sizes are settled
    /// before anything asks, so each type's layout never changes.
    pub(crate) layouts: RefCell<HashMap<Type, Layout>>,
    /// The inferred sizes of `let`s, parameters and the longest string and
    /// `Bytes`, worked out in rounds by `settle_sizes` and read while the C
    /// is written.
    pub(crate) inferred: RefCell<Inferred>,
    /// What writing the program saw this round: every value given to each
    /// `let` and parameter that gets an inferred size, and the longest
    /// literals and joins.
    pub(crate) seen: RefCell<Seen>,
    /// The most characters and `Bytes` values a literal or a join asked for
    /// since `start_asking`, before anything cut them to the target's
    /// `max_length`.
    pub(crate) asked: Cell<(i64, i64)>,
    /// The most characters and `Bytes` values a literal or a join asked for
    /// in the round being written.
    pub(crate) longest_asked: Cell<(i64, i64)>,
    /// The most characters and `Bytes` values a literal had in the round
    /// being written.
    pub(crate) literals_asked: Cell<(i64, i64)>,
    /// Whether `settle_sizes` is writing a round, whose C is thrown away.
    pub(crate) settling: Cell<bool>,
    /// Where the size of each `let` that `set` changes comes from, by where
    /// its name is declared: its inferred size, its `Length`, or the
    /// target's default with why.
    pub(crate) let_sources: RefCell<HashMap<(u32, u32, u32), SizeSource>>,
    /// Each `let` kept in its inferred size in the final C, with the
    /// function it's in, so a stack too deep can name the largest.
    pub(crate) inferred_values: RefCell<Vec<InferredValue>>,
    /// Each value the final C keeps in static storage rather than on the
    /// stack, so `croft size` can name it.
    pub(crate) static_values: RefCell<Vec<StaticDeclared>>,
    /// Each copy of a value over `MOST_ON_STACK` the final C makes, as an
    /// error at the line that asks for it: a copy that large needs as
    /// much room again, which nothing in the source shows.
    pub(crate) large_copies: RefCell<Vec<TargetError>>,
    /// Whether writing notes each value given to a field and what each
    /// function's body gives back, for size hints.
    pub(crate) observing: Cell<bool>,
    /// What writing saw while `observing`.
    pub(crate) observed: RefCell<Observed>,
}

/// The target's defaults for values with no `Length`, set apart from
/// `croft.toml`: size hints move them to find which sizes come from them,
/// and try the `strings_length` a hint suggests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Defaults {
    /// In place of the target's `strings_length`.
    pub strings_length: Option<u32>,
    /// In place of the target's `bytes_length`.
    pub bytes_length: Option<u32>,
    /// In place of the items a list, set or map with no `Length` holds.
    pub list: Option<i64>,
}

/// A copy of a constraint written for longer strings or `Bytes`: the
/// constraint, the copy's C name, and its parameters.
pub(crate) type ConstraintCopy = (Resolved, String, Vec<(String, Type)>);

impl<'a> Generator<'a> {
    /// The rules for what the target keeps in storage that the program
    /// breaks: a saved aggregate holding a value with room past 65535,
    /// which only a target with 32-bit lengths can give. `croft check`
    /// reports them at their place; writing the C fails on the first.
    pub fn storage_rules(program: &'a Program, target: &str) -> Vec<TargetError> {
        let long = (program.manifest.as_ref())
            .and_then(|manifest| manifest.target(target))
            .is_some_and(|config| config.has_32_bit_lengths());

        if !long {
            return Vec::new();
        }

        let Ok(generator) = Generator::before_storage(program, target, Defaults::default()) else {
            return Vec::new();
        };

        generator.saved_room_error().into_iter().collect()
    }

    /// Reads the target's port bindings from `croft.toml` and finds what runs first.
    pub fn new(program: &'a Program, target: &str) -> Result<Generator<'a>, String> {
        Generator::with_defaults(program, target, Defaults::default())
    }

    /// A generator as `new` makes, with `defaults` in place of the target's.
    pub(crate) fn with_defaults(
        program: &'a Program,
        target: &str,
        defaults: Defaults,
    ) -> Result<Generator<'a>, String> {
        let mut generator = Generator::before_storage(program, target, defaults)?;

        if let Some(error) = generator.saved_room_error() {
            return Err(error.located(program));
        }

        generator.make_room_for_storage();

        Ok(generator)
    }

    /// A generator for the target, before it checks what's kept in storage
    /// and makes room for it.
    fn before_storage(
        program: &'a Program,
        target: &str,
        defaults: Defaults,
    ) -> Result<Generator<'a>, String> {
        let mut model = Model::new(program);

        let Some(manifest) = &program.manifest else {
            return Err(
                "the program has no croft.toml, so there is nothing to compile".to_string(),
            );
        };

        let target_config = manifest.find_target(target)?;

        // Constants a target sets in its `server` table.
        if program.contexts.contains_key(HTTP) {
            let server = target_config.server;

            model.set_constant(HTTP, "BODY_LENGTH", i64::from(server.body_length));
            model.set_constant(HTTP, "PATH_LENGTH", i64::from(server.path_length));
            model.set_constant(HTTP, "QUERY_LENGTH", i64::from(server.query_length));
            model.set_constant(HTTP, "HEADER_LENGTH", i64::from(server.header_length));
        }

        // The C isn't written for a target whose rules the program breaks.
        if let Some(error) = program_rules(program, target_config).first() {
            return Err(error.located(program));
        }

        let mut bindings = HashMap::new();
        let mut storages = HashMap::new();

        for (port, adapter) in &target_config.adapters {
            if let Some(repository) = find(&model, &port.name, SymbolKind::Repository) {
                if let Some(adapter) = find(&model, &adapter.name, SymbolKind::Adapter) {
                    storages.insert(repository, adapter);
                }

                continue;
            }

            let port = find(&model, &port.name, SymbolKind::Port);
            let adapter = find(&model, &adapter.name, SymbolKind::Adapter);

            if let (Some(port), Some(adapter)) = (port, adapter) {
                bindings.insert(port, adapter);
            }
        }

        let start = match (&target_config.main, program.domains.first()) {
            (Some(main), _) => find(&model, &main.name, SymbolKind::Operation),
            (None, Some(domain)) => model.lookup(&domain.name.name, &domain.name.name),
            (None, None) => None,
        };

        let start = start
            .ok_or_else(|| format!("target `{target}` has nothing to run: declare a `domain`"))?;

        if let Some(memory) = model.lookup("Std.Storage", "MemoryStorage") {
            for repository in model.all(SymbolKind::Repository) {
                storages.entry(repository).or_insert_with(|| memory.clone());
            }
        }

        let mut target_config = target_config.clone();
        target_config.strings_length =
            (defaults.strings_length).unwrap_or(target_config.strings_length);
        target_config.bytes_length = (defaults.bytes_length).unwrap_or(target_config.bytes_length);

        let default_list = defaults.list.unwrap_or(DEFAULT_LIST_CAPACITY);
        let sizes = Sizes::measure(program, &model, &target_config, default_list);

        let generator = Generator {
            program,
            model,
            facts: &program.facts,
            target: target.to_string(),
            error_short_codes: target_config.error_short_codes,
            bindings,
            storages,
            serialized: RefCell::default(),
            start,
            sizes,
            used_types: RefCell::default(),
            equalities: RefCell::default(),
            copies: RefCell::default(),
            hashes: RefCell::default(),
            made_in_parts: RefCell::default(),
            debugged: RefCell::default(),
            sorts: RefCell::default(),
            checks: RefCell::default(),
            check_parameters: RefCell::default(),
            proven_ranges: RefCell::default(),
            checked_calls: RefCell::default(),
            checked_types: RefCell::default(),
            texts: RefCell::default(),
            long_texts: RefCell::default(),
            byte_sizes: RefCell::default(),
            natives: RefCell::default(),
            results: RefCell::default(),
            constraint_copies: RefCell::default(),
            task_slots: target_config.tasks,
            server: target_config.server,
            tasks: RefCell::default(),
            lifted: RefCell::default(),
            chains: RefCell::default(),
            closures: RefCell::default(),
            adapters: RefCell::default(),
            noted_sizes: RefCell::default(),
            layouts: RefCell::default(),
            inferred: RefCell::default(),
            seen: RefCell::default(),
            asked: Cell::default(),
            longest_asked: Cell::default(),
            literals_asked: Cell::default(),
            settling: Cell::default(),
            let_sources: RefCell::default(),
            inferred_values: RefCell::default(),
            static_values: RefCell::default(),
            large_copies: RefCell::default(),
            observing: Cell::default(),
            observed: RefCell::default(),
        };

        Ok(generator)
    }

    /// The error for an aggregate kept in storage that holds a string,
    /// `Bytes`, list, map or set with room past 65535, at the aggregate's
    /// name. A save writes each length in two bytes, so a save made on one
    /// target loads on any other; only a target with 32-bit lengths can
    /// give a value that much room.
    fn saved_room_error(&self) -> Option<TargetError> {
        if !self.has_32_bit_lengths() {
            return None;
        }

        let mut aggregates: Vec<Resolved> = (self.storages.keys())
            .filter_map(|repository| self.model.repository_aggregate(repository))
            .collect();

        aggregates.sort_by(|a, b| (&a.context, &a.name).cmp(&(&b.context, &b.name)));
        aggregates.dedup();

        aggregates.into_iter().find_map(|aggregate| {
            let (path, room, holds) =
                self.past_saved_room(&Type::Named(aggregate.clone()), &aggregate.name)?;

            let most = croft_analysis::MAX_LENGTH_IN_16_BITS;

            let declared = self.program.contexts.get(&aggregate.context).and_then(|context| {
                (context.aggregates.iter()).find(|declared| declared.name.name == aggregate.name)
            });

            Some(TargetError {
                message: format!(
                    "`{path}` has room for {room} {holds}, but a saved aggregate keeps each length in two bytes, so nothing in `{}` can hold more than {most}: give it a `Length` of at most {most}",
                    aggregate.name
                ),
                span: declared.map(|declared| declared.name.span),
            })
        })
    }

    /// Makes room for a whole saved aggregate in what `Storage.load` gives
    /// back, and in every string for a file name such as `rooms12.dat`.
    fn make_room_for_storage(&mut self) {
        if self.storages.is_empty() {
            return;
        }

        let largest = self.largest_save();
        self.sizes.bytes_largest = self.sizes.bytes_largest.max(largest);
        self.sizes.string_capacity = self.sizes.string_capacity.max(12);
        self.sizes.string_largest = self.sizes.string_largest.max(12);
    }

    /// The most bytes a save of any aggregate kept in storage takes, or 0
    /// when nothing is.
    fn largest_save(&self) -> i64 {
        let saves = (self.storages.keys())
            .filter_map(|repository| self.model.repository_aggregate(repository))
            .map(|aggregate| self.saved_size(&aggregate));

        saves.max().unwrap_or(0).min(self.max_length())
    }

    /// Whether a repository is kept by the built-in `Storage` adapter named
    /// `name`, such as `FileStorage`.
    pub fn uses_storage(&self, name: &str) -> bool {
        (self.storages.values()).any(|s| s.context == "Std.Storage" && s.name == name)
    }

    /// `Bytes` with room for the largest save of an aggregate kept in
    /// storage, as `Storage.load` gives back, however many a `Bytes` with no
    /// `Length` holds. A full `Bytes` when nothing is kept.
    pub fn stored_bytes(&self) -> Type {
        match self.largest_save() {
            0 => Type::Bytes,
            largest => self.bytes_type(largest),
        }
    }
}

/// What writing functions adds to a `Generator`, saved so a round of
/// `settle_sizes` leaves no trace.
pub(crate) struct SavedState {
    serialized: (Vec<Serializer>, HashSet<Serializer>),
    used_types: (Vec<Type>, HashSet<Type>),
    equalities: (Vec<Type>, HashSet<Type>),
    copies: (Vec<Type>, HashSet<String>),
    hashes: (Vec<Type>, HashSet<Type>),
    debugged: (Vec<Type>, HashSet<String>),
    sorts: Vec<(String, String, String)>,
    checks: Vec<(String, String)>,
    checked_types: HashSet<Resolved>,
    texts: std::collections::BTreeSet<i64>,
    byte_sizes: std::collections::BTreeSet<i64>,
    natives: Vec<NativeCall>,
    constraint_copies: (Vec<ConstraintCopy>, HashMap<String, bool>),
}

impl<'a> Generator<'a> {
    /// Copies what writing functions has added so far.
    pub(crate) fn save_state(&self) -> SavedState {
        SavedState {
            serialized: self.serialized.borrow().clone(),
            used_types: self.used_types.borrow().clone(),
            equalities: self.equalities.borrow().clone(),
            copies: self.copies.borrow().clone(),
            hashes: self.hashes.borrow().clone(),
            debugged: self.debugged.borrow().clone(),
            sorts: self.sorts.borrow().clone(),
            checks: self.checks.borrow().clone(),
            checked_types: self.checked_types.borrow().clone(),
            texts: self.texts.borrow().clone(),
            byte_sizes: self.byte_sizes.borrow().clone(),
            natives: self.natives.borrow().clone(),
            constraint_copies: self.constraint_copies.borrow().clone(),
        }
    }

    /// Puts back what `save_state` copied.
    pub(crate) fn restore_state(&self, saved: &SavedState) {
        *self.serialized.borrow_mut() = saved.serialized.clone();
        *self.used_types.borrow_mut() = saved.used_types.clone();
        *self.equalities.borrow_mut() = saved.equalities.clone();
        *self.copies.borrow_mut() = saved.copies.clone();
        *self.hashes.borrow_mut() = saved.hashes.clone();
        *self.debugged.borrow_mut() = saved.debugged.clone();
        *self.sorts.borrow_mut() = saved.sorts.clone();
        *self.checks.borrow_mut() = saved.checks.clone();
        *self.checked_types.borrow_mut() = saved.checked_types.clone();
        *self.texts.borrow_mut() = saved.texts.clone();
        *self.byte_sizes.borrow_mut() = saved.byte_sizes.clone();
        *self.natives.borrow_mut() = saved.natives.clone();
        *self.constraint_copies.borrow_mut() = saved.constraint_copies.clone();
    }
}

/// Finds a declaration by name in any context; `Dungeon.PlayGame` names the context.
fn find(model: &Model, name: &str, kind: SymbolKind) -> Option<Resolved> {
    let all = model.all(kind);

    if let Some((context, rest)) = split_name(name) {
        if let Some(found) = all.iter().find(|r| r.context == context && r.name == rest) {
            return Some(found.clone());
        }
    }

    all.into_iter().find(|r| r.name == name)
}

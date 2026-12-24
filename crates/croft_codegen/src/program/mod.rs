//! Putting the program together: the runtime, a header with every type and
//! prototype, and one C file with every function.

/// Adapters and their state.
mod adapter;
/// Lists, maps and sets built up with no `Length` on their type.
pub(crate) mod built_up;
/// Channels.
mod channels;
/// Closures, and named signatures that have them.
pub(crate) mod closure;
/// Constants and adapters' starting values.
mod constant;
/// Debug-build constraint checks.
pub(crate) mod constraints;
/// Copies of large values that take only the parts in use.
pub(crate) mod copying;
/// Writing values out for `debug`.
mod debug;
pub(crate) mod entry_points;
/// Equality functions.
mod equality;
/// Functions, services and constraints.
mod functions;
/// Hash indexes for large maps and sets.
mod hashing;
/// Inferred sizes, worked out in rounds.
pub(crate) mod inference;
/// Check functions written into the one place that calls them.
pub(crate) mod inline_checks;
/// Facts about declarations that generated code needs.
mod lookup;
/// The C `main` function.
mod main;
/// The prototypes of the natives adapters call.
pub(crate) mod natives;
/// Croft's own C names kept clear of the user's.
mod own_names;
/// `Range` checks a function's callers have already made.
pub(crate) mod proven_ranges;
/// Which functions may write their result in parts.
mod results;
/// The runtime functions a program calls.
mod runtime;
/// Short codes in place of failure messages.
mod short_codes;
/// Parameters and C signatures.
mod signature;
/// Sort functions.
mod sorting;
/// The scheduler and tasks.
mod tasks;
/// Functions nothing calls, left out.
mod unused;

use std::collections::BTreeSet;

use croft_analysis::manifest::Processes;
use croft_analysis::native::{declared_functions, declared_names};
use croft_analysis::Type;

use crate::program::proven_ranges::{CHECKED, KNOWN, PROVEN};
use crate::{GeneratedFile, Generator, TargetError};

/// The runtime header, `croft.h`.
const RUNTIME_HEADER: &str = include_str!("../runtime/croft.h");

/// The line in `croft.h` that keeps every length in 16 bits, as a target
/// whose `max_length` is at most 65535 has it.
const SHORT_LENGTHS: &str = "typedef croft_u16 croft_length;";

/// What `SHORT_LENGTHS` becomes on a target whose `max_length` is past
/// 65535: lengths of 32 bits, as a `croft_int`, so a 64-bit machine doesn't
/// spend 8 bytes on each. It's signed, as a 16-bit length is in effect: C
/// works out sums and comparisons of an `unsigned short` in a signed `int`,
/// and the runtime counts on that, as in `*length < capacity - 1` when
/// `capacity` is 0. The largest `max_length`, the largest `Int`, fits.
const LONG_LENGTHS: &str = "/* 32 bits, as the target's `max_length` is past 65535: a croft_int,
   signed as a 16-bit length is once C works it out in an int. */
typedef croft_int croft_length;";
/// The runtime's C source, before unused functions are left out.
const RUNTIME_SOURCE: &str = concat!(
    include_str!("../runtime/croft_runtime.c"),
    include_str!("../runtime/decimal.c"),
    include_str!("../runtime/bytes.c"),
    include_str!("../runtime/encoding.c"),
    include_str!("../runtime/debug.c")
);
/// The runtime functions written into `program.c` rather than
/// `croft_runtime.c`: a C compiler only inlines a function whose body it can
/// see, and `croft_int_add`, `croft_decimal_multiply`, the `croft_clear`
/// before an Option in a loop or `croft_string_code_at` reading a long text
/// a character at a time is worth inlining.
/// The functions keep their names and prototypes in croft.h, so runtime
/// functions still call them, and an 8-bit build has each one once.
const INLINED_SOURCE: &str = concat!(
    include_str!("../runtime/arithmetic.c"),
    include_str!("../runtime/clear.c"),
    include_str!("../runtime/reading.c")
);

impl<'a> Generator<'a> {
    /// Every generated file: the header, the program's C file and the C
    /// for any standard adapters the target binds.
    pub fn generate(&self) -> Result<Vec<GeneratedFile>, Vec<TargetError>> {
        self.settle_sizes();

        let too_long = self.too_long_errors();

        if !too_long.is_empty() {
            return Err(too_long);
        }

        self.forget_written();
        self.find_kept_operations();

        let mut prototypes = Vec::new();
        let (defines, globals, mut init) = self.constants();
        let mut functions = self.functions(&mut prototypes);
        let mut tasks = self.tasks(&mut prototypes);
        let mut channels = self.channels(&mut prototypes);
        let mut adapters = self.adapters(&mut prototypes);
        let mut main = self.main_function();
        let error_names = self.error_names(&mut prototypes);
        let mut copies = self.constraint_copies(&mut prototypes);
        let mut lifted = self.lifted_functions(&mut prototypes);
        let mut chains = self.chain_functions(&mut prototypes);
        let mut adapters_of_values = self.adapter_functions(&mut prototypes);
        let mut equalities = self.equality_functions(&mut prototypes);
        let mut debugs = self.debug_functions(&mut prototypes);
        let mut sorts = self.sort_functions(&mut prototypes);
        let mut copy_functions = self.copy_functions(&mut prototypes);

        // A function's argument check, once every call to it is written.
        self.settle_proven_ranges(
            &mut [
                &mut init,
                &mut functions,
                &mut tasks,
                &mut channels,
                &mut adapters,
                &mut main,
                &mut copies,
                &mut lifted,
                &mut chains,
                &mut adapters_of_values,
                &mut equalities,
                &mut debugs,
                &mut sorts,
                &mut copy_functions,
            ],
            &mut prototypes,
        );

        if let Some(broken) = self.inferred_ranges_broken() {
            return Err(vec![broken]);
        }

        let mut native_errors = self.native_errors.borrow().clone();

        if !native_errors.is_empty() {
            native_errors.sort_by_key(|error| error.span.map(|s| (s.source.0, s.line, s.column)));
            native_errors.dedup();
            return Err(native_errors);
        }

        let (check_prototypes, checks) = self.check_functions();
        let standard_natives = self.standard_natives();

        let reached: String = standard_natives
            .iter()
            .map(|file| file.contents.as_str())
            .collect();

        let written = [
            &functions,
            &tasks,
            &channels,
            &adapters,
            &main,
            &copies,
            &lifted,
            &chains,
            &adapters_of_values,
            &reached,
        ];

        let indexes = self.index_functions(&written, &mut prototypes);
        let types = self.type_definitions();
        let natives = self.native_types();

        // A program with a scheduler asks for POSIX's steady clock.
        let features = match tasks.is_empty() {
            true => "",
            false => tasks::FEATURES,
        };

        let banner = format!(
            "/* Generated by Croft for target `{}`. Do not edit. */\n",
            self.target
        );

        let source = format!(
            "{globals}\n{init}{checks}{equalities}{copy_functions}{indexes}{debugs}{sorts}{functions}{lifted}{chains}{adapters_of_values}{tasks}{channels}{copies}{adapters}{error_names}{main}"
        );

        // A function nothing can call is left out, with its prototype, so
        // an operation of a bound adapter costs nothing until it's used.
        // Macros, the standard adapters' C, native C through what the
        // header gives it, and the runtime's `croft_fail` in a program with
        // tasks may call functions too, and so may C outside the program
        // call any `@extern` function.
        let header_uses = unused::uses_in_prototypes(&prototypes);
        let exported = self.extern_functions();

        let failing = match self.has_task_slots() {
            true => format!("{}{}", tasks::FAIL[1], tasks::FAIL_STOP[1]),
            false => String::new(),
        };

        let kept: [&str; 8] = [
            RUNTIME_HEADER,
            &types,
            &defines,
            &natives,
            &reached,
            &header_uses,
            &failing,
            &exported,
        ];

        let (trimmed, left_out) = unused::without_unused(&source, &kept);

        // A module's `let mut` some kept function names is set by its own
        // function, which nothing names until `croft_init` calls it.
        let started = constant::kept_starts(&source, &left_out);

        let (source, left_out) = match started.is_empty() {
            true => (trimmed, left_out),
            false => {
                let calls: String = (started.iter())
                    .map(|start| format!("{start}();\n"))
                    .collect();
                let kept: Vec<&str> = kept.iter().copied().chain([calls.as_str()]).collect();
                let (source, left_out) = unused::without_unused(&source, &kept);

                (constant::with_starts(&source, &started), left_out)
            }
        };

        let prototypes = unused::without_prototypes(&prototypes.join("\n"), &left_out);
        let check_prototypes = unused::without_prototypes(&check_prototypes, &left_out);

        // A check one place calls is written there, now that what's left out is known.
        let (source, check_prototypes) = self.inline_checks(&source, &check_prototypes);

        // A `croft_init` with nothing to set is left out, and `main` doesn't call it.
        let (source, init_left_out) = constant::without_empty_init(source);

        let init_prototype = match init_left_out {
            true => "/* Nothing to set when the program starts, but C outside it may still call `croft_init()`. */\n#define croft_init()\n",
            false => "void croft_init(void);\n",
        };

        // Native C can leave out a native the program no longer calls.
        let uses = natives::native_uses(&self.natives.borrow(), &source);

        // The user's headers program.c includes: those that declare a
        // native the program still calls.
        let called = natives::called(&self.natives.borrow(), &source);
        let user_headers = self.user_headers(&called);

        let natives = match uses.is_empty() {
            true => natives,
            false => format!(
                "{natives}/* The natives the program calls, so native C can leave out the rest with `#ifdef`. */\n{}\n",
                uses.join("\n")
            ),
        };

        let header = format!(
            "{banner}#ifndef CROFT_PROGRAM_H\n#define CROFT_PROGRAM_H\n\n#include \"croft.h\"\n\n{types}{defines}\
             {init_prototype}{prototypes}\n\n{check_prototypes}{natives}\n#endif\n"
        );

        // Text too long for one string literal is kept in arrays before it's used.
        let source = format!("{}{source}", self.long_text_arrays(&source));

        // Croft's own C names are kept clear of those the user's C declares,
        // and calls to natives get their natives' names back.
        let (header, source) =
            self.clear_of_natives(header, source, &reached, &called, &user_headers);

        let runtime_header = RUNTIME_HEADER
            .replace(
                "#ifndef CROFT_STRING_CAPACITY\n#define CROFT_STRING_CAPACITY 32\n#endif",
                &format!(
                    "#define CROFT_STRING_CAPACITY {}",
                    self.sizes.string_capacity
                ),
            )
            .replace(
                "#ifndef CROFT_BYTES_CAPACITY\n#define CROFT_BYTES_CAPACITY 64\n#endif",
                &format!("#define CROFT_BYTES_CAPACITY {}", self.sizes.bytes_capacity),
            )
            .replace(
                SHORT_LENGTHS,
                if self.has_32_bit_lengths() {
                    LONG_LENGTHS
                } else {
                    SHORT_LENGTHS
                },
            );

        let [runtime_header_file, runtime_file, header_file, source_file] =
            croft_analysis::manifest::GENERATED_FILES;

        // `croft_fail` is always kept: `CROFT_CHECK` in croft.h calls it.
        let [runtime_source, mut inlined]: [String; 2] = runtime::trim_parts(
            &[RUNTIME_SOURCE, INLINED_SOURCE],
            &runtime::with_macros(
                RUNTIME_HEADER,
                &format!("croft_fail\n{header}{source}{reached}"),
            ),
        )
        .try_into()
        .expect("a trimmed text for each part");

        if !inlined.is_empty() {
            inlined.push('\n');
        }

        // Only a program that takes a square root includes <math.h>, which
        // some 8-bit compilers don't have.
        if crate::function::mentions(&inlined, "croft_float_sqrt") {
            inlined.insert_str(0, "#include <math.h>\n\n");
        }

        // The headers that declare the natives, after program.h, which
        // they may include themselves for Croft's types.
        let native_headers = self.native_headers(&user_headers);

        // A native's string is copied with C's own `strlen` and `memcpy`.
        let strings = match ["strlen", "memcpy"]
            .iter()
            .any(|name| crate::function::mentions(&source, name))
        {
            true => "#include <string.h>\n",
            false => "",
        };

        // A check that fails inside a task ends only that task.
        let runtime_source = match self.has_task_slots() {
            true => runtime_source
                .replacen(tasks::FAIL[0], tasks::FAIL[1], 1)
                .replacen(tasks::FAIL_STOP[0], tasks::FAIL_STOP[1], 1),
            false => runtime_source,
        };

        // On a Spectrum, a program that never prints leaves z88dk's console out.
        let runtime_source = runtime::on_rom_console(runtime_source, &inlined);

        let mut files = vec![
            GeneratedFile {
                name: runtime_header_file.to_string(),
                contents: runtime_header,
            },
            GeneratedFile {
                name: runtime_file.to_string(),
                contents: runtime_source,
            },
            GeneratedFile {
                name: header_file.to_string(),
                contents: header,
            },
            GeneratedFile {
                name: source_file.to_string(),
                contents: format!(
                    "{banner}{features}{strings}#include \"{header_file}\"\n{native_headers}\n{inlined}{source}"
                ),
            },
        ];

        files.extend(standard_natives);

        if self.error_short_codes {
            let errors = short_codes::shorten(&mut files);
            files.push(errors);
        }

        files.extend(self.uses_file(&called));

        Ok(files)
    }

    /// Writes every body in the program and throws the C away, for a round
    /// of `settle_sizes` to see what each value is given.
    pub(crate) fn write_bodies(&self) {
        let mut prototypes = Vec::new();

        self.constants();
        self.functions(&mut prototypes);
        self.adapters(&mut prototypes);
        self.main_function();
        self.constraint_copies(&mut prototypes);
    }

    /// Forgets what writing the program's C noted along the way, so it can
    /// be written again from the start, now sizes are settled.
    fn forget_written(&self) {
        self.ranges_broken.borrow_mut().clear();
        self.inferred_values.borrow_mut().clear();
        self.static_values.borrow_mut().clear();
        self.large_copies.borrow_mut().clear();
        self.native_errors.borrow_mut().clear();

        // Which functions make their result in parts depends on sizes,
        // which are settled now.
        self.made_in_parts.borrow_mut().clear();
        self.proven_ranges.borrow_mut().clear();
        self.checked_calls.borrow_mut().clear();
        self.entry_points.borrow_mut().clear();
    }

    /// Works out which adapter operations some call leaves something to
    /// check, so their function is kept for it, by writing the program's
    /// functions once and throwing that C away. A call counts only when
    /// the C function it's written in is one the finished program keeps.
    /// Every call to one of those operations then calls its function (see
    /// `kept_operations`).
    fn find_kept_operations(&self) {
        let saved = self.save_state();
        let mut prototypes = Vec::new();

        self.kept_operations.borrow_mut().clear();
        self.checked_operations.borrow_mut().clear();

        let (_, globals, init) = self.constants();
        let functions = self.functions(&mut prototypes);
        let adapters = self.adapters(&mut prototypes);
        let main = self.main_function();
        self.constraint_copies(&mut prototypes);

        self.restore_state(&saved);
        self.forget_written();

        // A call renamed for the ranges it proves is to the same function.
        let mut source = [globals, init, functions, adapters, main].concat();

        for renamed in [PROVEN, KNOWN, CHECKED] {
            source = source.replace(renamed, "");
        }

        let (_, left_out) = unused::without_unused(&source, &[]);
        let checked = self.checked_operations.take();

        *self.kept_operations.borrow_mut() = (checked.into_iter())
            .filter(|(_, written_in)| !left_out.contains(written_in))
            .map(|(operation, _)| operation)
            .collect();
    }

    /// The C for standard adapters this target binds, kept in `croft_std`
    /// beside their contexts: `croft_files.c` when `Files` is bound to
    /// `StdioFiles`, and `croft_http.c` for `CurlHttp`. Each is written once,
    /// however many ports are bound to it.
    fn standard_natives(&self) -> Vec<GeneratedFile> {
        let mut adapters: Vec<&croft_std::Adapter> = (self.bindings.values())
            .filter_map(|adapter| croft_std::adapter(&adapter.context))
            .collect();

        adapters.sort_by_key(|adapter| adapter.file);
        adapters.dedup_by_key(|adapter| adapter.file);

        (adapters.into_iter())
            .flat_map(|adapter| {
                [
                    GeneratedFile {
                        name: adapter.header.to_string(),
                        contents: adapter.h.to_string(),
                    },
                    GeneratedFile {
                        name: adapter.file.to_string(),
                        contents: adapter.c.to_string(),
                    },
                ]
            })
            .collect()
    }

    /// The type of every header map in std.http: names of up to 64
    /// characters, and values of up to the target's `header_length`.
    pub(crate) fn http_headers(&self) -> Type {
        Type::map(
            self.text_type(64),
            self.text_type(i64::from(self.server.header_length)),
        )
    }

    /// `croft_uses.inc`, naming each native in `called` for the target's
    /// assembler, when the target builds assembly. A target whose `cc`
    /// Croft can't tell the assembler of gets none.
    fn uses_file(&self, called: &BTreeSet<String>) -> Option<GeneratedFile> {
        if self.program.target_c(&self.target).assembly.is_empty() {
            return None;
        }

        let manifest = self.program.manifest.as_ref()?;
        let cc = manifest
            .target(&self.target)
            .and_then(|target| target.cc.as_deref());
        let assembler = croft_analysis::manifest::assembler(cc)?;

        Some(GeneratedFile {
            name: croft_analysis::manifest::USES_FILE.to_string(),
            contents: natives::uses_file(assembler, called),
        })
    }

    /// The user's headers program.c includes, by the name each is copied
    /// to, with its text: of those Croft copies beside the C files of the
    /// adapters the target takes, in the order `target_headers` gives them,
    /// each once, the ones that declare at least one native in `called`.
    /// The rest are still copied, since the user's C may include them, but
    /// a header for another machine, one that includes `<SDL.h>` beside a
    /// Spectrum's C, would stop program.c building.
    fn user_headers(&self, called: &BTreeSet<String>) -> Vec<(String, String)> {
        let mut headers: Vec<(String, String)> = Vec::new();

        for header in self.program.target_headers(&self.target) {
            let name = header.copy_name(self.program);
            let text = std::fs::read_to_string(&header.path).unwrap_or_default();

            let declares_a_call =
                (declared_functions(&text).iter()).any(|declared| called.contains(&declared.name));

            if declares_a_call && !headers.iter().any(|(seen, _)| *seen == name) {
                headers.push((name, text));
            }
        }

        headers
    }

    /// An `#include` line for each header that declares the natives: the
    /// standard adapters' the target binds, in order of name, then the
    /// user's in `user_headers`, each once.
    fn native_headers(&self, user_headers: &[(String, String)]) -> String {
        let mut names: Vec<String> = (self.bindings.values())
            .filter_map(|adapter| croft_std::adapter(&adapter.context))
            .map(|adapter| adapter.header.to_string())
            .collect();

        names.sort();
        names.dedup();

        for (name, _) in user_headers {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }

        (names.iter())
            .map(|name| format!("#include \"{name}\"\n"))
            .collect()
    }

    /// `header` and `source`, program.h and program.c, with each of Croft's
    /// own C names that a header program.c includes also declares, or that
    /// names a native the program calls, given another (see `own_names`),
    /// and each marked call to a native given the native's name. `reached`
    /// is the standard adapters' C, `called` the natives the program calls
    /// and `user_headers` the user's headers program.c includes. A header
    /// it doesn't include renames nothing.
    fn clear_of_natives(
        &self,
        header: String,
        source: String,
        reached: &str,
        called: &BTreeSet<String>,
        user_headers: &[(String, String)],
    ) -> (String, String) {
        let mut declared: BTreeSet<String> = called.clone();

        for adapter in
            (self.bindings.values()).filter_map(|adapter| croft_std::adapter(&adapter.context))
        {
            declared.extend(declared_names(adapter.h));
        }

        for (_, text) in user_headers {
            declared.extend(declared_names(text));
        }

        let externs = self.extern_functions();
        let externs: Vec<&str> = externs.lines().collect();

        let names = own_names::own_names(
            &[&header, &source],
            &declared,
            &externs,
            &[RUNTIME_HEADER, reached],
        );

        let header = own_names::renamed(&header, &names);
        let source = own_names::renamed(&source, &names);

        *self.own_names.borrow_mut() = names;

        (header, source)
    }

    /// The C name `name` has in the finished C: the one `clear_of_natives`
    /// gave it instead, if any.
    pub(crate) fn finished_name(&self, name: String) -> String {
        self.own_names.borrow().get(&name).cloned().unwrap_or(name)
    }

    /// What program.h gives the standard adapters' C beyond the program's
    /// types: the name of std.http's header maps, and the server's settings.
    fn native_types(&self) -> String {
        let mut out = String::new();

        // std.http's natives name its header maps by this one name, since
        // their C type changes with the target's `header_length`.
        let http = self.program.contexts.contains_key("std.http");
        let headers = self.canonical(&self.http_headers());

        if http && self.used_types.borrow().1.contains(&headers) {
            let headers = self.c_type(&headers);

            out.push_str(&format!(
                "/* std.http's header maps, whose values the target's `header_length` sizes. */\ntypedef {headers} croft_http_headers;\n#ifdef CROFT_INDEX_{headers}\n#define CROFT_INDEX_croft_http_headers CROFT_INDEX_{headers}\n#endif\n"
            ));
        }

        // std.stdio_files's `list` names the list of names it fills by this
        // one name too.
        let files = (self.bindings.values()).any(|adapter| adapter.context == "std.stdio_files");
        let names = self.canonical(&self.list_type(self.text_type(32), 16));

        if files && self.used_types.borrow().1.contains(&names) {
            out.push_str(&format!(
                "/* The names std.stdio_files's `list` gives back. */\ntypedef {} croft_files_names;\n",
                self.c_type(&names)
            ));
        }

        let serves = (self.bindings.values()).any(|adapter| adapter.context == "std.socket_server");

        if serves {
            let timeouts = self.server;

            out.push_str(&format!(
                "/* The server's timeouts in milliseconds, from the target's `server` table. */\n#define CROFT_SERVER_REQUEST_TIMEOUT {}000UL\n#define CROFT_SERVER_IDLE_TIMEOUT {}000UL\n#define CROFT_SERVER_SEND_TIMEOUT {}000UL\n",
                timeouts.request, timeouts.idle, timeouts.send
            ));

            // How many processes the server runs in, 0 for one on each core.
            let processes = match self.server.processes {
                Processes::Count(1) => None,
                Processes::Count(count) => Some(count),
                Processes::Cores => Some(0),
            };

            if let Some(processes) = processes {
                out.push_str(&format!(
                    "/* How many processes the server runs in, from the target's `server` table: 0 for one on each core. */\n#define CROFT_SERVER_PROCESSES {processes}\n"
                ));
            }
        }

        out
    }
}

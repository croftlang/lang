//! The project file, `croft.toml`: the program's name, and for each target the
//! adapter that fills each port and the C files that hold its native
//! functions. The program runs its `domain`, unless a target names a service
//! to run instead with `main`.

mod layout;
mod raw;

pub use layout::{builds_for_host, compiler_layout, Layout, LayoutSource};
pub use raw::{is_fetchable_address, is_version};

use croft_syntax::ast::{File, Identifier, Path};

use crate::naming::to_snake_case;
use croft_syntax::{Diagnostic, SourceId, Span};

/// The project file's name.
pub const MANIFEST_FILE: &str = "croft.toml";

/// The files code generation writes into a target's folder for every
/// program, in this order: the runtime's header and C, then the program's.
/// A standard adapter's C, such as `croft_files.c`, is written there too
/// (`croft_std`). A native file can't take any of these names, or copying it
/// in would replace Croft's own.
pub const GENERATED_FILES: [&str; 4] = ["croft.h", "croft_runtime.c", "program.h", "program.c"];

/// The file beside the C that lists each failure message by its short
/// code, on a target with `error_short_codes = true`.
pub const ERRORS_FILE: &str = "errors.txt";

/// The target a project without a `croft.toml` is built for.
pub const DEFAULT_TARGET: &str = "desktop";

/// How many values a `Bytes` with no `Length` holds when the target doesn't
/// set `bytes_length`.
pub const DEFAULT_BYTES_LENGTH: u32 = 64;

/// How many items a list, set or map with no `Length` holds, unless a
/// `Length` on another of the same items makes room for more. No target
/// setting changes it.
pub const DEFAULT_LIST_LENGTH: u32 = 16;

/// How many tasks can run at once on a target that doesn't set `tasks`.
pub const DEFAULT_TASKS: u16 = 16;

/// How long, in seconds, a server's client gets to send a request, to start
/// the next one on an open connection, and to take an answer, and how many
/// bytes a response's body holds, when the target's `server` table doesn't
/// say.
pub const DEFAULT_SERVER_SETTINGS: ServerSettings = ServerSettings {
    request: 30,
    idle: 60,
    send: 30,
    body_length: 16384,
    path_length: 1024,
    query_length: 1024,
    header_length: 256,
    processes: Processes::Count(1),
};

/// How many processes a server runs in: a number, or one on each core.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Processes {
    /// `processes = 8`.
    Count(u16),
    /// `processes = "cores"`: one on each core the machine has.
    Cores,
}

/// A target's `[target.<name>.server]` table: how long, in seconds, a
/// client gets before `Std.Http`'s server gives up on it, how many bytes a
/// response's body and characters a request's path and query hold, and how
/// many processes it runs in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ServerSettings {
    /// `request_timeout`: to send a whole request.
    pub request: u16,
    /// `idle_timeout`: to start the next request on an open connection.
    pub idle: u16,
    /// `send_timeout`: to take an answer.
    pub send: u16,
    /// `body_length`: the most bytes a `Response`'s body holds, the value
    /// of `Std.Http`'s `BODY_LENGTH`.
    pub body_length: u16,
    /// `path_length`: the most characters a `Request`'s path holds, the
    /// value of `Std.Http`'s `PATH_LENGTH`.
    pub path_length: u16,
    /// `query_length`: the most characters a `Request`'s query holds, the
    /// value of `Std.Http`'s `QUERY_LENGTH`.
    pub query_length: u16,
    /// `header_length`: the most characters a header's value holds in any
    /// of `Std.Http`'s header maps, the value of `Std.Http`'s
    /// `HEADER_LENGTH`.
    pub header_length: u16,
    /// `processes`: how many processes the server runs in.
    pub processes: Processes,
}

/// How many characters a string with no `Length` holds when the target
/// doesn't set `strings_length`.
pub const DEFAULT_STRINGS_LENGTH: u32 = 32;

/// The most a length kept in 16 bits counts. A target whose `max_length` is
/// no more keeps every length in the C in 16 bits, and one whose
/// `max_length` is more keeps them in 32. It's also the most a value in a
/// save holds, since a save writes each length in two bytes.
pub const MAX_LENGTH_IN_16_BITS: u32 = 65_535;

/// The largest `max_length` a target can have: the largest `Int`, so a
/// value's `length()` always fits one.
pub const LARGEST_MAX_LENGTH: u32 = i32::MAX as u32;

/// The bytes the stack may take when the target doesn't set `stack`: 1 MiB,
/// the main thread's stack on Windows, the smallest of the desktops. Linux
/// and macOS give 8 MiB, so a program that fits here fits there too.
pub const DEFAULT_STACK: u32 = 1 << 20;

/// Where the names of the default project file are said to be written. It is
/// no file's id: project files count up from 0 and standard contexts count
/// down from the top, so errors about the default can be told apart.
pub const DEFAULT_MANIFEST_SOURCE: SourceId = SourceId(u32::MAX / 2);

/// The project file: the program's name and version, and its targets.
#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: Identifier,
    pub version: Option<String>,
    /// The file holding the program's `domain`, from `[package]`'s
    /// `domain`, as a path from the project folder. With one, the program is
    /// that file and the files declaring the contexts its domain lists; with
    /// none, it's every source file in the folder.
    pub domain: Option<Identifier>,
    /// The packages the program uses, from `[dependencies]`.
    pub dependencies: Vec<Dependency>,
    /// The C each adapter needs, from its `[adapter.<name>]` table, built
    /// and linked only on targets that bind the adapter.
    pub adapters: Vec<AdapterFiles>,
    pub targets: Vec<TargetConfig>,
    /// The `[adapter.<name>]` tables of the packages the program uses, so a
    /// target that binds one of their adapters can be checked against its
    /// machines. `parse` leaves it empty, and whoever reads the packages
    /// fills it in.
    pub package_adapters: Vec<PackageAdapters>,
}

/// A package's `[adapter.<name>]` tables, with the prefix its contexts are
/// imported by.
#[derive(Debug, Clone)]
pub struct PackageAdapters {
    /// The package's prefix, such as `Money`.
    pub prefix: String,
    /// The tables in its croft.toml.
    pub adapters: Vec<AdapterFiles>,
}

/// An `[adapter.<name>]` table: the C files that hold an adapter's native
/// functions, and the C libraries they call. A target builds and links
/// them only when it binds the adapter, so a desktop build can link libpq
/// while a Spectrum build of the same program never sees it. A package's
/// tables travel with it to the programs that use it.
#[derive(Debug, Clone)]
pub struct AdapterFiles {
    /// The adapter's name.
    pub name: Identifier,
    /// Its C files, inside the project folder.
    pub native: Vec<Identifier>,
    /// The C libraries those call, by the name the linker uses.
    pub libraries: Vec<Identifier>,
    /// The C it needs on one machine only, from each
    /// `[adapter.<name>.<machine>]` table. A target that binds the adapter
    /// builds the adapter's own files and those of the machine it's for.
    pub machines: Vec<MachineFiles>,
}

impl AdapterFiles {
    /// The table for `machine`, if the adapter has one.
    pub fn machine(&self, machine: &str) -> Option<&MachineFiles> {
        (self.machines.iter()).find(|table| table.name.name == machine)
    }
}

/// An `[adapter.<name>.<machine>]` table: the C an adapter needs on one
/// machine, added to the C in the adapter's own table.
#[derive(Debug, Clone)]
pub struct MachineFiles {
    /// The machine's name, such as `spectrum`.
    pub name: Identifier,
    /// Its C files, inside the project folder.
    pub native: Vec<Identifier>,
    /// The C libraries those call, by the name the linker uses.
    pub libraries: Vec<Identifier>,
}

/// A package the program uses, from `[dependencies]`: `money = { path =
/// "../money" }`.
#[derive(Debug, Clone)]
pub struct Dependency {
    /// Its name, which must be the one its own `croft.toml` gives it.
    pub name: Identifier,
    /// Where it comes from.
    pub source: PackageSource,
}

/// Where a package comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum PackageSource {
    /// `path`: a folder on this machine, from the project folder.
    Path(Identifier),
    /// `git` and `version`: fetched from a repository, at the tag `v` and
    /// the version, such as `v0.1.0`.
    Git {
        address: Identifier,
        version: Identifier,
    },
}

/// The name a package's contexts are imported by: its name in PascalCase,
/// so `Money` for `money` and `MyMoney` for `my-money` or `my_money`.
/// `None` for a name that doesn't start with a letter or holds anything but
/// ASCII letters, digits, `_` and `-`, since the prefix must be a name.
pub fn package_prefix(name: &str) -> Option<String> {
    let starts_with_letter = name.starts_with(|c: char| c.is_ascii_alphabetic());
    let plain = (name.chars()).all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));

    if !starts_with_letter || !plain {
        return None;
    }

    let words = name.split(['_', '-']).filter(|word| !word.is_empty());

    let prefix = words
        .map(|word| {
            let mut letters = word.chars();
            let first = letters.next().map(|c| c.to_ascii_uppercase());

            first.into_iter().chain(letters).collect::<String>()
        })
        .collect();

    Some(prefix)
}

/// One `[target.<name>]` table.
#[derive(Debug, Clone)]
pub struct TargetConfig {
    pub name: Identifier,
    /// A service to run instead of the domain on this target, such as a test entry point.
    pub main: Option<Identifier>,
    /// C files, relative to the project folder, holding the native functions.
    pub native: Vec<Identifier>,
    /// The C libraries the program is linked with on this target, by the
    /// name the linker uses, such as `pq` for libpq.
    pub libraries: Vec<Identifier>,
    /// Folders the C compiler looks in for the libraries' headers. When
    /// this or `library_folders` is set, pkg-config isn't asked.
    pub include_folders: Vec<Identifier>,
    /// Folders the linker looks in for the libraries themselves.
    pub library_folders: Vec<Identifier>,
    /// Each port, and the adapter that fills it on this target.
    pub adapters: Vec<(Identifier, Identifier)>,
    /// The machine the target builds for, such as `spectrum`, from
    /// `machine`. An adapter with C for several machines gives the target
    /// the C for this one.
    pub machine: Option<Identifier>,
    /// Whether the program may call `debug` and `debug_stop`. On unless the
    /// target sets `debug = false`, so a release can't be built with one left in.
    pub debug: bool,
    /// Whether a failed check prints a short code, such as `E12 Screen.fill`,
    /// in place of its whole message, with every message listed by its code
    /// in `errors.txt` beside the C. Off unless the target sets
    /// `error_short_codes = true`.
    pub error_short_codes: bool,
    /// How many values a `Bytes` with no `Length` of its own holds on this
    /// target: `bytes_length`, or `DEFAULT_BYTES_LENGTH`.
    pub bytes_length: u32,
    /// How many characters a string with no `Length` of its own holds on
    /// this target: `strings_length`, or `DEFAULT_STRINGS_LENGTH`.
    pub strings_length: u32,
    /// The most a string, `Bytes`, list, map or set holds on this target:
    /// `max_length`, or what its compiler can hold (`Layout::max_length`).
    /// Past `MAX_LENGTH_IN_16_BITS`, the C keeps every length in 32 bits.
    pub max_length: u32,
    /// How many tasks `spawn` can have running at once on this target: its
    /// task slots, `tasks`, or `DEFAULT_TASKS`.
    pub tasks: u16,
    /// How long a server's client gets, and how many bytes a response's
    /// body holds, from the target's `server` table.
    pub server: ServerSettings,
    /// The bytes a pointer takes on this target, for `croft size` and
    /// hover sizes: `pointer_size`, or what its compiler uses
    /// (`compiler_layout`).
    pub pointer_size: u8,
    /// The most bytes a value is aligned to on this target: a value starts
    /// at a multiple of its own size or this, whichever is less.
    /// `alignment`, or what its compiler uses.
    pub alignment: u8,
    /// The least bytes a struct is aligned to on this target, even when its
    /// fields need less: 2 on the 68000. `struct_alignment`, or what its
    /// compiler uses.
    pub struct_alignment: u8,
    /// Where the three sizes above come from, for `croft size` to say.
    pub layout_source: LayoutSource,
    /// The bytes of memory the program has to fit in on this target, for
    /// `croft size`: `memory`, if the target sets it.
    pub memory: Option<u32>,
    /// The bytes the program's stack may take on this target: `stack`, if
    /// the target sets it. `croft check`, `croft compile`, `croft run` and
    /// `croft size` fail when the deepest stack they work out is over it,
    /// or over `DEFAULT_STACK` when it's left out (`stack_limit`).
    pub stack: Option<u32>,
    /// The command that builds C for this target, such as
    /// `m68k-atari-mint-gcc` or `zcc +zx -compiler=sdcc`, for `croft size`
    /// to measure the program's code: `cc`, if the target sets it.
    pub cc: Option<String>,
    /// What the C compiler makes the program's code good at on this
    /// target: `optimise`, if the target sets it. Left out, the C is built
    /// as it always was.
    pub optimise: Option<Optimise>,
    /// The exported constants the target gives values of its own, from
    /// `[target.<name>.constants]`, in the order they're written.
    pub constants: Vec<ConstantSetting>,
}

/// One line of a target's `[target.<name>.constants]` table, such as
/// `"Air.Screen.COLUMNS" = 32`: an exported constant and the value it has
/// on that target.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstantSetting {
    /// The constant as written: `MY_CONSTANT` for one of the program's own,
    /// or with its context in front, `Story.MY_CONSTANT` or
    /// `Air.Screen.COLUMNS`.
    pub name: Identifier,
    /// Its value on the target.
    pub value: SettingValue,
    /// Where the value is written.
    pub value_span: Span,
}

/// A value croft.toml can give a constant: a whole number, `true` or
/// `false`, or text.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    Int(i64),
    Bool(bool),
    Text(String),
}

impl SettingValue {
    /// The value as Croft writes it, for messages and the editor: `32`,
    /// `true` or `"wide"`.
    pub fn written(&self) -> String {
        match self {
            SettingValue::Int(number) => number.to_string(),
            SettingValue::Bool(value) => value.to_string(),
            SettingValue::Text(text) => format!("{text:?}"),
        }
    }
}

/// What a target's `optimise` asks the C compiler to make the code good
/// at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Optimise {
    /// `"speed"`: faster code, for programs that do heavy work.
    Speed,
    /// `"size"`: smaller code, for machines with little memory.
    Size,
}

impl Manifest {
    /// Reads `croft.toml`, reporting the first error and where it is.
    pub fn parse(text: &str, source: SourceId) -> Result<Manifest, Diagnostic> {
        raw::parse(text, source)
    }

    /// The target named `target`, or the only one when there's just one.
    /// Fails when there are several and none is named, listing them, or when
    /// there are none, saying what to add.
    pub fn choose_target(&self, target: Option<String>) -> Result<String, String> {
        if let Some(target) = target {
            return Ok(target);
        }

        let targets: Vec<&str> = self.targets.iter().map(|t| t.name.name.as_str()).collect();

        let is_default = self.name.span.source == DEFAULT_MANIFEST_SOURCE;

        match targets[..] {
            [only] => Ok(only.to_string()),
            [] if is_default => Err(
                "there is nothing to run: declare a `domain`, or add a croft.toml whose target names a service with `main`"
                    .to_string(),
            ),
            [] => Err("croft.toml has no targets: add one, such as `[target.desktop]`".to_string()),
            _ => Err(format!(
                "choose a target with `--target`; croft.toml has: {}",
                targets.join(", ")
            )),
        }
    }

    /// The target named `name`, if the file has one.
    pub fn target(&self, name: &str) -> Option<&TargetConfig> {
        self.targets.iter().find(|target| target.name.name == name)
    }

    /// The target named `name`. When there's none, this fails listing the
    /// targets there are, as `croft compile --target` and `croft check
    /// --target` say it.
    pub fn find_target(&self, name: &str) -> Result<&TargetConfig, String> {
        if let Some(target) = self.target(name) {
            return Ok(target);
        }

        let names: Vec<String> = (self.targets.iter())
            .map(|target| format!("`{}`", target.name.name))
            .collect();

        Err(format!(
            "croft.toml has no target `{name}`; it has {}",
            names.join(", ")
        ))
    }

    /// What a project without a `croft.toml` is given: one `desktop` target
    /// that runs the domain, with no adapters, named after the
    /// domain in snake_case. Without a domain there is nothing to run, so it
    /// has no targets and is named `fallback`; the project can still be checked.
    pub fn default_for(files: &[File], fallback: &str) -> Manifest {
        let named = |name: &str| Identifier {
            name: name.to_string(),
            span: Span {
                source: DEFAULT_MANIFEST_SOURCE,
                line: 1,
                column: 1,
            },
        };

        let Some(domain) = files.iter().flat_map(|file| &file.domains).next() else {
            return Manifest {
                name: named(fallback),
                version: Some("0.1.0".to_string()),
                domain: None,
                dependencies: Vec::new(),
                adapters: Vec::new(),
                targets: Vec::new(),
                package_adapters: Vec::new(),
            };
        };

        // Built with the default compiler, `cc`, so laid out as this machine.
        let host = Layout::host();

        Manifest {
            name: named(&to_snake_case(&domain.name.name)),
            version: Some("0.1.0".to_string()),
            domain: None,
            dependencies: Vec::new(),
            adapters: Vec::new(),
            targets: vec![TargetConfig {
                name: named(DEFAULT_TARGET),
                main: None,
                native: Vec::new(),
                libraries: Vec::new(),
                include_folders: Vec::new(),
                library_folders: Vec::new(),
                adapters: Vec::new(),
                machine: None,
                debug: true,
                error_short_codes: false,
                bytes_length: DEFAULT_BYTES_LENGTH,
                strings_length: DEFAULT_STRINGS_LENGTH,
                max_length: host.max_length(),
                tasks: DEFAULT_TASKS,
                server: DEFAULT_SERVER_SETTINGS,
                pointer_size: host.pointer_size,
                alignment: host.alignment,
                struct_alignment: host.struct_alignment,
                layout_source: LayoutSource {
                    compiler: None,
                    known: true,
                    written: Vec::new(),
                },
                memory: None,
                stack: None,
                cc: None,
                optimise: None,
                constants: Vec::new(),
            }],
            package_adapters: Vec::new(),
        }
    }
}

impl TargetConfig {
    /// The bytes the program's stack may take on this target: its `stack`,
    /// or `DEFAULT_STACK` when it has none.
    pub fn stack_limit(&self) -> u32 {
        self.stack.unwrap_or(DEFAULT_STACK)
    }

    /// Whether the C keeps every length in 32 bits on this target, because
    /// its `max_length` is more than 16 bits count.
    pub fn has_32_bit_lengths(&self) -> bool {
        self.max_length > MAX_LENGTH_IN_16_BITS
    }
}

/// A name from `croft.toml` as a path: `Dungeon.Screen` has two segments.
pub fn to_path(name: &Identifier) -> Path {
    let segments = name.name.split('.').map(|segment| Identifier {
        name: segment.to_string(),
        span: name.span,
    });

    Path {
        segments: segments.collect(),
    }
}

/// The line and column of a byte offset into the file.
fn span_at(text: &str, offset: usize, source: SourceId) -> Span {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() as u32 + 1;

    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |rest| rest.chars().count()) as u32
        + 1;

    Span {
        source,
        line,
        column,
    }
}

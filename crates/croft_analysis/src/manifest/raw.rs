//! Reading `croft.toml` with the `toml` crate, keeping where each name was written.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use croft_syntax::ast::Identifier;
use croft_syntax::{Diagnostic, SourceId};
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use toml::Spanned;

use super::{
    compiler_layout, package_prefix, span_at, AdapterFiles, AdapterLine, AdapterList,
    ConstantSetting, Dependency, Layout, LayoutSource, MachineFiles, Manifest, Optimise,
    PackageSource, Processes, ServerSettings, SettingValue, TargetConfig, DEFAULT_SERVER_SETTINGS,
    DEFAULT_TASKS, GENERATED_FILES, LARGEST_MAX_LENGTH, MAX_LENGTH_IN_16_BITS,
};

/// `croft.toml` as written, before it is turned into a `Manifest`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    package: RawPackage,
    #[serde(default)]
    dependencies: BTreeMap<Spanned<String>, Spanned<RawDependency>>,
    #[serde(default)]
    adapter: BTreeMap<Spanned<String>, RawAdapter>,
    #[serde(default)]
    target: BTreeMap<Spanned<String>, RawTarget>,
}

/// One `[adapter.<name>]` table, as written: the C the adapter needs on
/// every machine, and a table for each machine that needs more.
#[derive(Default)]
struct RawAdapter {
    native: Vec<Spanned<String>>,
    libraries: Vec<Spanned<String>>,
    machines: BTreeMap<Spanned<String>, RawMachine>,
}

/// One `[adapter.<name>.<machine>]` table, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMachine {
    #[serde(default)]
    native: Vec<Spanned<String>>,
    #[serde(default)]
    libraries: Vec<Spanned<String>>,
}

impl<'de> Deserialize<'de> for RawAdapter {
    /// Reads `native` and `libraries`, and takes every other key as the
    /// name of a machine with a table of its own.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<RawAdapter, D::Error> {
        deserializer.deserialize_map(AdapterVisitor)
    }
}

/// Reads an `[adapter.<name>]` table for `RawAdapter`.
struct AdapterVisitor;

impl<'de> Visitor<'de> for AdapterVisitor {
    type Value = RawAdapter;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an adapter's table")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<RawAdapter, A::Error> {
        let mut adapter = RawAdapter::default();

        while let Some(key) = map.next_key::<Spanned<String>>()? {
            match key.get_ref().as_str() {
                "native" => adapter.native = map.next_value()?,
                "libraries" => adapter.libraries = map.next_value()?,
                _ => {
                    let MachineTable(machine) = map.next_value()?;
                    adapter.machines.insert(key, machine);
                }
            }
        }

        Ok(adapter)
    }
}

/// A machine's table, read so that a key that isn't one, such as a
/// misspelt `native`, says what was expected there.
struct MachineTable(RawMachine);

impl<'de> Deserialize<'de> for MachineTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<MachineTable, D::Error> {
        deserializer.deserialize_map(MachineVisitor)
    }
}

/// Reads an `[adapter.<name>.<machine>]` table for `MachineTable`.
struct MachineVisitor;

impl<'de> Visitor<'de> for MachineVisitor {
    type Value = MachineTable;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(
            "`native`, `libraries`, or a machine's table such as `[adapter.native_screen.spectrum]`",
        )
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<MachineTable, A::Error> {
        RawMachine::deserialize(MapAccessDeserializer::new(map)).map(MachineTable)
    }
}

/// One package in `[dependencies]`, as written: a local folder's `path`, or
/// a `git` address with the `version` to fetch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDependency {
    path: Option<Spanned<String>>,
    /// The address of the repository the package is fetched from.
    git: Option<Spanned<String>>,
    /// The version to fetch from `git`, such as `"0.1.0"`, tagged `v0.1.0`
    /// there.
    version: Option<Spanned<String>>,
}

/// The `[package]` table.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPackage {
    name: Spanned<String>,
    version: Option<String>,
    /// Kept only to say that `domain` was removed.
    domain: Option<Spanned<String>>,
}

/// One `[target.<name>]` table, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    main: Option<Spanned<String>>,
    #[serde(default)]
    native: Vec<Spanned<String>>,
    #[serde(default)]
    libraries: Vec<Spanned<String>>,
    #[serde(default)]
    include_folders: Vec<Spanned<String>>,
    #[serde(default)]
    library_folders: Vec<Spanned<String>>,
    /// The table that names the adapter filling each port, which is read
    /// again with `toml_edit` to keep where each line is written, or the
    /// old `adapters = [...]` list, kept only to say what replaced it.
    adapters: Option<Spanned<toml::Value>>,
    machine: Option<Spanned<String>>,
    /// The old `checks` setting, kept only to say it has been removed.
    checks: Option<Spanned<toml::Value>>,
    debug: Option<bool>,
    error_short_codes: Option<bool>,
    /// The old `bytes_length` setting, kept only to say it has been removed.
    bytes_length: Option<Spanned<toml::Value>>,
    /// The old `strings_length` setting, kept only to say it has been removed.
    strings_length: Option<Spanned<toml::Value>>,
    max_length: Option<Spanned<i64>>,
    tasks: Option<Spanned<i64>>,
    server: Option<RawServer>,
    pointer_size: Option<Spanned<i64>>,
    alignment: Option<Spanned<i64>>,
    struct_alignment: Option<Spanned<i64>>,
    memory: Option<Spanned<i64>>,
    stack: Option<Spanned<i64>>,
    cc: Option<Spanned<String>>,
    optimise: Option<Spanned<toml::Value>>,
    #[serde(default)]
    constants: BTreeMap<Spanned<String>, Spanned<toml::Value>>,
}

/// One `[target.<name>.server]` table, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawServer {
    request_timeout: Option<Spanned<i64>>,
    idle_timeout: Option<Spanned<i64>>,
    send_timeout: Option<Spanned<i64>>,
    body_length: Option<Spanned<i64>>,
    path_length: Option<Spanned<i64>>,
    query_length: Option<Spanned<i64>>,
    header_length: Option<Spanned<i64>>,
    processes: Option<Spanned<toml::Value>>,
}

/// Reads `croft.toml` into a `Manifest`, keeping where each name was written.
pub fn parse(text: &str, source: SourceId) -> Result<Manifest, Diagnostic> {
    let raw: RawManifest = toml::from_str(text).map_err(|error| {
        let span = span_at(text, error.span().map_or(0, |range| range.start), source);
        Diagnostic::new(error.message().trim().to_string(), span)
    })?;

    let name = |value: &Spanned<String>| {
        // A string's span starts at its opening quote; point at the text inside.
        let offset = value.span().start;

        let inside = if text[offset..].starts_with('"') {
            offset + 1
        } else {
            offset
        };

        Identifier {
            name: value.get_ref().clone(),
            span: span_at(text, inside, source),
        }
    };

    // A folder can be anywhere on the machine, so only an empty one is wrong.
    let folders = |written: &[Spanned<String>], setting: &str| {
        let folders: Vec<Identifier> = written.iter().map(name).collect();

        match folders.iter().find(|folder| folder.name.trim().is_empty()) {
            Some(empty) => Err(Diagnostic::new(
                format!("`{setting}` has an empty folder: name one, such as `\"/opt/homebrew/opt/libpq/lib\"`"),
                empty.span,
            )),
            None => Ok(folders),
        }
    };

    let mut targets = Vec::new();

    // The adapters tables are read from the document as written, which
    // keeps where each line's key and value are.
    let document = toml_edit::ImDocument::parse(text).ok();

    for (target_name, target) in &raw.target {
        let target_name = name(target_name);

        if !is_plain_name(&target_name.name) {
            return Err(name_error(&target_name, TARGET_NAME));
        }

        let native: Vec<Identifier> = target.native.iter().map(name).collect();

        if let Some(file) = native.iter().find(|file| !is_plain_file(&file.name)) {
            return Err(Diagnostic::new(
                format!("native file `{}` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.c`", file.name),
                file.span,
            ));
        }

        let replacing = native
            .iter()
            .find_map(|file| generated_file(&file.name).map(|generated| (file, generated)));

        if let Some((file, generated)) = replacing {
            return Err(Diagnostic::new(
                format!(
                    "native file `{}` would replace Croft's own `{generated}` in `target/croft/{}`: rename it",
                    file.name, target_name.name
                ),
                file.span,
            ));
        }

        if let Some((first, second)) = same_file_name(&native) {
            return Err(Diagnostic::new(
                format!(
                    "native files `{}` and `{}` would overwrite each other in `target/croft/{}`: rename one",
                    first.name, second.name, target_name.name
                ),
                second.span,
            ));
        }

        let libraries: Vec<Identifier> = target.libraries.iter().map(name).collect();

        if let Some(library) = libraries
            .iter()
            .find(|library| !is_plain_library(&library.name))
        {
            return Err(library_error(library));
        }

        let machine = target.machine.as_ref().map(name);

        if let Some(machine) = machine.as_ref().filter(|m| !is_plain_name(&m.name)) {
            return Err(name_error(machine, MACHINE_NAME));
        }

        let include_folders = folders(&target.include_folders, "include_folders")?;
        let library_folders = folders(&target.library_folders, "library_folders")?;

        if let Some(checks) = &target.checks {
            return Err(removed_checks(text, source, &target_name, checks));
        }

        let lengths = [
            ("strings_length", "String", &target.strings_length),
            ("bytes_length", "Bytes", &target.bytes_length),
        ];

        for (setting, kind, written) in lengths {
            if let Some(written) = written {
                return Err(removed_length(
                    text,
                    source,
                    &target_name,
                    setting,
                    kind,
                    written,
                ));
            }
        }

        let cc = compiler(text, source, target.cc.as_ref())?;
        let optimise = optimise(text, source, &target_name, target.optimise.as_ref())?;
        let (layout_of_target, layout_source) = target_layout(text, source, target, cc.as_deref())?;
        let max_length = max_length(text, source, target.max_length.as_ref(), cc.as_deref())?;
        let constants = constant_settings(text, source, &target_name, &target.constants)?;

        let (adapters, adapter_list) = adapter_table(
            text,
            source,
            &target_name,
            target.adapters.as_ref(),
            document.as_ref(),
        )?;

        targets.push(TargetConfig {
            name: target_name,
            main: target.main.as_ref().map(name),
            native,
            libraries,
            include_folders,
            library_folders,
            adapters,
            adapter_list,
            machine,
            debug: target.debug.unwrap_or(true),
            error_short_codes: target.error_short_codes.unwrap_or(false),
            max_length,
            tasks: count(text, source, target.tasks.as_ref(), TASKS)?,
            server: server_settings(text, source, target.server.as_ref())?,
            pointer_size: layout_of_target.pointer_size,
            alignment: layout_of_target.alignment,
            struct_alignment: layout_of_target.struct_alignment,
            layout_source,
            memory: bytes(text, source, target.memory.as_ref(), MEMORY)?,
            stack: bytes(text, source, target.stack.as_ref(), STACK)?,
            cc,
            optimise,
            constants,
        });
    }

    let package_name = name(&raw.package.name);

    if !is_plain_name(&package_name.name) {
        return Err(name_error(&package_name, PACKAGE_NAME));
    }

    // The domain the program once started at has gone, and a target's
    // `main` starts it now.
    if let Some(domain) = &raw.package.domain {
        let domain = name(domain);

        return Err(Diagnostic::new(
            "`domain` was removed from croft.toml: a program starts at the `main` under each target, such as `main = \"Snake.Play.play\"` under `[target.desktop]`",
            domain.span,
        ));
    }

    let mut dependencies = Vec::new();

    for (key, dependency) in &raw.dependencies {
        dependencies.push(read_dependency(text, source, name(key), dependency)?);
    }

    let mut adapters = Vec::new();

    for (adapter_name, adapter) in &raw.adapter {
        let native: Vec<Identifier> = adapter.native.iter().map(name).collect();
        let libraries: Vec<Identifier> = adapter.libraries.iter().map(name).collect();

        check_adapter_files(&native, &libraries)?;

        let mut machines = Vec::new();

        for (machine_name, machine) in &adapter.machines {
            let machine_name = name(machine_name);

            if !is_plain_name(&machine_name.name) {
                return Err(name_error(&machine_name, MACHINE_NAME));
            }

            let native: Vec<Identifier> = machine.native.iter().map(name).collect();
            let libraries: Vec<Identifier> = machine.libraries.iter().map(name).collect();

            check_adapter_files(&native, &libraries)?;

            machines.push(MachineFiles {
                name: machine_name,
                native,
                libraries,
            });
        }

        adapters.push(AdapterFiles {
            name: name(adapter_name),
            native,
            libraries,
            machines,
        });
    }

    Ok(Manifest {
        name: package_name,
        version: raw.package.version,
        dependencies,
        adapters,
        targets,
        package_adapters: Vec::new(),
    })
}

/// The C files and libraries of an `[adapter.<name>]` table, or of one of
/// its machines: each file has a plain name and is inside the project,
/// and each library has a plain name.
fn check_adapter_files(native: &[Identifier], libraries: &[Identifier]) -> Result<(), Diagnostic> {
    if let Some(file) = native.iter().find(|file| !is_plain_file(&file.name)) {
        return Err(Diagnostic::new(
            format!("native file `{}` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.c`", file.name),
            file.span,
        ));
    }

    if let Some(outside) = native.iter().find(|file| !is_inside(&file.name)) {
        let message = format!(
            "native file `{}` isn't inside the project: an adapter's C files must be, so they go wherever the project does",
            outside.name
        );

        return Err(Diagnostic::new(message, outside.span));
    }

    if let Some(library) = libraries
        .iter()
        .find(|library| !is_plain_library(&library.name))
    {
        return Err(library_error(library));
    }

    Ok(())
}

/// One package from `[dependencies]`: its name, which must be one a prefix
/// can be made from, and the folder it's in. Packages can only be found by
/// `path` for now, so `git` and `version` are reported.
fn read_dependency(
    text: &str,
    source: SourceId,
    name: Identifier,
    dependency: &Spanned<RawDependency>,
) -> Result<Dependency, Diagnostic> {
    if package_prefix(&name.name).is_none() {
        let message = format!(
            "`{}` can't be imported as a package: a package's name starts with a letter, and is made of ASCII letters, digits, `_` and `-`, such as `money`",
            name.name
        );

        return Err(Diagnostic::new(message, name.span));
    }

    let written = dependency.get_ref();
    let at = |value: &Spanned<String>| span_at(text, value.span().start + 1, source);
    let spelled = |value: &Spanned<String>| Identifier {
        name: value.get_ref().clone(),
        span: at(value),
    };

    let origin = match (&written.path, &written.git, &written.version) {
        (Some(path), None, None) => {
            if path.get_ref().trim().is_empty() {
                let message = format!("package `{}` has an empty `path`", name.name);

                return Err(Diagnostic::new(message, at(path)));
            }

            PackageSource::Path(spelled(path))
        }
        (None, Some(git), Some(version)) => {
            if !is_fetchable_address(git.get_ref()) {
                let message = format!(
                    "package `{}` has the `git` address `{}`, but Croft only fetches from `https://` and `ssh://` addresses, or ones such as `git@github.com:croftlang/money.git`",
                    name.name,
                    git.get_ref()
                );

                return Err(Diagnostic::new(message, at(git)));
            }

            if !is_version(version.get_ref()) {
                let message = format!(
                    "package `{}` has the `version` `{}`, but a version is three whole numbers, such as `\"0.1.0\"`",
                    name.name,
                    version.get_ref()
                );

                return Err(Diagnostic::new(message, at(version)));
            }

            PackageSource::Git {
                address: spelled(git),
                version: spelled(version),
            }
        }
        (None, Some(_), None) => {
            let message = format!(
                "package `{}` needs the `version` to fetch with its `git` address, such as `version = \"0.1.0\"`",
                name.name
            );

            return Err(Diagnostic::new(message, name.span));
        }
        (Some(path), Some(_), _) | (Some(path), _, Some(_)) => {
            let message = format!(
                "package `{}` has both a `path` and a `git` address: give it one, a `path` for a folder on this machine or `git` and `version` to fetch it",
                name.name
            );

            return Err(Diagnostic::new(message, at(path)));
        }
        _ => {
            let message = format!(
                "package `{}` needs the `path` of the folder that holds it, such as `{} = {{ path = \"../{}\" }}`, or a `git` address and `version` to fetch it",
                name.name, name.name, name.name
            );

            return Err(Diagnostic::new(message, name.span));
        }
    };

    Ok(Dependency {
        name,
        source: origin,
    })
}

/// Whether `address` is one Croft fetches packages from: `https://` or
/// `ssh://`, or `user@host:path` as ssh writes it. Git also takes addresses
/// that run commands, so nothing else is, and neither is anything with a
/// space or a host starting with `-`, which git could read as an option.
pub fn is_fetchable_address(address: &str) -> bool {
    if address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }

    let host = match address.split_once("://") {
        Some(("https" | "ssh", rest)) => rest,
        // Only for Croft's own tests, which fetch from folders.
        Some(("file", rest)) if std::env::var_os("CROFT_ALLOW_FILE_PACKAGES").is_some() => {
            return !rest.is_empty();
        }
        Some(_) => return false,
        None => match address.split_once(':') {
            Some((user_host, _)) if user_host.contains('@') && !user_host.contains('/') => {
                user_host
            }
            _ => return false,
        },
    };

    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);

    !host.is_empty() && !host.starts_with('-')
}

/// Whether `version` is three whole numbers with dots between, `0.1.0`.
pub fn is_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();

    parts.len() == 3
        && (parts.iter()).all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `path` names a place inside the project folder:
/// it isn't empty, doesn't start at the top of a drive, and never steps up
/// with `..`.
fn is_inside(path: &str) -> bool {
    let from_top = path.starts_with(['/', '\\']) || path.contains(':');
    let steps_up = path.split(['/', '\\']).any(|segment| segment == "..");

    !path.trim().is_empty() && !from_top && !steps_up
}

/// A name `croft.toml` gives, for the error when it isn't plain: what
/// it's called with and without its article, and how a good one is written.
struct NameSetting {
    called: &'static str,
    plainly: &'static str,
    example: &'static str,
}

/// `name` in `[package]`.
const PACKAGE_NAME: NameSetting = NameSetting {
    called: "the package name",
    plainly: "package name",
    example: "`name = \"shipping\"`",
};

/// The `<name>` in `[target.<name>]`.
const TARGET_NAME: NameSetting = NameSetting {
    called: "a target name",
    plainly: "target name",
    example: "`[target.desktop]`",
};

/// `machine` under `[target.<name>]`, and the `<machine>` in
/// `[adapter.<name>.<machine>]`.
const MACHINE_NAME: NameSetting = NameSetting {
    called: "a machine name",
    plainly: "machine name",
    example: "`machine = \"spectrum\"`",
};

/// Whether `name` can name the package, a target or a machine: ASCII letters, digits,
/// `_` and `-`, not empty and not starting with `-`. Both end up in file
/// names, a C comment and the shell line that builds the C, so nothing in
/// them may mean anything there.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
}

/// Whether a native file's path ends in a plain file name: ASCII letters,
/// digits, `_`, `-` and `.`, not starting with `-` or `.`. The file is copied
/// beside the generated C under that name and handed to the C compiler on
/// a shell line, so the name must mean nothing to the shell. The folders
/// before it are only read, so they're left alone.
fn is_plain_file(path: &str) -> bool {
    let file = file_name(path);

    !file.is_empty()
        && !file.starts_with(['-', '.'])
        && file
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-.".contains(character))
}

/// Whether `name` can name a C library: ASCII letters, digits, `_`, `-`,
/// `.` and `+`, not starting with `-` or `.`. It's given to the linker as
/// `-l<name>` on the shell line that builds the C, so it must mean nothing
/// to the shell.
fn is_plain_library(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-.+".contains(character))
}

/// The error for a library whose name isn't plain. One written as the
/// linker's option, `-lpq`, is told the name to write instead.
fn library_error(library: &Identifier) -> Diagnostic {
    let bare = library
        .name
        .strip_prefix("-l")
        .filter(|rest| is_plain_library(rest));

    let message = match bare {
        Some(bare) => format!(
            "library `{}` is written without `-l`: use `\"{bare}\"`",
            library.name
        ),
        None => format!(
            "library `{}` needs a name of ASCII letters, digits, `_`, `-`, `.` and `+`, not starting with `-` or `.`, such as `\"pq\"` for libpq",
            library.name
        ),
    };

    Diagnostic::new(message, library.span)
}

/// The file a native file's `path` is copied to in the target's folder:
/// its last part, after any `/` or `\\`.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The file Croft writes into a target's folder that a native file at
/// `path` would replace, if any: the runtime and program C
/// (`GENERATED_FILES`), or a standard adapter's C such as `croft_files.c`.
/// Names are compared whatever their case, since macOS and Windows file
/// systems don't tell `Program.c` from `program.c`.
fn generated_file(path: &str) -> Option<&'static str> {
    let file = file_name(path);

    let adapters = (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .map(|adapter| adapter.file);

    (GENERATED_FILES.into_iter())
        .chain(adapters)
        .find(|generated| generated.eq_ignore_ascii_case(file))
}

/// The first native file whose file name an earlier one already has, with
/// that earlier one. Both are copied into the target's folder under their
/// file names, so the second would overwrite the first. Names are compared
/// whatever their case, as in `generated_file`.
fn same_file_name(native: &[Identifier]) -> Option<(&Identifier, &Identifier)> {
    native.iter().enumerate().find_map(|(at, second)| {
        let name = file_name(&second.name);

        native[..at]
            .iter()
            .find(|first| file_name(&first.name).eq_ignore_ascii_case(name))
            .map(|first| (first, second))
    })
}

/// The error for a package or target name that isn't plain.
fn name_error(name: &Identifier, setting: NameSetting) -> Diagnostic {
    if name.name.is_empty() {
        let message = format!(
            "the {} is empty: use ASCII letters, digits, `_` and `-`, such as {}",
            setting.plainly, setting.example
        );

        return Diagnostic::new(message, name.span);
    }

    let message = format!(
        "`{}` can't be {}: use only ASCII letters, digits, `_` and `-`, not starting with `-`, such as {}",
        name.name, setting.called, setting.example
    );

    Diagnostic::new(message, name.span)
}

/// A whole-number setting in `croft.toml`: its name, its default, the most
/// it can be, and what it counts, for the error.
struct LengthSetting {
    name: &'static str,
    default: u32,
    most: u32,
    holds: Cow<'static, str>,
}

/// A target's `max_length`: from 1 to `LARGEST_MAX_LENGTH`, or when it has
/// none, what the compiler its `cc` names can hold. A compiler Croft
/// doesn't know gets 65535, as a Z80 does.
fn max_length(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<i64>>,
    cc: Option<&str>,
) -> Result<u32, Diagnostic> {
    let Some(written) = written else {
        let (_, layout) = compiler_layout(cc);

        return Ok(layout.map_or(MAX_LENGTH_IN_16_BITS, Layout::max_length));
    };

    match u32::try_from(*written.get_ref()) {
        Ok(most) if most > 0 && most <= LARGEST_MAX_LENGTH => Ok(most),
        _ => Err(Diagnostic::new(
            format!(
                "`max_length` is {}, but it's the most a string, `Bytes`, list, map or set \
                 holds, from 1 to {LARGEST_MAX_LENGTH}",
                written.get_ref()
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// `tasks`: how many tasks `spawn` can have running at once.
const TASKS: LengthSetting = LengthSetting {
    name: "tasks",
    default: DEFAULT_TASKS as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a target runs from 1 to 65535 tasks at once"),
};

/// `request_timeout`: how long a client gets to send a whole request.
const REQUEST_TIMEOUT: LengthSetting = LengthSetting {
    name: "request_timeout",
    default: DEFAULT_SERVER_SETTINGS.request as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a timeout is from 1 to 65535 seconds"),
};

/// `idle_timeout`: how long an open connection may wait for its next
/// request.
const IDLE_TIMEOUT: LengthSetting = LengthSetting {
    name: "idle_timeout",
    default: DEFAULT_SERVER_SETTINGS.idle as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a timeout is from 1 to 65535 seconds"),
};

/// `send_timeout`: how long a client gets to take an answer.
const SEND_TIMEOUT: LengthSetting = LengthSetting {
    name: "send_timeout",
    default: DEFAULT_SERVER_SETTINGS.send as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a timeout is from 1 to 65535 seconds"),
};

const BODY_LENGTH: LengthSetting = LengthSetting {
    name: "body_length",
    default: DEFAULT_SERVER_SETTINGS.body_length as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a response's body holds from 1 to 65535 bytes"),
};

const PATH_LENGTH: LengthSetting = LengthSetting {
    name: "path_length",
    default: DEFAULT_SERVER_SETTINGS.path_length as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a request's path holds from 1 to 65535 characters"),
};

const QUERY_LENGTH: LengthSetting = LengthSetting {
    name: "query_length",
    default: DEFAULT_SERVER_SETTINGS.query_length as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a request's query holds from 1 to 65535 characters"),
};

const HEADER_LENGTH: LengthSetting = LengthSetting {
    name: "header_length",
    default: DEFAULT_SERVER_SETTINGS.header_length as u32,
    most: u16::MAX as u32,
    holds: Cow::Borrowed("a header's value holds from 1 to 65535 characters"),
};

/// The timeouts and body length a target's `server` table sets, or the
/// defaults.
fn server_settings(
    text: &str,
    source: SourceId,
    server: Option<&RawServer>,
) -> Result<ServerSettings, Diagnostic> {
    let Some(server) = server else {
        return Ok(DEFAULT_SERVER_SETTINGS);
    };

    Ok(ServerSettings {
        request: count(
            text,
            source,
            server.request_timeout.as_ref(),
            REQUEST_TIMEOUT,
        )?,
        idle: count(text, source, server.idle_timeout.as_ref(), IDLE_TIMEOUT)?,
        send: count(text, source, server.send_timeout.as_ref(), SEND_TIMEOUT)?,
        body_length: count(text, source, server.body_length.as_ref(), BODY_LENGTH)?,
        path_length: count(text, source, server.path_length.as_ref(), PATH_LENGTH)?,
        query_length: count(text, source, server.query_length.as_ref(), QUERY_LENGTH)?,
        header_length: count(text, source, server.header_length.as_ref(), HEADER_LENGTH)?,
        processes: processes(text, source, server.processes.as_ref())?,
    })
}

/// The most processes a server runs in.
const MOST_PROCESSES: i64 = 1024;

/// A server's `processes`: from 1 to 1024, or `"cores"` for one on each
/// core, or 1 when the target doesn't say.
fn processes(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<toml::Value>>,
) -> Result<Processes, Diagnostic> {
    let Some(written) = written else {
        return Ok(DEFAULT_SERVER_SETTINGS.processes);
    };

    match written.get_ref() {
        toml::Value::Integer(count) if (1..=MOST_PROCESSES).contains(count) => {
            Ok(Processes::Count(*count as u16))
        }
        toml::Value::String(name) if name == "cores" => Ok(Processes::Cores),
        other => Err(Diagnostic::new(
            format!(
                "`processes` is {other}, but a server runs in from 1 to {MOST_PROCESSES} processes, \
                 or in \"cores\" for one on each core"
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// A setting for how the target lays out memory, for `croft size`: its
/// name in `croft.toml`, the sizes it can be, and what it means, for the
/// error. Left out, it's what the target's compiler uses.
struct LayoutSetting {
    name: &'static str,
    allowed: &'static [u8],
    means: &'static str,
}

/// `pointer_size`: the bytes a pointer takes.
const POINTER_SIZE: LayoutSetting = LayoutSetting {
    name: "pointer_size",
    allowed: &[2, 4, 8],
    means: "a pointer takes 2, 4 or 8 bytes",
};

/// `alignment`: the most bytes a value is aligned to.
const ALIGNMENT: LayoutSetting = LayoutSetting {
    name: "alignment",
    allowed: &[1, 2, 4, 8],
    means: "values are aligned to 1, 2, 4 or 8 bytes",
};

/// `struct_alignment`: the least bytes a struct is aligned to.
const STRUCT_ALIGNMENT: LayoutSetting = LayoutSetting {
    name: "struct_alignment",
    allowed: &[1, 2, 4, 8],
    means: "structs are aligned to 1, 2, 4 or 8 bytes",
};

/// A target's `pointer_size`, `alignment` or `struct_alignment`: one of
/// the sizes the setting allows, or nothing when it has none.
fn layout(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<i64>>,
    setting: &LayoutSetting,
) -> Result<Option<u8>, Diagnostic> {
    let Some(written) = written else {
        return Ok(None);
    };

    match u8::try_from(*written.get_ref()) {
        Ok(size) if setting.allowed.contains(&size) => Ok(Some(size)),
        _ => Err(Diagnostic::new(
            format!(
                "`{}` is {}, but {}",
                setting.name,
                written.get_ref(),
                setting.means
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// How a target lays out memory, and where that comes from: each layout
/// setting it writes, and what its compiler uses for the rest, or a Z80's
/// when Croft doesn't know the compiler.
fn target_layout(
    text: &str,
    source: SourceId,
    target: &RawTarget,
    cc: Option<&str>,
) -> Result<(Layout, LayoutSource), Diagnostic> {
    let (compiler, from_compiler) = compiler_layout(cc);
    let otherwise = from_compiler.unwrap_or(Layout::Z80);

    let pointer_size = layout(text, source, target.pointer_size.as_ref(), &POINTER_SIZE)?;
    let alignment = layout(text, source, target.alignment.as_ref(), &ALIGNMENT)?;
    let struct_alignment = layout(
        text,
        source,
        target.struct_alignment.as_ref(),
        &STRUCT_ALIGNMENT,
    )?;

    let written = [
        (POINTER_SIZE.name, pointer_size),
        (ALIGNMENT.name, alignment),
        (STRUCT_ALIGNMENT.name, struct_alignment),
    ];

    let layout = Layout {
        pointer_size: pointer_size.unwrap_or(otherwise.pointer_size),
        alignment: alignment.unwrap_or(otherwise.alignment),
        struct_alignment: struct_alignment.unwrap_or(otherwise.struct_alignment),
    };

    let source = LayoutSource {
        compiler,
        known: from_compiler.is_some(),
        written: (written.into_iter())
            .filter(|(_, size)| size.is_some())
            .map(|(name, _)| name)
            .collect(),
    };

    Ok((layout, source))
}

/// A setting that's a number of bytes: its name in `croft.toml` and what
/// the bytes are, for the error.
struct BytesSetting {
    name: &'static str,
    means: &'static str,
}

/// `memory`: the bytes the whole program has to fit in.
const MEMORY: BytesSetting = BytesSetting {
    name: "memory",
    means: "the bytes the program has to fit in",
};

/// `stack`: the bytes the program's stack may take.
const STACK: BytesSetting = BytesSetting {
    name: "stack",
    means: "the bytes the program's stack may take",
};

/// A target's `memory` or `stack`: a number of bytes, more than none, or
/// nothing when it has none.
fn bytes(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<i64>>,
    setting: BytesSetting,
) -> Result<Option<u32>, Diagnostic> {
    let Some(written) = written else {
        return Ok(None);
    };

    match u32::try_from(*written.get_ref()) {
        Ok(bytes) if bytes > 0 => Ok(Some(bytes)),
        _ => Err(Diagnostic::new(
            format!(
                "`{}` is {}, but it's {}, from 1 to 4294967295",
                setting.name,
                written.get_ref(),
                setting.means
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// A target's `cc`: a command that names a compiler, or nothing when it
/// has none.
fn compiler(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<String>>,
) -> Result<Option<String>, Diagnostic> {
    let Some(written) = written else {
        return Ok(None);
    };

    if written.get_ref().trim().is_empty() {
        return Err(Diagnostic::new(
            "`cc` is empty, but it names the C compiler for this target, such as `cc = \"m68k-atari-mint-gcc\"`",
            span_at(text, written.span().start, source),
        ));
    }

    Ok(Some(written.get_ref().trim().to_string()))
}

/// A target's `[target.<name>.adapters]` table, each line naming the
/// adapter function that fills a port, or the old `adapters = [...]` list
/// of modules, which `croft check` reports with the table to write.
fn adapter_table(
    text: &str,
    source: SourceId,
    target: &Identifier,
    written: Option<&Spanned<toml::Value>>,
    document: Option<&toml_edit::ImDocument<&str>>,
) -> Result<(Vec<AdapterLine>, Option<AdapterList>), Diagnostic> {
    let Some(written) = written else {
        return Ok((Vec::new(), None));
    };

    if let toml::Value::Array(items) = written.get_ref() {
        let key = text[..written.span().start]
            .rfind("adapters")
            .unwrap_or(written.span().start);

        let at = span_at(text, written.span().start, source);

        let modules = (items.iter())
            .filter_map(|item| item.as_str())
            .map(|module| Identifier {
                name: module.to_string(),
                span: at,
            })
            .collect();

        let list = AdapterList {
            modules,
            key: span_at(text, key, source),
        };

        return Ok((Vec::new(), Some(list)));
    }

    let table = (document.map(|document| document.as_table()))
        .and_then(|root| root.get("target"))
        .and_then(|targets| targets.as_table_like())
        .and_then(|targets| targets.get(&target.name))
        .and_then(|found| found.as_table_like())
        .and_then(|found| found.get("adapters"))
        .and_then(|adapters| adapters.as_table_like());

    let Some(table) = table else {
        let message = format!(
            "`adapters` under `[target.{}]` is a table of its own, `[target.{}.adapters]`, whose lines each name a port and the adapter that fills it, such as `{EXAMPLE_LINE}`",
            target.name, target.name
        );

        return Err(Diagnostic::new(
            message,
            span_at(text, written.span().start, source),
        ));
    };

    let mut lines = Vec::new();
    read_adapter_lines(text, source, target, table, "", &mut lines)?;

    lines.sort_by_key(|line| (line.port.span.line, line.port.span.column));

    for line in &lines {
        check_adapter_line(target, line)?;
    }

    Ok((lines, None))
}

/// The line every message about an adapters table shows.
const EXAMPLE_LINE: &str = "engine.screen_setup = \"engine.desktop_screen_setup\"";

/// Reads the lines of `table`, part of a target's adapters table whose keys
/// so far are `prefix`, into `lines`. A dotted key, `engine.screen_setup`,
/// is a table inside a table, so every key down to the value is joined.
fn read_adapter_lines(
    text: &str,
    source: SourceId,
    target: &Identifier,
    table: &dyn toml_edit::TableLike,
    prefix: &str,
    lines: &mut Vec<AdapterLine>,
) -> Result<(), Diagnostic> {
    for (key, _) in table.iter() {
        let Some((written_key, item)) = table.get_key_value(key) else {
            continue;
        };

        let port = match prefix {
            "" => key.to_string(),
            _ => format!("{prefix}.{key}"),
        };

        // A message about the line points at the start of its key, which
        // is where the line starts, past any quote.
        let start = written_key.span().map_or(0, |span| span.start);
        let start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let start = start + (text[start..].len() - text[start..].trim_start().len());
        let inside = start + usize::from(text[start..].starts_with('"'));
        let key_span = span_at(text, inside, source);

        let inner: Option<&dyn toml_edit::TableLike> = match item {
            toml_edit::Item::Table(inner) => Some(inner),
            toml_edit::Item::Value(toml_edit::Value::InlineTable(inner)) if inner.is_dotted() => {
                Some(inner)
            }
            _ => None,
        };

        if let Some(inner) = inner {
            read_adapter_lines(text, source, target, inner, &port, lines)?;
            continue;
        }

        let value = item.as_value();
        let value_start = value
            .and_then(|value| value.span())
            .map_or(start, |span| span.start);

        let Some(adapter) = value.and_then(|value| value.as_str()) else {
            let kind = match value {
                Some(toml_edit::Value::Integer(_)) => "a whole number",
                Some(toml_edit::Value::Float(_)) => "a number with a fraction",
                Some(toml_edit::Value::Boolean(_)) => "`true` or `false`",
                Some(toml_edit::Value::Datetime(_)) => "a date",
                Some(toml_edit::Value::Array(_)) => "a list",
                _ => "a table",
            };

            let message = format!(
                "`{port}` under `[target.{}.adapters]` is set to {kind}, but each line there names the adapter function that fills a port, in quotes, such as `{EXAMPLE_LINE}`",
                target.name
            );

            return Err(Diagnostic::new(message, span_at(text, value_start, source)));
        };

        let inside = value_start + usize::from(text[value_start..].starts_with('"'));

        lines.push(AdapterLine {
            port: Identifier {
                name: port,
                span: key_span,
            },
            adapter: Identifier {
                name: adapter.to_string(),
                span: span_at(text, inside, source),
            },
        });
    }

    Ok(())
}

/// Checks how a line of a target's adapters table is written: both sides
/// have a module in front, and a `*` is only in the last part of each,
/// once, on both sides or neither.
fn check_adapter_line(target: &Identifier, line: &AdapterLine) -> Result<(), Diagnostic> {
    let port = &line.port.name;
    let adapter = &line.adapter.name;
    let (port_module, port_name) = line.port_parts();
    let (adapter_module, adapter_name) = line.adapter_parts();

    if port_module.is_empty() {
        let message = format!(
            "`{port}` under `[target.{}.adapters]` needs its module in front, since each key there is a port's full name, such as `{EXAMPLE_LINE}`",
            target.name
        );

        return Err(Diagnostic::new(message, line.port.span));
    }

    if adapter_module.is_empty() {
        let message = format!(
            "`\"{adapter}\"` needs its module in front, since each line under `[target.{}.adapters]` names the adapter function in full, such as `{EXAMPLE_LINE}`",
            target.name
        );

        return Err(Diagnostic::new(message, line.adapter.span));
    }

    let stars = |text: &str| text.matches('*').count();

    for (whole, module, span) in [
        (port, port_module, line.port.span),
        (adapter, adapter_module, line.adapter.span),
    ] {
        if stars(module) > 0 {
            let message = format!(
                "only the last part of `{whole}` can hold a `*`, as in `engine.\"screen_*\" = \"engine.desktop_screen_*\"`"
            );

            return Err(Diagnostic::new(message, span));
        }
    }

    for (whole, name, span) in [
        (port, port_name, line.port.span),
        (adapter, adapter_name, line.adapter.span),
    ] {
        if stars(name) > 1 {
            let message = format!(
                "`{whole}` holds more than one `*`, but a line can match only one part of each name, as in `engine.\"screen_*\" = \"engine.desktop_screen_*\"`"
            );

            return Err(Diagnostic::new(message, span));
        }
    }

    match (stars(port_name), stars(adapter_name)) {
        (1, 0) => {
            let message = format!(
                "`{}` names ports with a `*`, so its adapter needs one `*` too, standing for the same text, such as `engine.\"screen_*\" = \"engine.desktop_screen_*\"`",
                line.written().split(" = ").next().unwrap_or(port)
            );

            Err(Diagnostic::new(message, line.adapter.span))
        }
        (0, 1) => {
            let message = format!(
                "`\"{adapter}\"` holds a `*`, but `{port}` names one port, so name the one adapter that fills it, such as `{EXAMPLE_LINE}`"
            );

            Err(Diagnostic::new(message, line.adapter.span))
        }
        _ => Ok(()),
    }
}

/// The error for a target that still sets `strings_length` or
/// `bytes_length`, at the key: a value with no `Length` now takes its size
/// from what it holds, and fields and ports say their own.
fn removed_length(
    text: &str,
    source: SourceId,
    target: &Identifier,
    setting: &str,
    kind: &str,
    written: &Spanned<toml::Value>,
) -> Diagnostic {
    let key = text[..written.span().start]
        .rfind(setting)
        .unwrap_or(written.span().start);

    let mut message = format!(
        "`{setting}` under `[target.{}]` was removed from Croft: delete this line and put a \
         `Length` on each field or port that holds a `{kind}`, such as \
         `name: {kind} & Length(0, {})`",
        target.name,
        written.get_ref()
    );

    // A server's requests were the one `Bytes` std kept in that size.
    if setting == "bytes_length" {
        message.push_str(&format!(
            ". For the bodies of the requests a server reads, set \
             `\"std.http.REQUEST_BODY_LENGTH\" = {}` under `[target.{}.constants]`",
            written.get_ref(),
            target.name
        ));
    }

    Diagnostic::new(message, span_at(text, key, source))
}

/// The error for a target that still sets `checks`, at the key: Croft
/// always checks its constraints, so the setting has gone.
fn removed_checks(
    text: &str,
    source: SourceId,
    target: &Identifier,
    written: &Spanned<toml::Value>,
) -> Diagnostic {
    let key = text[..written.span().start]
        .rfind("checks")
        .unwrap_or(written.span().start);

    Diagnostic::new(
        format!(
            "`checks` under `[target.{}]` has been removed: Croft always checks its \
             constraints at run time where it can't at compile time, so delete this line",
            target.name
        ),
        span_at(text, key, source),
    )
}

/// A target's `optimise`: `"speed"` or `"size"`, or nothing when it has
/// none.
fn optimise(
    text: &str,
    source: SourceId,
    target: &Identifier,
    written: Option<&Spanned<toml::Value>>,
) -> Result<Option<Optimise>, Diagnostic> {
    let Some(written) = written else {
        return Ok(None);
    };

    match written.get_ref().as_str() {
        Some("speed") => Ok(Some(Optimise::Speed)),
        Some("size") => Ok(Some(Optimise::Size)),
        _ => Err(Diagnostic::new(
            format!(
                "`optimise` is {} under `[target.{}]`, but it's \"speed\" for faster code \
                 or \"size\" for smaller code",
                written.get_ref(),
                target.name
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// A whole-number setting such as `tasks`: from 1 to the setting's most,
/// or the default when it has none.
fn length(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<i64>>,
    setting: LengthSetting,
) -> Result<u32, Diagnostic> {
    let Some(written) = written else {
        return Ok(setting.default);
    };

    match u32::try_from(*written.get_ref()) {
        Ok(length) if length > 0 && length <= setting.most => Ok(length),
        _ => Err(Diagnostic::new(
            format!(
                "`{}` is {}, but {}",
                setting.name,
                written.get_ref(),
                setting.holds
            ),
            span_at(text, written.span().start, source),
        )),
    }
}

/// A target's `[target.<name>.constants]` table, in the order it's written.
/// A value can be a whole number, `true` or `false`, or text for now, so
/// anything else is an error at the value. Whether each name is a constant
/// the target can set is checked with the program.
fn constant_settings(
    text: &str,
    source: SourceId,
    target: &Identifier,
    written: &BTreeMap<Spanned<String>, Spanned<toml::Value>>,
) -> Result<Vec<ConstantSetting>, Diagnostic> {
    let mut settings = Vec::new();

    for (key, value) in written {
        // A quoted key's span starts at its quote; point at the name inside.
        let start = key.span().start;
        let inside = start + usize::from(text[start..].starts_with('"'));

        let name = Identifier {
            name: key.get_ref().clone(),
            span: span_at(text, inside, source),
        };

        let value_span = span_at(text, value.span().start, source);

        let value = match value.get_ref() {
            toml::Value::Integer(number) if i32::try_from(*number).is_ok() => {
                SettingValue::Int(*number)
            }
            toml::Value::Integer(number) => {
                let message = format!(
                    "[target.{}.constants] sets `{}` to {number}, but an `Int` holds from {} to {}",
                    target.name,
                    name.name,
                    i32::MIN,
                    i32::MAX
                );

                return Err(Diagnostic::new(message, value_span));
            }
            toml::Value::Boolean(value) => SettingValue::Bool(*value),
            toml::Value::String(text) => SettingValue::Text(text.clone()),
            other => {
                let message = format!(
                    "[target.{}.constants] sets `{}` to {}, but croft.toml can only give a constant a whole number, `true` or `false`, or text for now",
                    target.name,
                    name.name,
                    kind_of(other)
                );

                return Err(Diagnostic::new(message, value_span));
            }
        };

        settings.push(ConstantSetting {
            name,
            value,
            value_span,
        });
    }

    settings.sort_by_key(|setting| (setting.name.span.line, setting.name.span.column));

    Ok(settings)
}

/// What a TOML value is, for an error about a constant's value: `a list`.
fn kind_of(value: &toml::Value) -> &'static str {
    match value {
        toml::Value::Float(_) => "a number with a fraction",
        toml::Value::Array(_) => "a list",
        toml::Value::Table(_) => "a table",
        toml::Value::Datetime(_) => "a date",
        toml::Value::Integer(_) => "a whole number",
        toml::Value::Boolean(_) => "`true` or `false`",
        toml::Value::String(_) => "text",
    }
}

/// A target's `tasks` or a setting in its `server` table: from 1 to 65535,
/// as the C keeps each in 16 bits, or the default when it has none.
fn count(
    text: &str,
    source: SourceId,
    written: Option<&Spanned<i64>>,
    setting: LengthSetting,
) -> Result<u16, Diagnostic> {
    let count = length(text, source, written, setting)?;

    Ok(u16::try_from(count).unwrap_or(u16::MAX))
}

//! What a value holds on each target in `croft.toml`, for hover: how many
//! characters or items, the bytes it takes and where its size comes from.
//! One line when every target agrees, one per group of targets that don't.
//!
//! Sizes come from generating the program's C for each target (never
//! compiling it), once per check of the project, and only when the project
//! checks with no errors, since nothing can be generated otherwise.

use croft_analysis::TargetConfig;
use croft_codegen::{sizes_and_hints, Holds, SizeHint, SizeSource, ValueSize, ValueSizes};
use croft_syntax::Span;

use super::session::ProjectState;

/// Each target's name, the sizes on it and its size hints, in the order
/// `croft.toml` lists them. Targets whose C can't be generated are left out.
pub type TargetSizes = Vec<(String, ValueSizes, Vec<SizeHint>)>;

/// Works out the sizes on every target of a project that checks cleanly.
pub fn measure(state: &ProjectState) -> TargetSizes {
    let program = &state.analysis.program;

    if !state.diagnostics.is_empty() {
        return Vec::new();
    }

    let Some(manifest) = &program.manifest else {
        return Vec::new();
    };

    // Targets that size everything the same way share one measuring.
    let mut distinct: Vec<(Settings, &str)> = Vec::new();

    for target in &manifest.targets {
        let own = settings_of(target);

        if !distinct.iter().any(|(kept, _)| *kept == own) {
            distinct.push((own, &target.name.name));
        }
    }

    // Each target is measured on a thread of its own, so a project with
    // two kinds of target takes no longer than one.
    type Measured<'n> = (&'n str, Option<(ValueSizes, Vec<SizeHint>)>);

    let measured: Vec<(Settings, Measured)> = std::thread::scope(|scope| {
        let running: Vec<_> = (distinct.into_iter())
            .map(|(own, name)| {
                // Measured as the target builds the program, with the
                // constants it sets.
                let thread = scope.spawn(move || {
                    let built = crate::targets::target_program(program, name).ok()?;
                    sizes_and_hints(built.program(), name).ok()
                });
                (own, name, thread)
            })
            .collect();

        // A panic in code generation mustn't stop the server.
        (running.into_iter())
            .map(|(own, name, thread)| (own, (name, thread.join().ok().flatten())))
            .collect()
    });

    // In the order croft.toml lists them, which `targets` doesn't keep.
    let mut targets: Vec<&TargetConfig> = manifest.targets.iter().collect();
    targets.sort_by_key(|target| (target.name.span.line, target.name.span.column));

    let settings_lines: Vec<_> = (manifest.targets.iter())
        .map(|target| target.name.span)
        .collect();

    (targets.into_iter())
        .filter_map(|target| {
            let own = settings_of(target);
            let (_, (measuring, found)) = measured.iter().find(|(kept, _)| *kept == own)?;
            let (sizes, hints) = found.clone()?;

            // A target measured with another that has the same settings
            // shares its size hints, apart from a setting, which is written
            // under the target that was measured.
            let shared = *measuring != target.name.name;

            let hints = (hints.into_iter())
                .filter(|hint| !shared || !settings_lines.contains(&hint.span))
                .collect();

            Some((target.name.name.clone(), sizes, hints))
        })
        .collect()
}

/// What a target sets that can change a value's size: its starting
/// service, adapters, `debug`, every size and layout setting, and the
/// constants it sets.
type Settings = (
    Option<String>,
    Vec<(String, String)>,
    bool,
    u32,
    (u8, u8, u8),
    Vec<(String, String)>,
);

/// The settings of `target` that can change a value's size.
fn settings_of(target: &TargetConfig) -> Settings {
    let adapters = (target.adapters.iter())
        .map(|line| (line.port.name.clone(), line.adapter.name.clone()))
        .chain((target.adapter_list.iter()).flat_map(|list| {
            (list.modules.iter()).map(|module| (module.name.clone(), String::new()))
        }))
        .collect();

    (
        target.main.as_ref().map(|main| main.name.clone()),
        adapters,
        target.debug,
        target.max_length,
        (
            target.pointer_size,
            target.alignment,
            target.struct_alignment,
        ),
        (target.constants.iter())
            .map(|setting| (setting.name.name.clone(), setting.value.written()))
            .collect(),
    )
}

/// Markdown lines for the size of the `let`, parameter, field or function
/// declared at `declared`, on every target, or nothing when it has none.
pub fn describe_size(state: &ProjectState, declared: Span) -> Option<String> {
    let targets = state.sizes();

    let found: Vec<(&str, &ValueSize)> = (targets.iter())
        .filter_map(|(target, sizes, _)| Some((target.as_str(), sizes.get(declared)?)))
        .collect();

    if found.is_empty() {
        return None;
    }

    let mut lines = grouped(&found, size_line);

    let owners: Vec<(&str, &(String, i64))> = (found.iter())
        .filter_map(|(target, size)| Some((*target, size.owner.as_ref()?)))
        .collect();

    if let Some((_, (owner, _))) = owners.first() {
        lines.push(owner_line(owner, &owners, targets.len()));
    }

    Some(lines.join("  \n"))
}

/// One line per group of targets on which `line` reads the same, in the
/// order the targets are listed: `(every target)` at the end when there's
/// one group, or `on desktop and atari_st` after what it holds otherwise.
fn grouped<'a>(
    found: &[(&'a str, &'a ValueSize)],
    line: impl Fn(&ValueSize) -> SizeLine,
) -> Vec<String> {
    let mut groups: Vec<(SizeLine, Vec<&str>)> = Vec::new();

    for (target, size) in found {
        let written = line(size);

        match groups.iter_mut().find(|(kept, _)| *kept == written) {
            Some((_, targets)) => targets.push(target),
            None => groups.push((written, vec![target])),
        }
    }

    if let [(SizeLine { what, from }, _)] = groups.as_slice() {
        let every = if found.len() > 1 {
            " (every target)"
        } else {
            ""
        };

        return vec![match from {
            Some(from) => format!("{what}, {from}{every}"),
            None => format!("{what}{every}"),
        }];
    }

    (groups.into_iter())
        .map(|(SizeLine { what, from }, targets)| {
            let on = listed(&targets);

            match from {
                Some(from) => format!("{what} on {on}, {from}"),
                None => format!("{what} on {on}"),
            }
        })
        .collect()
}

/// One line about a size, before the targets it's on are named.
#[derive(PartialEq)]
struct SizeLine {
    /// What it holds and takes, such as `up to 40 characters, 42 bytes`.
    what: String,
    /// Where that comes from, such as `from your Length`, if anywhere.
    from: Option<String>,
}

/// What a value holds and takes, and where that comes from.
fn size_line(size: &ValueSize) -> SizeLine {
    let bytes = match (size.borrowed, size.bytes) {
        (true, bytes) => format!("borrowed ({})", count(bytes, "byte")),
        // A `Bool` packed into its owner's flags.
        (false, 0) => "1 bit, packed with other Bool fields".to_string(),
        (false, bytes) => count(bytes, "byte"),
    };

    let what = match size.holds {
        Some(Holds::Characters(n)) => format!("up to {}, {bytes}", count(n, "character")),
        Some(Holds::Values(n)) => format!("up to {}, {bytes}", count(n, "value")),
        Some(Holds::Items(n)) => format!("{}, {bytes}", count(n, "item")),
        None => bytes,
    };

    let from = match &size.from {
        SizeSource::Written if size.holds.is_some() => Some("from your Length".to_string()),
        SizeSource::Written => Some("from your Range".to_string()),
        SizeSource::Value => Some("from the value".to_string()),
        SizeSource::Body => Some("from the body".to_string()),
        SizeSource::Inferred => Some("inferred size".to_string()),
        SizeSource::Default { shared, reason } => Some(match reason {
            Some(reason) => format!("from {shared} ({reason})"),
            None => format!("from {shared}"),
        }),
        SizeSource::Shared(ty) => Some(format!("from the longest Length on any `{ty}`")),
        SizeSource::LargestCall(parameter) => {
            Some(format!("from the largest `{parameter}` a call passes"))
        }
        SizeSource::Variants(count) => Some(format!("one of {}", count_of(*count, "variant"))),
        SizeSource::LargestVariant => Some("its largest variant and a tag".to_string()),
        SizeSource::RangeOn(name) => Some(format!("from the Range on `{name}`")),
        SizeSource::Type => None,
    };

    SizeLine { what, from }
}

/// What a field's owner takes in all: `Note takes 77 bytes (every target)`,
/// or `Note takes 109 bytes on desktop, 77 on spectrum_48k`.
fn owner_line(owner: &str, owners: &[(&str, &(String, i64))], targets: usize) -> String {
    let mut groups: Vec<(i64, Vec<&str>)> = Vec::new();

    for (target, (_, bytes)) in owners {
        match groups.iter_mut().find(|(kept, _)| kept == bytes) {
            Some((_, targets)) => targets.push(target),
            None => groups.push((*bytes, vec![target])),
        }
    }

    if let [(bytes, _)] = groups.as_slice() {
        let every = if targets > 1 { " (every target)" } else { "" };
        return format!("{owner} takes {}{every}", count(*bytes, "byte"));
    }

    let parts: Vec<String> = (groups.iter().enumerate())
        .map(|(index, (bytes, targets))| match index {
            0 => format!("{} on {}", count(*bytes, "byte"), listed(targets)),
            _ => format!("{bytes} on {}", listed(targets)),
        })
        .collect();

    format!("{owner} takes {}", parts.join(", "))
}

/// `n` of `thing`, with an `s` unless there's one, for a count kept as a
/// `usize`.
fn count_of(n: usize, thing: &str) -> String {
    count(i64::try_from(n).unwrap_or(i64::MAX), thing)
}

/// `n` of `thing`, with an `s` unless there's one.
fn count(n: i64, thing: &str) -> String {
    match n {
        1 => format!("1 {thing}"),
        n => format!("{n} {thing}s"),
    }
}

/// Target names as a list: `desktop`, `desktop and atari_st`, or
/// `desktop, atari_st and spectrum_48k`.
pub(super) fn listed(targets: &[&str]) -> String {
    match targets {
        [] => String::new(),
        [only] => only.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

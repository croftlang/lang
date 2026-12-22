//! Constants a target gives values of its own, from its
//! `[target.<name>.constants]` table in croft.toml. Only a constant a
//! context exports can be set, the program's own written as its bare name
//! and a package's with its package and context, `Air.Screen.COLUMNS`. The
//! program is checked again for each target that sets any, with each value
//! put in place of the one written in the code, so constants worked out
//! from them, and every check that reads them, follow the target.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Expr, ExprKind};
use croft_syntax::Diagnostic;

use crate::manifest::{ConstantSetting, SettingValue};
use crate::program::{Context, Program};
use crate::standard::closest::edit_distance;

/// A constant a target sets, keyed in `Checker` by its context and name.
#[derive(Debug, Clone)]
pub(crate) struct TargetConstant {
    /// The target's name, such as `spectrum_48k`.
    pub target: String,
    /// The line in croft.toml that sets it.
    pub setting: ConstantSetting,
}

impl TargetConstant {
    /// How each message about the setting starts:
    /// "[target.spectrum_48k.constants] sets `Air.Screen.ROWS`".
    pub fn sets(&self) -> String {
        format!(
            "[target.{}.constants] sets `{}`",
            self.target, self.setting.name.name
        )
    }
}

/// Why a name in `[target.<name>.constants]` isn't a constant the target
/// can set.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NotSettable {
    /// The context has the constant but doesn't export it.
    NotExported { context: String, name: String },
    /// More than one of the program's own contexts exports a constant by
    /// that bare name.
    SeveralExport { contexts: Vec<String> },
    /// Nothing by that name, with the nearest name that can be set.
    Unknown { nearest: Option<String> },
}

/// Puts each constant `target` sets in place of the value written in the
/// code, and gives back what it set, by context and name, with an error
/// for each name that isn't a constant the target can set.
pub(crate) fn apply(
    program: &mut Program,
    target: &str,
) -> (HashMap<(String, String), TargetConstant>, Vec<Diagnostic>) {
    let mut set: HashMap<(String, String), TargetConstant> = HashMap::new();
    let mut errors = Vec::new();

    let settings = (program.manifest.as_ref())
        .and_then(|manifest| manifest.target(target))
        .map(|config| config.constants.clone())
        .unwrap_or_default();

    for setting in settings {
        let found = TargetConstant {
            target: target.to_string(),
            setting,
        };

        let written = &found.setting.name;

        let key = match find_setting(program, &written.name) {
            Ok(key) => key,
            Err(reason) => {
                errors.push(Diagnostic::new(not_settable(&found, &reason), written.span));
                continue;
            }
        };

        if let Some(earlier) = set.get(&key) {
            let message = format!(
                "{} again: it's already set as `{}`, so give it one value",
                found.sets(),
                earlier.setting.name.name
            );

            errors.push(Diagnostic::new(message, written.span));
            continue;
        }

        set.insert(key, found);
    }

    for ((context, name), found) in &set {
        let Some(constant) = (program.contexts.get_mut(context))
            .and_then(|context| context.consts.iter_mut().find(|c| c.name.name == *name))
        else {
            continue;
        };

        constant.value = literal(&found.setting, &constant.value);
    }

    (set, errors)
}

/// Every constant some target in croft.toml sets, by context and name. A
/// name that isn't one a target can set is left out: checking that target
/// reports it.
pub(crate) fn set_by_targets(program: &Program) -> HashSet<(String, String)> {
    let Some(manifest) = &program.manifest else {
        return HashSet::new();
    };

    (manifest.targets.iter())
        .flat_map(|target| &target.constants)
        .filter_map(|setting| find_setting(program, &setting.name.name).ok())
        .collect()
}

/// The value croft.toml gives as an expression, written where croft.toml
/// has it, in place of `written`. It keeps `written`'s id, so nothing else
/// in the program shares it.
fn literal(setting: &ConstantSetting, written: &Expr) -> Expr {
    let kind = match &setting.value {
        SettingValue::Int(number) => ExprKind::Int(*number),
        SettingValue::Bool(value) => ExprKind::Bool(*value),
        SettingValue::Text(text) => ExprKind::String(text.clone()),
    };

    Expr {
        kind,
        span: setting.value_span,
        id: written.id,
    }
}

/// The message for a name that isn't a constant the target can set.
fn not_settable(found: &TargetConstant, reason: &NotSettable) -> String {
    let sets = found.sets();

    match reason {
        NotSettable::NotExported { context, name } => format!(
            "{sets}, but `{}` doesn't export `{name}`, so croft.toml can't change it",
            last_context(context)
        ),
        NotSettable::SeveralExport { contexts } => {
            let (last, rest) = contexts.split_last().expect("two or more contexts");
            let quoted: Vec<String> = rest.iter().map(|c| format!("`{c}`")).collect();
            let name = &found.setting.name.name;

            format!(
                "{sets}, but {} and `{last}` both export a constant by that name. Write which one you mean, such as `\"{last}.{name}\"`.",
                quoted.join(", ")
            )
        }
        NotSettable::Unknown {
            nearest: Some(nearest),
        } => format!(
            "{sets}, but no module exports a constant by that name. Did you mean `{}`?",
            as_key(nearest)
        ),
        NotSettable::Unknown { nearest: None } => {
            format!("{sets}, but no module exports a constant by that name")
        }
    }
}

/// A constant's name as croft.toml writes it as a key: a bare name as it
/// is, and one with dots in quotes, so TOML doesn't read them as tables.
fn as_key(name: &str) -> String {
    match name.contains('.') {
        true => format!("\"{name}\""),
        false => name.to_string(),
    }
}

/// The context's own name, without its package: `Screen` for
/// `Air.Screen`, as its own `export` line is written.
fn last_context(context: &str) -> &str {
    context.rsplit_once('.').map_or(context, |(_, last)| last)
}

/// The context and name of the constant `written` names in
/// `[target.<name>.constants]`, or why it isn't one a target can set.
pub(crate) fn find_setting(
    program: &Program,
    written: &str,
) -> Result<(String, String), NotSettable> {
    let unknown = || NotSettable::Unknown {
        nearest: nearest(program, written),
    };

    if let Some((context_name, name)) = written.rsplit_once('.') {
        // A standard module's constant is set only by its full name, such
        // as `std.console.TEXT_LENGTH`.
        let Some(context) = program.contexts.get(context_name) else {
            return Err(unknown());
        };

        if !context.consts.iter().any(|c| c.name.name == name) {
            return Err(unknown());
        }

        if !exports(context, name) {
            return Err(NotSettable::NotExported {
                context: context_name.to_string(),
                name: name.to_string(),
            });
        }

        return Ok((context_name.to_string(), name.to_string()));
    }

    let declaring: Vec<&Context> = (program.contexts.values())
        .filter(|context| can_set_in(context) && context.package().is_none())
        .filter(|context| context.consts.iter().any(|c| c.name.name == written))
        .collect();

    let exporting: Vec<&Context> = (declaring.iter().copied())
        .filter(|context| exports(context, written))
        .collect();

    match (exporting.as_slice(), declaring.first()) {
        ([only], _) => Ok((only.name.name.clone(), written.to_string())),
        ([], Some(context)) => Err(NotSettable::NotExported {
            context: context.name.name.clone(),
            name: written.to_string(),
        }),
        ([], None) => Err(unknown()),
        (several, _) => Err(NotSettable::SeveralExport {
            contexts: several.iter().map(|c| c.name.name.clone()).collect(),
        }),
    }
}

/// Whether a target can set constants of `context` by their names alone:
/// one of the program's own or a package's. A standard module's are set by
/// their full names, or through the target's own settings, such as
/// `body_length`.
fn can_set_in(context: &Context) -> bool {
    !context.is_standard
}

/// Whether `context`'s `export` lists `name`.
fn exports(context: &Context, name: &str) -> bool {
    (context.exports.iter()).any(|path| path.segments.len() == 1 && path.segments[0].name == name)
}

/// Each name a target can write in `[target.<name>.constants]`: every
/// exported constant with its context in front, and the program's own by
/// their bare names too.
fn settable_names(program: &Program) -> Vec<String> {
    let mut names = Vec::new();

    for context in program.contexts.values().filter(|c| can_set_in(c)) {
        for constant in &context.consts {
            let name = &constant.name.name;

            if !exports(context, name) {
                continue;
            }

            names.push(format!("{}.{name}", context.name.name));

            if context.package().is_none() {
                names.push(name.clone());
            }
        }
    }

    names
}

/// The name a target can set that `written` most likely meant: a
/// package's constant with the same last part, since a bare name only
/// reaches the program's own, or else the one fewest edits away, if it's
/// close enough.
fn nearest(program: &Program, written: &str) -> Option<String> {
    let names = settable_names(program);
    let last = written.rsplit('.').next().unwrap_or(written);

    let same_last =
        (names.iter()).find(|name| name.contains('.') && name.rsplit('.').next() == Some(last));

    if let Some(name) = same_last.filter(|name| *name != written) {
        return Some(name.clone());
    }

    // Judged by the constant's own name, so a long context doesn't let a
    // far one through.
    let lower = written.to_lowercase();
    let allowed = (last.chars().count() / 3).max(1);

    (names.into_iter())
        .map(|name| (edit_distance(&lower, &name.to_lowercase()), name))
        .filter(|(distance, _)| *distance <= allowed)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name)
}

/// The value each target in croft.toml gives the constant `name` of
/// `context`, in the order croft.toml lists the targets, for the editor to
/// show beside the value written in the code.
pub fn target_values(program: &Program, context: &str, name: &str) -> Vec<(String, SettingValue)> {
    let Some(manifest) = &program.manifest else {
        return Vec::new();
    };

    let mut targets: Vec<_> = manifest.targets.iter().collect();
    targets.sort_by_key(|target| (target.name.span.line, target.name.span.column));

    let mut values = Vec::new();

    for target in targets {
        let setting = (target.constants.iter()).find(|setting| {
            find_setting(program, &setting.name.name).is_ok_and(|(c, n)| c == context && n == name)
        });

        if let Some(setting) = setting {
            values.push((target.name.name.clone(), setting.value.clone()));
        }
    }

    values
}

//! Naming the standard context a misspelt one meant, such as `std.time` for
//! `std.tiem`, by counting the edits between them.

use super::STANDARD_CONTEXTS;

/// The prefix every standard context's name starts with.
const STANDARD_PREFIX: &str = "std.";

/// Every standard context, built in or written in Croft, sorted by name.
pub fn standard_context_names() -> Vec<&'static str> {
    let built_in = STANDARD_CONTEXTS.iter().map(|(name, _)| *name);
    let written = croft_std::CONTEXTS.iter().map(|context| context.name);

    let mut names: Vec<&'static str> = built_in.chain(written).collect();

    names.sort_unstable();
    names.dedup();

    names
}

/// Why a dotted name that starts with `std.` names no standard context, such
/// as `std.tiem.Date`, suggesting the closest one or listing them all when
/// none is close. `is_context` says whether the program has a context of
/// that name, so a context it declares itself is never reported. `None`
/// when the name doesn't start with `std.`, or a standard or declared
/// context is in front of it.
pub fn wrong_standard_context_message(
    text: &str,
    is_context: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(old) = text.strip_prefix("Std.") {
        let module = old.split('.').next().unwrap_or_default().to_lowercase();
        return Some(format!(
            "standard modules are written in lowercase now: `{STANDARD_PREFIX}{module}`"
        ));
    }

    let rest = text.strip_prefix(STANDARD_PREFIX)?;
    let written = rest.split('.').next().filter(|part| !part.is_empty())?;

    let names = standard_context_names();

    let segments: Vec<&str> = text.split('.').collect();
    let has_context = (2..=segments.len())
        .map(|end| segments[..end].join("."))
        .any(|context| names.contains(&context.as_str()) || is_context(&context));

    if has_context {
        return None;
    }

    let context = format!("{STANDARD_PREFIX}{written}");

    if let Some(closest) = closest_context(written, &names) {
        return Some(format!(
            "there's no standard module `{context}`; did you mean `{closest}`?"
        ));
    }

    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    let (last, rest) = quoted.split_last()?;

    Some(format!(
        "there's no standard module `{context}`; the standard modules are {} and {last}",
        rest.join(", ")
    ))
}

/// The standard context whose name after `std.` is fewest edits from
/// `written`, ignoring case, if one is close enough to be what was meant:
/// one edit for a short name, and one more for every three letters after
/// the first three.
fn closest_context(written: &str, names: &[&'static str]) -> Option<&'static str> {
    let written = written.to_lowercase();
    let allowed = (written.chars().count() / 3).max(1);

    let distances = names.iter().filter_map(|name| {
        let part = name.strip_prefix(STANDARD_PREFIX)?.to_lowercase();
        Some((edit_distance(&written, &part), *name))
    });

    distances
        .filter(|(distance, _)| *distance <= allowed)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name)
}

/// The fewest single letter insertions, deletions, substitutions and swaps
/// of two neighbouring letters that turn `from` into `to`.
pub(crate) fn edit_distance(from: &str, to: &str) -> usize {
    let from: Vec<char> = from.chars().collect();
    let to: Vec<char> = to.chars().collect();

    let mut rows = vec![vec![0; to.len() + 1]; from.len() + 1];

    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }

    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }

    for i in 1..=from.len() {
        for j in 1..=to.len() {
            let cost = usize::from(from[i - 1] != to[j - 1]);

            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + cost);

            let swapped = i > 1 && j > 1 && from[i - 1] == to[j - 2] && from[i - 2] == to[j - 1];

            if swapped {
                best = best.min(rows[i - 2][j - 2] + 1);
            }

            rows[i][j] = best;
        }
    }

    rows[from.len()][to.len()]
}

#[cfg(test)]
mod tests {
    use super::edit_distance;

    #[test]
    fn counts_a_swap_of_two_neighbouring_letters_as_one_edit() {
        assert_eq!(edit_distance("tiem", "time"), 1);
    }

    #[test]
    fn counts_insertions_deletions_and_substitutions() {
        assert_eq!(edit_distance("txt", "text"), 1);
        assert_eq!(edit_distance("texts", "text"), 1);
        assert_eq!(edit_distance("tent", "text"), 1);
        assert_eq!(edit_distance("", "time"), 4);
        assert_eq!(edit_distance("calendar", "time"), 7);
    }
}

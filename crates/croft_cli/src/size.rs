//! `croft size`: checks a project, then prints how much memory its types and
//! functions take on one target, as tables.

use croft_codegen::{Capacities, SizeReport};

use crate::compile::{choose_target, parse_arguments};
use crate::load_and_check;
use crate::style::Style;
use crate::table::{Align, Table};

/// How many sizes a `Length` asks for are listed one by one before they're
/// summed up as a count and a range.
const SIZES_LISTED: usize = 4;

/// `croft size`: prints the report for one target.
pub fn size(arguments: &[String]) -> Result<(), String> {
    let (path, target) = parse_arguments(arguments)?;
    let (_, program) = load_and_check(&path)?;
    let target = choose_target(&program, target, &path)?;
    let report = croft_codegen::size_report(&program, &target)?;

    print!("{}", render(&report, Style::for_stdout()));

    Ok(())
}

/// The report as text: a title, then a table for each part, each part
/// after a blank line.
pub fn render(report: &SizeReport, style: Style) -> String {
    let mut parts = vec![title(report, style)];

    if !report.types.is_empty() {
        parts.push(types(report, style));
    }

    if !report.frames.is_empty() {
        parts.push(frames(report, style));
    }

    parts.push(capacities(report, style));

    if !report.unranged_numbers.is_empty() {
        parts.push(unranged_numbers(report, style));
    }

    parts.join("\n")
}

/// The target, and the memory layout the sizes are worked out for.
fn title(report: &SizeReport, style: Style) -> String {
    let pointers = format!("{}-byte pointers", report.pointer_size);

    let padding = match (report.alignment, report.struct_alignment) {
        (1, 1) => "no padding".to_string(),
        (1, structs) => format!("structs aligned to {structs} bytes"),
        (values, 1) => format!("values aligned to {values} bytes"),
        (values, structs) => format!("values aligned to {values} bytes, structs to {structs}"),
    };

    format!(
        "Sizes for {}, in bytes\n{}\n",
        style.name(&report.target),
        style.dim(&format!(
            "{pointers}, {padding} (pointer_size, alignment and struct_alignment in croft.toml)."
        ))
    )
}

/// Each aggregate, entity and value, with what a stored aggregate takes
/// when the program has any.
fn types(report: &SizeReport, style: Style) -> String {
    let stored = report.types.iter().any(|ty| ty.stored.is_some());

    let mut columns = vec![("Types", Align::Left), ("In memory", Align::Right)];

    if stored {
        columns.push(("Stored", Align::Right));
    }

    let mut table = Table::new(&columns);

    for ty in &report.types {
        let mut cells = vec![ty.name.clone(), ty.in_memory.to_string()];
        cells.extend(ty.stored.map(|bytes| bytes.to_string()));
        table.row(cells);
    }

    table.render(style)
}

/// The functions whose own variables take the most stack.
fn frames(report: &SizeReport, style: Style) -> String {
    let mut table = Table::new(&[
        ("Largest stack frames", Align::Left),
        ("Bytes", Align::Right),
    ]);

    for frame in &report.frames {
        table.row(vec![frame.function.clone(), frame.bytes.to_string()]);
    }

    table.render(style)
        + &style.dim("Counts each function's own variables, not those of the functions it calls.")
        + "\n"
}

/// How much strings, `Bytes` and lists hold, with no `Length` and with one.
fn capacities(report: &SizeReport, style: Style) -> String {
    let mut table = Table::new(&[
        ("Capacity", Align::Left),
        ("No Length", Align::Right),
        ("In memory", Align::Right),
        ("With a Length", Align::Left),
    ]);

    table.row(capacity_row("String, characters", &report.strings));

    if let Some(bytes) = &report.bytes {
        table.row(capacity_row("Bytes, values", bytes));
    }

    for (list, capacities) in &report.lists {
        table.row(capacity_row(&format!("{list}, items"), capacities));
    }

    table.render(style)
        + &style.dim("With no Length, a string holds strings_length and a Bytes bytes_length, from croft.toml.")
        + "\n"
}

/// One row of the capacity table: what one with no `Length` holds and the
/// bytes it takes, and the sizes a `Length` asks for.
fn capacity_row(name: &str, capacities: &Capacities) -> Vec<String> {
    let sized = &capacities.sized;

    let with_length = match (sized.first(), sized.last()) {
        (Some(least), Some(most)) if sized.len() > SIZES_LISTED => {
            format!("{} sizes, {least} to {most}", sized.len())
        }
        _ => (sized.iter().map(i64::to_string))
            .collect::<Vec<_>>()
            .join(", "),
    };

    vec![
        name.to_string(),
        capacities.default.to_string(),
        capacities.default_bytes.to_string(),
        with_length,
    ]
}

/// Whole-number fields that a `Range` would shrink.
fn unranged_numbers(report: &SizeReport, style: Style) -> String {
    let mut table = Table::new(&[("Int fields with no Range", Align::Left)]);

    for field in &report.unranged_numbers {
        table.row(vec![field.clone()]);
    }

    table.render(style) + &style.dim("Each takes 4 bytes. Range(0, 255) makes one take 1.") + "\n"
}

/// Tests for printing the report.
#[cfg(test)]
mod tests {
    use croft_codegen::{Capacities, FrameSize, SizeReport, TypeSize};

    use super::render;
    use crate::style::Style;

    /// A report for a small shop on an Atari ST.
    fn report() -> SizeReport {
        SizeReport {
            target: "atari_st".to_string(),
            pointer_size: 4,
            alignment: 2,
            struct_alignment: 2,
            types: vec![
                TypeSize {
                    name: "Shop.Shelf".to_string(),
                    in_memory: 1200,
                    stored: Some(904),
                },
                TypeSize {
                    name: "Shop.Price".to_string(),
                    in_memory: 4,
                    stored: None,
                },
            ],
            frames: vec![FrameSize {
                function: "Shop_restock".to_string(),
                bytes: 2410,
            }],
            strings: Capacities {
                default: 32,
                default_bytes: 34,
                sized: vec![11, 24, 40, 60, 2000],
            },
            bytes: None,
            lists: vec![(
                "List<Shop.Item>".to_string(),
                Capacities {
                    default: 16,
                    default_bytes: 66,
                    sized: vec![20],
                },
            )],
            unranged_numbers: vec!["Till.cash".to_string()],
        }
    }

    /// Each part is a table under a header row, numbers on the right, with
    /// a short note where the numbers need one.
    #[test]
    fn prints_each_part_as_a_table() {
        let expected = "\
Sizes for atari_st, in bytes
4-byte pointers, values aligned to 2 bytes, structs to 2 (pointer_size, alignment and struct_alignment in croft.toml).

Types        In memory   Stored
Shop.Shelf        1200      904
Shop.Price           4

Largest stack frames   Bytes
Shop_restock            2410
Counts each function's own variables, not those of the functions it calls.

Capacity                 No Length   In memory   With a Length
String, characters              32          34   5 sizes, 11 to 2000
List<Shop.Item>, items          16          66   20
With no Length, a string holds strings_length and a Bytes bytes_length, from croft.toml.

Int fields with no Range
Till.cash
Each takes 4 bytes. Range(0, 255) makes one take 1.
";

        assert_eq!(render(&report(), Style::plain()), expected);
    }
}

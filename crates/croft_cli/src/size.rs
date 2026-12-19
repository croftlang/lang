//! `croft size`: checks a project, then prints how much memory the whole
//! program and its types and functions take on one target, as tables.

use croft_codegen::{Capacities, SizeHint, SizeReport, Stack};

use crate::compile::{choose_target, parse_arguments, write_c};
use crate::load_and_check;
use crate::measure::{measure, Built};
use crate::stack::{self, StackLimit};
use crate::style::Style;
use crate::table::{Align, Table};

/// How many sizes a `Length` asks for are listed one by one before they're
/// summed up as a count and a range.
const SIZES_LISTED: usize = 4;

/// How many size hints are listed before the rest are only counted.
const HINTS_LISTED: usize = 20;

/// What the target says about the whole program, from `croft.toml`, and
/// what building it there measured.
pub struct Whole {
    /// The target's `cc`, if it has one.
    pub cc: Option<String>,
    /// What building with `cc` measured.
    pub built: Option<Built>,
    /// The target's `memory`, if it has one.
    pub memory: Option<u32>,
    /// The bytes the target's stack may take.
    pub stack: StackLimit,
}

/// `croft size`: prints the report for one target.
pub fn size(arguments: &[String]) -> Result<(), String> {
    let (path, target) = parse_arguments(arguments)?;
    let (project, checked) = load_and_check(&path)?;
    let target = choose_target(&checked, target, &path)?;

    // Sized as the target builds it, with the constants it sets.
    let for_target = match crate::targets::target_program(&checked, &target) {
        Ok(for_target) => for_target,
        Err(errors) => {
            let diagnostics: Vec<croft_syntax::Diagnostic> = (errors.into_iter())
                .filter_map(|error| Some(croft_syntax::Diagnostic::new(error.message, error.span?)))
                .collect();

            crate::diagnostics::print_diagnostics(&project, &diagnostics);
            return Err(String::new());
        }
    };

    let program = for_target.program();

    let report = croft_codegen::size_report(program, &target)?;
    let hints = croft_codegen::size_hints(program, &target)?;

    let config = (program.manifest.as_ref()).and_then(|manifest| manifest.target(&target));
    let cc = config.and_then(|config| config.cc.clone());
    let memory = config.and_then(|config| config.memory);

    let built = match &cc {
        Some(cc) => Some(measure(&write_c(&path, Some(target.clone()))?, cc)?),
        None => None,
    };

    let whole = Whole {
        cc,
        built,
        memory,
        stack: StackLimit::of(config),
    };

    print!("{}", render(&report, &whole, &hints, Style::for_stdout()));

    // Failing when the program doesn't fit lets a CI job catch it.
    fits(&report, &whole, &target)
}

/// Whether the program's deepest stack fits the target's stack, and the
/// whole program its `memory`, when it has one. A stack with no limit can't
/// fit any memory, so it fails too, naming the functions that call round in
/// a loop.
fn fits(report: &SizeReport, whole: &Whole, target: &str) -> Result<(), String> {
    stack::fits(&report.stack, whole.stack, target)?;

    let Some(memory) = whole.memory.map(i64::from) else {
        return Ok(());
    };

    if let Stack::Recursive { calls } = &report.stack {
        let calls: Vec<String> = calls.iter().map(|call| format!("`{call}`")).collect();

        return Err(format!(
            "the program's stack on `{target}` has no limit, so it can't be checked against its \
             memory of {memory}, since these calls go round in a loop: {}. Write it as a loop \
             instead, so the stack has a size",
            calls.join(" > ")
        ));
    }

    let total = total(report, whole);

    if total > memory {
        return Err(format!(
            "the program takes {total} bytes on `{target}`, {} more than its memory of {memory}",
            total - memory
        ));
    }

    Ok(())
}

/// The bytes the whole program takes: its code and static data, measured
/// by building when the target has `cc`, plus its deepest stack, when that
/// has a limit.
fn total(report: &SizeReport, whole: &Whole) -> i64 {
    let stored = match &whole.built {
        Some(built) => built.code + built.data + built.bss,
        None => report.static_data,
    };

    let stack = match &report.stack {
        Stack::Deepest { bytes, .. } => *bytes,
        Stack::Recursive { .. } => 0,
    };

    stored + stack
}

/// The report as text: a title, then a table for each part, each part
/// after a blank line.
pub fn render(report: &SizeReport, whole: &Whole, hints: &[SizeHint], style: Style) -> String {
    let mut parts = vec![title(report, style), program(report, whole, style)];

    if !report.types.is_empty() {
        parts.push(types(report, style));
    }

    if !report.frames.is_empty() {
        parts.push(frames(report, style));
    }

    if !report.static_values.is_empty() {
        parts.push(static_values(report, style));
    }

    parts.push(capacities(report, style));

    if !hints.is_empty() {
        parts.push(size_hints(report, whole, hints, style));
    }

    parts.join("\n")
}

/// The target, and the memory layout the sizes are worked out for.
fn title(report: &SizeReport, style: Style) -> String {
    format!(
        "Sizes for {}, in bytes\n{}\n",
        style.name(&report.target),
        style.dim(&layout_note(report))
    )
}

/// The memory layout the sizes are worked out for, and where it comes
/// from: the target's compiler, croft.toml, or a Z80's when Croft doesn't
/// know the compiler.
fn layout_note(report: &SizeReport) -> String {
    let pointers = format!("{}-byte pointers", report.pointer_size);

    let padding = match (report.alignment, report.struct_alignment) {
        (1, 1) => "no padding".to_string(),
        (1, structs) => format!("structs aligned to {structs} bytes"),
        (values, 1) => format!("values aligned to {values} bytes"),
        (values, structs) => format!("values aligned to {values} bytes, structs to {structs}"),
    };

    let layout = format!("{pointers}, {padding}");
    let source = &report.layout_source;

    let compiler = match &source.compiler {
        Some(compiler) => format!("the compiler `{compiler}`"),
        None => "the default compiler, `cc`".to_string(),
    };

    let change = "You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.";
    let unknown = format!("Croft doesn't know how {compiler} lays out memory");

    // The settings croft.toml writes, as words: `pointer_size` is the
    // pointer size.
    let written: Vec<String> = (source.written.iter())
        .map(|setting| setting.replace('_', " "))
        .collect();

    let set = match written.as_slice() {
        [one] => format!("The {one} is set in croft.toml"),
        [first, second] => format!("The {first} and {second} are set in croft.toml"),
        _ => String::new(),
    };

    match (written.len(), source.known) {
        (3, _) => format!("{layout}, as set in croft.toml."),
        (0, true) => format!("{layout}, from {compiler}. {change}"),
        (0, false) => format!("{layout}. {unknown}, so it assumes a Z80's layout. {change}"),
        (_, true) => format!("{layout}. {set}, and the rest comes from {compiler}."),
        (_, false) => format!("{layout}. {set}. {unknown}, so the rest is a Z80's."),
    }
}

/// The memory the whole program takes: its code, its static data and its
/// deepest stack, added up and set against the target's `memory`.
fn program(report: &SizeReport, whole: &Whole, style: Style) -> String {
    let mut table = Table::new(&[("Program", Align::Left), ("Bytes", Align::Right)]);
    let mut notes = Vec::new();
    let mut left_out = Vec::new();
    let total = total(report, whole);

    match (&whole.built, &whole.cc) {
        (Some(built), Some(cc)) => {
            table.row(vec!["Code".to_string(), built.code.to_string()]);
            table.row(vec![
                "Static data".to_string(),
                (built.data + built.bss).to_string(),
            ]);
            notes.push(format!(
                "Code and static data are measured by building with `{cc}`, and include the C library."
            ));
        }
        _ => {
            table.row(vec!["Code".to_string(), "not built".to_string()]);
            table.row(vec![
                "Static data".to_string(),
                report.static_data.to_string(),
            ]);
            left_out.push("code");
            notes.push("Code isn't measured until you set cc in croft.toml. Static data here doesn't include the C library.".to_string());
        }
    }

    match &report.stack {
        Stack::Deepest { bytes, calls, .. } => {
            table.row(vec!["Deepest stack".to_string(), bytes.to_string()]);

            if !calls.is_empty() {
                notes.push(format!(
                    "Deepest stack: {}. It counts the variables in each function, but not return addresses.",
                    calls.join(" > ")
                ));
            }
        }
        Stack::Recursive { calls } => {
            table.row(vec!["Deepest stack".to_string(), "no limit".to_string()]);
            left_out.push("stack");
            notes.push(format!(
                "These calls go round in a loop, so the stack has no limit: {}.",
                calls.join(" > ")
            ));
        }
    }

    let mut total_name = "Total".to_string();

    if !left_out.is_empty() {
        total_name = format!("Total, without {}", left_out.join(" or "));
    }

    table.row(vec![total_name, total.to_string()]);

    match whole.memory {
        Some(memory) => {
            let memory = i64::from(memory);
            table.row(vec!["Memory".to_string(), memory.to_string()]);

            if total > memory {
                table.row(vec!["Over by".to_string(), (total - memory).to_string()]);
            } else {
                table.row(vec!["Free".to_string(), (memory - total).to_string()]);
            }
        }
        None => notes.push("Set memory in croft.toml to check the program fits.".to_string()),
    }

    // A target whose memory is smaller than the default stack is limited by
    // its memory, so the default stack would only be a misleading number.
    let memory_limits_stack = (whole.memory).is_some_and(|memory| memory <= whole.stack.bytes);

    if whole.stack.set || !memory_limits_stack {
        let most = i64::from(whole.stack.bytes);
        table.row(vec!["Stack".to_string(), most.to_string()]);

        if let Stack::Deepest { bytes, .. } = &report.stack {
            match *bytes > most {
                true => table.row(vec![
                    "Stack over by".to_string(),
                    (bytes - most).to_string(),
                ]),
                false => table.row(vec!["Stack free".to_string(), (most - bytes).to_string()]),
            }
        }

        if !whole.stack.set {
            notes.push(
                "This target doesn't set stack in croft.toml, so Stack is the default.".to_string(),
            );
        }
    }

    let notes: String = (notes.iter()).map(|note| style.dim(note) + "\n").collect();

    table.render(style) + &notes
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
        + &style.dim(
            "Each frame is one function's variables. It doesn't include the functions it calls.",
        )
        + "\n"
}

/// The values kept in static storage rather than on the stack, which
/// Static data counts.
fn static_values(report: &SizeReport, style: Style) -> String {
    let mut table = Table::new(&[
        ("Largest static values", Align::Left),
        ("Function", Align::Left),
        ("Bytes", Align::Right),
    ]);

    for value in &report.static_values {
        table.row(vec![
            value.holds.clone(),
            value.function.clone(),
            value.bytes.to_string(),
        ]);
    }

    table.render(style)
        + &style.dim(
            "Lengths on this target are 32 bits, so a value over 64 KiB is kept in static storage instead of on the stack. Static data counts these, and the stack doesn't.",
        )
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
        + &style.dim("A string with no Length holds strings_length characters, and a Bytes holds bytes_length values. Both are set in croft.toml.")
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

/// Each size hint for the target, most saved first, after those that keep
/// a value whole: where to write it, what it saves and the text to write.
fn size_hints(report: &SizeReport, whole: &Whole, hints: &[SizeHint], style: Style) -> String {
    let noted = hints.iter().any(|hint| !hint.notes.is_empty());

    let mut columns = vec![
        ("Size hints", Align::Left),
        ("Saves", Align::Right),
        ("Write", Align::Left),
    ];

    if noted {
        columns.push(("Note", Align::Left));
    }

    let mut table = Table::new(&columns);

    for hint in hints.iter().take(HINTS_LISTED) {
        let mut cells = vec![
            hint.place.clone(),
            hint.saves.to_string(),
            hint.write.clone(),
        ];

        if noted {
            cells.push(hint.notes.join(", "));
        }

        table.row(cells);
    }

    if hints.len() > HINTS_LISTED {
        let mut cells = vec![format!("... {} more", hints.len() - HINTS_LISTED)];
        cells.resize(columns.len(), String::new());
        table.row(cells);
    }

    // A setting saves bytes in the same values as the fields kept in its
    // size, so it isn't counted again.
    let saved: i64 = (hints.iter())
        .filter(|hint| !hint.is_setting())
        .map(|hint| hint.saves.max(0))
        .sum();

    let room = match whole.memory.map(i64::from) {
        Some(memory) if memory >= total(report, whole) => {
            format!(" ({} free now)", memory - total(report, whole))
        }
        Some(memory) => format!(" (over by {} now)", total(report, whole) - memory),
        None => String::new(),
    };

    let notes = [
        format!(
            "Size hints would save about {saved} bytes on {}{room}.",
            report.target
        ),
        "For fields and results, Saves is the bytes saved in each value. For settings, it's the whole program.".to_string(),
    ];

    let notes: String = (notes.iter()).map(|note| style.dim(note) + "\n").collect();

    table.render(style) + &notes
}

/// Tests for printing the report.
#[cfg(test)]
mod tests {
    use croft_analysis::manifest::LayoutSource;
    use croft_codegen::{Capacities, FrameSize, SizeReport, Stack, StaticValue, TypeSize};

    use super::{fits, render, Whole};
    use crate::measure::Built;
    use crate::stack::StackLimit;
    use crate::style::Style;

    /// A report for a small shop on an Atari ST.
    fn report() -> SizeReport {
        SizeReport {
            target: "atari_st".to_string(),
            pointer_size: 4,
            alignment: 2,
            struct_alignment: 2,
            layout_source: LayoutSource {
                compiler: Some("m68k-atari-mint-gcc".to_string()),
                known: true,
                written: vec!["pointer_size", "alignment", "struct_alignment"],
            },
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
            static_data: 340,
            static_values: Vec::new(),
            large_copies: Vec::new(),
            stack: Stack::Deepest {
                bytes: 2416,
                calls: vec!["main".to_string(), "Shop_restock".to_string()],
                largest: Some(FrameSize {
                    function: "Shop_restock".to_string(),
                    bytes: 2410,
                }),
                inferred: None,
            },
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
        }
    }

    /// The target's `cc`, built, and `memory`.
    fn built(memory: u32) -> Whole {
        Whole {
            cc: Some("m68k-atari-mint-gcc".to_string()),
            built: Some(Built {
                code: 20000,
                data: 1000,
                bss: 3000,
            }),
            memory: Some(memory),
            stack: StackLimit {
                bytes: 4096,
                set: true,
            },
        }
    }

    /// Each part is a table under a header row, numbers on the right, with
    /// a short note where the numbers need one.
    #[test]
    fn prints_each_part_as_a_table() {
        let expected = "\
Sizes for atari_st, in bytes
4-byte pointers, values aligned to 2 bytes, structs to 2, as set in croft.toml.

Program         Bytes
Code            20000
Static data      4000
Deepest stack    2416
Total           26416
Memory          30000
Free             3584
Stack            4096
Stack free       1680
Code and static data are measured by building with `m68k-atari-mint-gcc`, and include the C library.
Deepest stack: main > Shop_restock. It counts the variables in each function, but not return addresses.

Types        In memory   Stored
Shop.Shelf        1200      904
Shop.Price           4

Largest stack frames   Bytes
Shop_restock            2410
Each frame is one function's variables. It doesn't include the functions it calls.

Capacity                 No Length   In memory   With a Length
String, characters              32          34   5 sizes, 11 to 2000
List<Shop.Item>, items          16          66   20
A string with no Length holds strings_length characters, and a Bytes holds bytes_length values. Both are set in croft.toml.
";

        assert_eq!(
            render(&report(), &built(30000), &[], Style::plain()),
            expected
        );
    }

    /// A program larger than the target's `memory` says by how much.
    /// The line under the title says where the layout comes from: the
    /// target's compiler, croft.toml, or a Z80's when Croft doesn't know
    /// the compiler.
    #[test]
    fn says_where_the_memory_layout_comes_from() {
        let layouts = [
            (
                (8, 8, 1),
                None,
                true,
                vec![],
                "8-byte pointers, values aligned to 8 bytes, from the default compiler, `cc`. You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.",
            ),
            (
                (4, 2, 2),
                Some("m68k-atari-mint-gcc"),
                true,
                vec![],
                "4-byte pointers, values aligned to 2 bytes, structs to 2, from the compiler `m68k-atari-mint-gcc`. You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.",
            ),
            (
                (2, 1, 1),
                Some("zcc"),
                true,
                vec![],
                "2-byte pointers, no padding, from the compiler `zcc`. You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.",
            ),
            (
                (8, 2, 2),
                Some("m68k-atari-mint-gcc"),
                true,
                vec!["pointer_size"],
                "8-byte pointers, values aligned to 2 bytes, structs to 2. The pointer size is set in croft.toml, and the rest comes from the compiler `m68k-atari-mint-gcc`.",
            ),
            (
                (8, 8, 1),
                None,
                true,
                vec!["pointer_size", "alignment"],
                "8-byte pointers, values aligned to 8 bytes. The pointer size and alignment are set in croft.toml, and the rest comes from the default compiler, `cc`.",
            ),
            (
                (2, 1, 1),
                Some("vbcc"),
                false,
                vec![],
                "2-byte pointers, no padding. Croft doesn't know how the compiler `vbcc` lays out memory, so it assumes a Z80's layout. You can change the layout with pointer_size, alignment and struct_alignment in croft.toml.",
            ),
            (
                (4, 1, 1),
                Some("vbcc"),
                false,
                vec!["pointer_size"],
                "4-byte pointers, no padding. The pointer size is set in croft.toml. Croft doesn't know how the compiler `vbcc` lays out memory, so the rest is a Z80's.",
            ),
        ];

        for ((pointer_size, alignment, struct_alignment), compiler, known, written, expected) in
            layouts
        {
            let mut report = report();
            report.pointer_size = pointer_size;
            report.alignment = alignment;
            report.struct_alignment = struct_alignment;
            report.layout_source = LayoutSource {
                compiler: compiler.map(str::to_string),
                known,
                written,
            };

            let printed = render(&report, &built(30000), &[], Style::plain());

            assert_eq!(printed.lines().nth(1), Some(expected));
        }
    }

    #[test]
    fn says_how_far_a_program_is_over_its_memory() {
        let printed = render(&report(), &built(26000), &[], Style::plain());

        assert!(printed.contains("Memory          26000\nOver by           416\n"));
    }

    /// With no `cc`, the code isn't measured and the total says it leaves
    /// it out; with no `memory`, there's nothing to set it against.
    #[test]
    fn says_what_the_total_leaves_out() {
        let whole = Whole {
            cc: None,
            built: None,
            memory: None,
            stack: StackLimit {
                bytes: 1 << 20,
                set: false,
            },
        };

        let mut report = report();
        report.stack = Stack::Recursive {
            calls: vec!["Shop_count".to_string(), "Shop_count".to_string()],
        };

        let printed = render(&report, &whole, &[], Style::plain());

        let expected = "\
Program                            Bytes
Code                           not built
Static data                          340
Deepest stack                   no limit
Total, without code or stack         340
Stack                            1048576
Code isn't measured until you set cc in croft.toml. Static data here doesn't include the C library.
These calls go round in a loop, so the stack has no limit: Shop_count > Shop_count.
Set memory in croft.toml to check the program fits.
This target doesn't set stack in croft.toml, so Stack is the default.
";

        assert!(printed.contains(expected), "{printed}");
    }

    /// A target with a `memory` smaller than the default stack and no
    /// `stack` of its own, such as a Spectrum, shows no Stack rows: its
    /// memory is the limit, and the default would only mislead.
    #[test]
    fn shows_no_stack_rows_where_memory_is_the_limit() {
        let mut whole = built(32000);
        whole.stack = StackLimit {
            bytes: 1 << 20,
            set: false,
        };

        let printed = render(&report(), &whole, &[], Style::plain());

        assert!(printed.contains("Free             5584\n"), "{printed}");
        assert!(!printed.contains("Stack  "), "{printed}");
        assert!(!printed.contains("Stack free"), "{printed}");
        assert!(!printed.contains("so Stack is the default"), "{printed}");
    }

    /// `croft check` stops a function calling itself before the report is
    /// made, but a stack with no limit still can't fit a target's `memory`,
    /// so `fits` fails on one, naming the calls in order.
    #[test]
    fn fails_when_a_target_with_memory_has_a_stack_with_no_limit() {
        let mut report = report();
        report.stack = Stack::Recursive {
            calls: vec!["Count_down".to_string(), "Count_down".to_string()],
        };

        assert_eq!(
            fits(&report, &built(32000), "small"),
            Err(
                "the program's stack on `small` has no limit, so it can't be checked against \
                 its memory of 32000, since these calls go round in a loop: `Count_down` > \
                 `Count_down`. Write it as a loop instead, so the stack has a size"
                    .to_string()
            )
        );

        let whole = Whole {
            memory: None,
            ..built(32000)
        };

        assert_eq!(fits(&report, &whole, "desktop"), Ok(()));
    }

    /// A deepest stack over the target's stack shows by how much, and
    /// `fits` fails on it even when the program fits its `memory`.
    #[test]
    fn fails_when_the_deepest_stack_is_over_the_targets_stack() {
        let whole = Whole {
            stack: StackLimit {
                bytes: 2000,
                set: true,
            },
            ..built(30000)
        };

        let printed = render(&report(), &whole, &[], Style::plain());

        assert!(
            printed.contains("Stack            2000\nStack over by     416\n"),
            "{printed}"
        );

        let message = fits(&report(), &whole, "atari_st").unwrap_err();

        assert!(
            message.starts_with(
                "the deepest stack on `atari_st` takes at least 2416 bytes, 416 more than its stack of 2000"
            ),
            "{message}"
        );
    }

    /// Values kept in static storage get a table of their own after the
    /// stack frames, saying what each holds and the function it's in.
    #[test]
    fn lists_the_values_kept_in_static_storage() {
        let report = SizeReport {
            target: "desktop".to_string(),
            static_values: vec![
                StaticValue {
                    function: "Runs_Counter_count".to_string(),
                    holds: "`counts` at runs.croft:21".to_string(),
                    bytes: 5242888,
                },
                StaticValue {
                    function: "Runs_Counter_count".to_string(),
                    holds: "a temporary".to_string(),
                    bytes: 400004,
                },
            ],
            ..report()
        };

        let printed = render(&report, &built(100_000_000), &[], Style::plain());
        let frames = printed.find("Largest stack frames").unwrap();
        let expected = "\
Largest static values       Function               Bytes
`counts` at runs.croft:21   Runs_Counter_count   5242888
a temporary                 Runs_Counter_count    400004
Lengths on this target are 32 bits, so a value over 64 KiB is kept in static storage instead of on the stack. Static data counts these, and the stack doesn't.
";

        let at = printed.find(expected).expect(&printed);
        assert!(at > frames, "{printed}");
    }
}

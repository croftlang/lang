//! The runtime a program is given: only the functions it calls. cc65 and
//! z88dk link a whole C file at once, so a function left in but never
//! called still costs memory on an 8-bit machine.

use crate::function::mentions;

/// One function of the runtime, with the comment above it.
struct Piece<'r> {
    name: &'r str,
    text: String,
}

/// The runtime functions that write to the console or read from it, where
/// what's typed is shown: the `Console` port's operations and `debug`.
const CONSOLE_FUNCTIONS: [&str; 6] = [
    "croft_console_print",
    "croft_console_write",
    "croft_console_write_bytes",
    "croft_console_print_error",
    "croft_console_read_line",
    "croft_debug_start",
];

/// What's added to the runtime of a program that never writes to the
/// console. On a Spectrum, z88dk's classic library otherwise draws its
/// console itself, with a font of its own for 64 columns, which costs about
/// 1.6 KB even when nothing is printed. Then only a failed check prints, and
/// the ROM prints it in 32 columns through `fputc_cons_rom_rst`. A program
/// whose own C prints through z88dk's console keeps it with
/// `-DCROFT_Z88DK_CONSOLE` in the target's `cc`.
const ROM_CONSOLE: &str = "
/* Nothing in this program writes to the console, so on a Spectrum a failed
   check is printed by the ROM, and z88dk's own console, which costs about
   1.6 KB, is left out. -DCROFT_Z88DK_CONSOLE keeps it. */
#if defined(__SPECTRUM) && !defined(__ROM__) && !defined(__Z88DK_NEWLIB) && !defined(CROFT_Z88DK_CONSOLE)
#pragma redirect fputc_cons=fputc_cons_rom_rst
#endif
";

/// The trimmed `runtime` with the lines that print a failed check through
/// the ROM added, when neither it nor the runtime functions `inlined` into
/// the program write to the console.
pub fn on_rom_console(runtime: String, inlined: &str) -> String {
    let prints =
        (CONSOLE_FUNCTIONS.iter()).any(|name| mentions(&runtime, name) || mentions(inlined, name));

    if prints {
        return runtime;
    }

    runtime + ROM_CONSOLE
}

/// The runtime source with every function that `program` doesn't reach,
/// directly or through other runtime functions, left out.
#[cfg(test)]
pub fn trim_runtime(runtime: &str, program: &str) -> String {
    trim_parts(&[runtime], program).remove(0)
}

/// Each part of the runtime with every function that `program` doesn't
/// reach left out. A function in one part can call one in another, so
/// what's reached is worked out over every part at once.
pub fn trim_parts(parts: &[&str], program: &str) -> Vec<String> {
    let split: Vec<(String, Vec<Piece<'_>>)> =
        parts.iter().map(|part| split_functions(part)).collect();
    let pieces: Vec<&Piece<'_>> = split.iter().flat_map(|(_, pieces)| pieces).collect();
    let mut kept = vec![false; pieces.len()];
    let mut reached = vec![program.to_string()];

    loop {
        let mut changed = false;

        for (index, piece) in pieces.iter().enumerate() {
            if !kept[index] && reached.iter().any(|text| mentions(text, piece.name)) {
                kept[index] = true;
                reached.push(piece.text.clone());
                changed = true;
            }
        }

        if !changed {
            break;
        }
    }

    let mut kept = kept.into_iter();

    split
        .iter()
        .map(|(preamble, pieces)| {
            let mut source = preamble.clone();

            for (piece, keep) in pieces.iter().zip(kept.by_ref()) {
                if keep {
                    source.push_str(&piece.text);
                }
            }

            source
        })
        .collect()
}

/// `program` and the body of each macro in `header` that it uses, such as
/// `CROFT_VIEW`, so the functions those call are kept too.
pub fn with_macros(header: &str, program: &str) -> String {
    let mut reached = program.to_string();

    for line in header.lines() {
        let Some(definition) = line.strip_prefix("#define ") else {
            continue;
        };

        let name_end = definition.find(['(', ' ']).unwrap_or(definition.len());

        if mentions(program, &definition[..name_end]) {
            reached.push('\n');
            reached.push_str(&definition[name_end..]);
        }
    }

    reached
}

/// Splits C source into what comes before the first function, and each
/// function with the comments and blank lines just above it. A function
/// starts on a line that isn't indented and opens with a name and `(`, and
/// ends at a line that is only `}`.
fn split_functions(source: &str) -> (String, Vec<Piece<'_>>) {
    let mut preamble = String::new();
    let mut pieces = Vec::new();
    let mut pending = String::new();
    let mut current: Option<(&str, String)> = None;

    for line in source.lines() {
        if let Some((name, text)) = current.as_mut() {
            text.push_str(line);
            text.push('\n');

            if line == "}" {
                pieces.push(Piece {
                    name,
                    text: std::mem::take(text),
                });

                current = None;
            }

            continue;
        }

        match function_name(line) {
            Some(name) => current = Some((name, std::mem::take(&mut pending) + line + "\n")),
            None if pieces.is_empty() && !is_comment_or_blank(line) => {
                preamble.push_str(&std::mem::take(&mut pending));
                preamble.push_str(line);
                preamble.push('\n');
            }
            None => {
                pending.push_str(line);
                pending.push('\n');
            }
        }
    }

    if pieces.is_empty() {
        preamble.push_str(&pending);
    }

    (preamble, pieces)
}

/// The name a line starts a function definition with, if it does.
fn function_name(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '#', '/', '*', '}']) || line.ends_with(';') {
        return None;
    }

    let before = &line[..line.find('(')?];
    let name = before.rsplit([' ', '*']).next()?;

    (!name.is_empty()).then_some(name)
}

/// Whether a line is blank or part of a `/* */` comment.
fn is_comment_or_blank(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with("/*") || line.starts_with('*')
}

/// Tests for leaving out runtime functions the program never calls.
#[cfg(test)]
mod tests {
    use super::{on_rom_console, trim_parts, trim_runtime};

    /// A small runtime: one function used directly, one through it, and one
    /// never called.
    const RUNTIME: &str = "#include \"croft.h\"\n\n/* Used by both. */\nstatic int helper(void)\n{\n    return 1;\n}\n\nint croft_used(void)\n{\n    return helper();\n}\n\n/* Never called. */\nint croft_unused(void)\n{\n    return 2;\n}\n";

    /// The runtime keeps what the program calls, directly or not, and drops
    /// the rest with its comment.
    #[test]
    fn keeps_only_what_the_program_reaches() {
        let trimmed = trim_runtime(RUNTIME, "x = croft_used();");
        assert!(trimmed.contains("#include \"croft.h\""));
        assert!(trimmed.contains("int croft_used(void)"));
        assert!(trimmed.contains("static int helper(void)"));
        assert!(trimmed.contains("/* Used by both. */"));
        assert!(!trimmed.contains("croft_unused"));
        assert!(!trimmed.contains("Never called"));
    }

    /// A runtime that never writes to the console sends z88dk's console on
    /// a Spectrum through the ROM. One whose `Console` port prints, or
    /// whose program uses `debug`, keeps z88dk's own console.
    #[test]
    fn prints_through_the_rom_only_without_the_console() {
        let quiet = on_rom_console(RUNTIME.to_string(), "");
        assert!(quiet.starts_with(RUNTIME));
        assert!(quiet.contains("#pragma redirect fputc_cons=fputc_cons_rom_rst"));

        let printing = format!("{RUNTIME}void croft_console_print(void)\n{{\n}}\n");
        assert_eq!(on_rom_console(printing.clone(), ""), printing);

        let debugging = "x = croft_debug_start(\"a\");";
        assert_eq!(on_rom_console(RUNTIME.to_string(), debugging), RUNTIME);
    }

    /// A function kept in one part keeps what it calls in another, and each
    /// part gives back only its own functions.
    #[test]
    fn keeps_what_one_part_calls_in_another() {
        let other = "int croft_called(void)\n{\n    return 3;\n}\n\nint croft_left(void)\n{\n    return 4;\n}\n";
        let trimmed = trim_parts(&[RUNTIME, other], "x = croft_called() + croft_used();");
        assert!(trimmed[0].contains("int croft_used(void)"));
        assert!(!trimmed[0].contains("croft_called(void)"));
        assert!(trimmed[1].contains("int croft_called(void)"));
        assert!(!trimmed[1].contains("croft_left"));

        let through = "int croft_through(void)\n{\n    return croft_used();\n}\n";
        let trimmed = trim_parts(&[RUNTIME, through], "x = croft_through();");
        assert!(trimmed[0].contains("int croft_used(void)"));
        assert!(trimmed[0].contains("static int helper(void)"));
        assert!(trimmed[1].contains("int croft_through(void)"));
    }
}

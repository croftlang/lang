//! The natives the adapters call. A native is the user's own C function,
//! declared in a header beside its C file, which program.c includes, so
//! Croft writes no prototype for it: C converts each argument to the type
//! the header gives it.
//!
//! Every native any adapter operation calls is declared, but a package's
//! native C is built whole, whatever the program uses. So program.h
//! defines `CROFT_USES_` and the native's name for each native the program
//! still calls once the functions nothing can call are left out, and native
//! C can wrap a native in `#ifdef CROFT_USES_air_draw_map` to leave it out
//! of programs that never call it. A target that builds assembly gets the
//! same list in `croft_uses.inc`, in its assembler's own syntax, so an
//! assembly file can leave out a routine with `.ifdef` the same way.

use std::collections::BTreeSet;

use croft_analysis::manifest::Assembler;

use crate::function::mentions;

/// What a call to a native is written with in front of the native's name
/// until the C is finished, so nothing that reads the C on the way, such
/// as `without_unused`, takes it for one of Croft's own functions with the
/// same name. `own_names::renamed` takes it off again. No Croft name gives
/// a C name starting this way.
pub const MARK: &str = "croft_native__";

/// The name a call to the native `name` is written with until the C is
/// finished (see `MARK`).
pub fn marked(name: &str) -> String {
    format!("{MARK}{name}")
}

/// One call to a native, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCall {
    pub name: String,
}

/// A `#define CROFT_USES_<native>` line for each native in `calls` that
/// `source` still calls, once each, in order of name. `source` is the
/// program's C after the functions nothing can call are left out, so a
/// native that only an unused adapter operation calls gets none, and native
/// C can leave out what the program never calls with `#ifdef`.
pub fn native_uses(calls: &[NativeCall], source: &str) -> Vec<String> {
    called(calls, source)
        .into_iter()
        .map(|name| format!("#define CROFT_USES_{name}"))
        .collect()
}

/// The text of `croft_uses.inc` for `assembler`: a line setting
/// `CROFT_USES_` and the native's name to 1 for each native in `called`,
/// after a comment saying what the file is for.
pub fn uses_file(assembler: Assembler, called: &BTreeSet<String>) -> String {
    let what = "The natives the program calls, so assembly can leave out the rest with `.ifdef`.";

    let (comment, line): (String, fn(&str) -> String) = match assembler {
        Assembler::Ca65 => (format!("; {what}"), |name| format!("CROFT_USES_{name} = 1")),
        Assembler::Gas => (format!("/* {what} */"), |name| {
            format!(".set CROFT_USES_{name}, 1")
        }),
        Assembler::Z80asm => (format!("; {what}"), |name| {
            format!("DEFC CROFT_USES_{name} = 1")
        }),
    };

    let lines = (called.iter()).map(|name| format!("{}\n", line(name)));

    format!("{comment}\n{}", lines.collect::<String>())
}

/// The name of each native in `calls` that `source`, the program's C with
/// the functions nothing can call left out, still calls.
pub fn called(calls: &[NativeCall], source: &str) -> BTreeSet<String> {
    (calls.iter())
        .map(|call| call.name.as_str())
        .filter(|name| mentions(source, &marked(name)))
        .map(str::to_string)
        .collect()
}

/// Which natives program.h names.
#[cfg(test)]
mod tests {
    use super::*;

    /// A call to `name`.
    fn call(name: &str) -> NativeCall {
        NativeCall {
            name: name.to_string(),
        }
    }

    /// A native the C still calls is defined once, however many calls it
    /// has, and one it no longer calls, or names only inside a longer
    /// name, isn't. Nor is one whose name only Croft's own C has, without
    /// the mark a call to a native is written with.
    #[test]
    fn defines_the_natives_the_c_still_calls() {
        let calls = [call("lamp_light"), call("lamp_dim"), call("lamp_light")];

        let source =
            "    croft_native__lamp_light(&out);\n    lamp_dimmer = 1;\n    lamp_dim(1);\n";

        assert_eq!(
            native_uses(&calls, source),
            ["#define CROFT_USES_lamp_light"]
        );
    }
    /// The uses file names each native the program calls in the syntax of
    /// each assembler, in order of name.
    #[test]
    fn writes_the_uses_file_for_each_assembler() {
        let called: BTreeSet<String> = ["lamp_light", "lamp_dim"].map(String::from).into();

        assert_eq!(
            uses_file(Assembler::Ca65, &called),
            "; The natives the program calls, so assembly can leave out the rest with `.ifdef`.\n\
             CROFT_USES_lamp_dim = 1\nCROFT_USES_lamp_light = 1\n"
        );
        assert_eq!(
            uses_file(Assembler::Gas, &called),
            "/* The natives the program calls, so assembly can leave out the rest with `.ifdef`. */\n\
             .set CROFT_USES_lamp_dim, 1\n.set CROFT_USES_lamp_light, 1\n"
        );
        assert_eq!(
            uses_file(Assembler::Z80asm, &called),
            "; The natives the program calls, so assembly can leave out the rest with `.ifdef`.\n\
             DEFC CROFT_USES_lamp_dim = 1\nDEFC CROFT_USES_lamp_light = 1\n"
        );
    }
}

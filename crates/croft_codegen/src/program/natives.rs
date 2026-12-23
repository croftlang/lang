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
//! of programs that never call it.

use std::collections::BTreeSet;

use crate::function::mentions;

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
    let names: BTreeSet<&str> = (calls.iter())
        .map(|call| call.name.as_str())
        .filter(|name| mentions(source, name))
        .collect();

    names
        .into_iter()
        .map(|name| format!("#define CROFT_USES_{name}"))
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
    /// name, isn't.
    #[test]
    fn defines_the_natives_the_c_still_calls() {
        let calls = [call("lamp_light"), call("lamp_dim"), call("lamp_light")];

        let source = "    lamp_light(&out);\n    lamp_dimmer = 1;\n";

        assert_eq!(
            native_uses(&calls, source),
            ["#define CROFT_USES_lamp_light"]
        );
    }
}

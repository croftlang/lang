//! The standard modules written in Croft, such as `std.files`, each kept
//! beside the C its adapters call. The checker reads their sources like any
//! other context's, code generation writes out the C of each adapter a target
//! binds, and the language server opens the sources for an editor.
//!
//! The contexts built into the compiler, such as `std.text`, are not here:
//! the checker knows their types and code generation writes their C.

/// A standard module written in Croft.
pub struct Context {
    /// Its name, such as `std.files`.
    pub name: &'static str,
    pub source: &'static str,
    /// The C its `@adapter` functions call, for a module of adapters such
    /// as `std.stdio_files`. Empty for a module of ports and types.
    pub adapters: &'static [Adapter],
}

/// The C a module of standard adapters calls.
pub struct Adapter {
    /// The module, such as `std.stdio_files`.
    pub name: &'static str,
    /// The file it's written to beside the program's C, such as `croft_files.c`.
    pub file: &'static str,
    pub c: &'static str,
    /// The header written beside it, which declares its natives, and
    /// which program.c includes.
    pub header: &'static str,
    /// What the header holds.
    pub h: &'static str,
    /// The C libraries a program that uses it is linked with, such as `curl`.
    pub libraries: &'static [&'static str],
    /// Whether its C keeps state that its adapters share, such as the files
    /// `std.stdio_files` has open. A target then takes every port the
    /// module fills from it, or none.
    pub keeps_state: bool,
}

/// The kinds of machine the standard adapters are chosen for. A target
/// needs no line in its adapters table for a standard port: the port is
/// filled by the first module in its kind's list that has an adapter for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    /// The machine Croft runs on, which has files, a clock, random numbers
    /// from the system, libcurl and sockets.
    Host,
    /// A WebAssembly machine with WASI, which has files, a clock and random
    /// numbers from the system, but no sockets.
    Wasi,
    /// Any other machine, such as the Spectrum or the Atari ST, whose random
    /// numbers come from a seed.
    Other,
}

impl Machine {
    /// The standard modules of adapters that fill standard ports by default
    /// on this kind of machine.
    pub fn default_adapters(self) -> &'static [&'static str] {
        match self {
            Machine::Host => &[
                "std.stdio_files",
                "std.system_clock",
                "std.system_random",
                "std.curl_http",
                "std.socket_server",
            ],
            Machine::Wasi => &["std.stdio_files", "std.system_clock", "std.system_random"],
            Machine::Other => &["std.stdio_files", "std.system_clock", "std.seeded_random"],
        }
    }
}

/// Every standard module of adapters that fills standard ports by default
/// on some kind of machine, each once.
pub fn every_default_adapter() -> Vec<&'static str> {
    let mut modules: Vec<&'static str> = Vec::new();

    for machine in [Machine::Host, Machine::Wasi, Machine::Other] {
        for module in machine.default_adapters() {
            if !modules.contains(module) {
                modules.push(module);
            }
        }
    }

    modules
}

/// Every standard module written in Croft.
pub const CONTEXTS: [Context; 12] = [
    Context {
        name: "std.files",
        source: include_str!("../std/files/files.croft"),
        adapters: &[],
    },
    Context {
        name: "std.stdio_files",
        source: include_str!("../std/files/stdio_files.croft"),
        adapters: &[Adapter {
            name: "std.stdio_files",
            file: "croft_files.c",
            header: "croft_files.h",
            h: include_str!("../std/files/stdio_files.h"),
            c: include_str!("../std/files/stdio_files.c"),
            libraries: &[],
            keeps_state: true,
        }],
    },
    Context {
        name: "std.http",
        source: include_str!("../std/http/http.croft"),
        adapters: &[],
    },
    Context {
        name: "std.curl_http",
        source: include_str!("../std/http/curl_http.croft"),
        adapters: &[Adapter {
            name: "std.curl_http",
            file: "croft_http.c",
            header: "croft_http.h",
            h: include_str!("../std/http/curl_http.h"),
            c: include_str!("../std/http/curl_http.c"),
            libraries: &["curl"],
            keeps_state: false,
        }],
    },
    Context {
        name: "std.socket_server",
        source: include_str!("../std/http/socket_server.croft"),
        adapters: &[Adapter {
            name: "std.socket_server",
            file: "croft_server.c",
            header: "croft_server.h",
            h: include_str!("../std/http/socket_server.h"),
            c: include_str!("../std/http/socket_server.c"),
            libraries: &[],
            keeps_state: true,
        }],
    },
    Context {
        name: "std.console",
        source: include_str!("../std/console/console.croft"),
        adapters: &[],
    },
    Context {
        name: "std.numbers",
        source: include_str!("../std/numbers/numbers.croft"),
        adapters: &[],
    },
    Context {
        name: "std.random",
        source: include_str!("../std/random/random.croft"),
        adapters: &[],
    },
    Context {
        name: "std.seeded_random",
        source: include_str!("../std/random/seeded_random.croft"),
        adapters: &[Adapter {
            name: "std.seeded_random",
            file: "croft_random.c",
            header: "croft_random.h",
            h: include_str!("../std/random/random.h"),
            c: concat!(
                include_str!("../std/random/seeded_random.c"),
                "\n",
                include_str!("../std/random/between.c")
            ),
            libraries: &[],
            keeps_state: false,
        }],
    },
    Context {
        name: "std.system_random",
        source: include_str!("../std/random/system_random.croft"),
        adapters: &[Adapter {
            name: "std.system_random",
            file: "croft_system_random.c",
            header: "croft_random.h",
            h: include_str!("../std/random/random.h"),
            c: concat!(
                include_str!("../std/random/system_random.c"),
                "\n",
                include_str!("../std/random/between.c")
            ),
            libraries: &[],
            keeps_state: false,
        }],
    },
    Context {
        name: "std.time",
        source: include_str!("../std/time/time.croft"),
        adapters: &[],
    },
    Context {
        name: "std.system_clock",
        source: include_str!("../std/time/system_clock.croft"),
        adapters: &[Adapter {
            name: "std.system_clock",
            file: "croft_time.c",
            header: "croft_time.h",
            h: include_str!("../std/time/system_clock.h"),
            c: include_str!("../std/time/system_clock.c"),
            libraries: &[],
            keeps_state: false,
        }],
    },
];

/// The standard module called `name`, if there is one.
pub fn context(name: &str) -> Option<&'static Context> {
    CONTEXTS.iter().find(|context| context.name == name)
}

/// The C of the standard module of adapters called `module`, such as
/// `std.stdio_files`, if it's one.
pub fn adapter(module: &str) -> Option<&'static Adapter> {
    self::context(module)?.adapters.first()
}

/// The libraries the adapter C written as `file` is linked with.
pub fn libraries_for(file: &str) -> &'static [&'static str] {
    (CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .find(|adapter| adapter.file == file)
        .map_or(&[], |adapter| adapter.libraries)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each native function `source` calls, by name: each `native` that
    /// starts a call in its code, not one in a comment.
    fn natives(source: &str) -> Vec<&str> {
        let code = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"));

        code.flat_map(|line| line.split("native ").skip(1))
            .map(|rest| rest.split('(').next().unwrap_or_default().trim())
            .collect()
    }

    /// Whether `text`, C, holds `name` followed by `(`, after a space or
    /// a `*`, as a declaration or definition of a function does.
    fn names_function(text: &str, name: &str) -> bool {
        let called = format!("{name}(");

        text.match_indices(&called)
            .any(|(at, _)| text[..at].ends_with(' ') || text[..at].ends_with('*'))
    }

    /// Each native a standard adapter calls is declared in the header
    /// written beside its C, and defined in that C, as a plain C function.
    #[test]
    fn declares_and_defines_every_native_function_an_adapter_calls() {
        for context in &CONTEXTS {
            for adapter in context.adapters {
                let called = natives(context.source);
                assert!(
                    !called.is_empty(),
                    "{} calls no native functions",
                    adapter.name
                );

                for name in called {
                    assert!(
                        names_function(adapter.h, name),
                        "{}'s header {} doesn't declare `{name}`",
                        adapter.name,
                        adapter.header
                    );
                    assert!(
                        adapter.c.contains(&format!("{name}(")) && names_function(adapter.c, name),
                        "{}'s C in {} doesn't define `{name}`",
                        adapter.name,
                        adapter.file
                    );
                    assert!(
                        !adapter.h.contains("croft_unit *")
                            && !adapter.h.contains("croft_string_view"),
                        "{}'s header {} declares a native the way they were written before",
                        adapter.name,
                        adapter.header
                    );
                }
            }
        }
    }

    #[test]
    fn finds_adapters_and_what_they_link_with() {
        assert_eq!(
            adapter("std.curl_http").map(|a| a.file),
            Some("croft_http.c")
        );
        assert_eq!(
            adapter("std.system_clock").map(|a| a.file),
            Some("croft_time.c")
        );
        assert_eq!(libraries_for("croft_http.c"), ["curl"]);
        assert!(libraries_for("croft_files.c").is_empty());
        assert_eq!(
            adapter("std.seeded_random").map(|a| a.file),
            Some("croft_random.c")
        );
        assert!(libraries_for("croft_random.c").is_empty());
        assert_eq!(
            adapter("std.system_random").map(|a| a.file),
            Some("croft_system_random.c")
        );
        assert!(libraries_for("croft_system_random.c").is_empty());
        assert!(libraries_for("program.c").is_empty());
        assert!(adapter("std.files").is_none());
    }

    #[test]
    fn marks_the_adapters_whose_c_keeps_state() {
        let keeping: Vec<&str> = (CONTEXTS.iter())
            .flat_map(|context| context.adapters)
            .filter(|adapter| adapter.keeps_state)
            .map(|adapter| adapter.name)
            .collect();

        assert_eq!(keeping, ["std.stdio_files", "std.socket_server"]);
    }

    #[test]
    fn every_default_is_a_module_of_adapters() {
        for module in every_default_adapter() {
            assert!(adapter(module).is_some(), "{module}");
        }

        assert!(!Machine::Other.default_adapters().contains(&"std.curl_http"));
        assert!(!Machine::Wasi
            .default_adapters()
            .contains(&"std.socket_server"));
    }
}

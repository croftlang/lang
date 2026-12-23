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

    /// Each native function `source` calls, by name.
    fn natives(source: &str) -> Vec<&str> {
        source
            .split("native ")
            .skip(1)
            .map(|rest| rest.split('(').next().unwrap_or_default().trim())
            .collect()
    }

    #[test]
    fn defines_every_native_function_an_adapter_calls() {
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
                        adapter.c.contains(&format!("\nvoid {name}(")),
                        "{}'s C in {} has no `void {name}(`",
                        adapter.name,
                        adapter.file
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

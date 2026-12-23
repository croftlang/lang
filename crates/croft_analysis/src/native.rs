//! The C an adapter names in its decorator, `@adapter(engine.screen_clear,
//! native: ["../platform/desktop.c"], libraries: ["sdl3"])`, and the C a
//! target builds: that of every adapter it takes, each file and library
//! once. An adapter a target doesn't take builds nothing there, so a
//! Spectrum build never sees a desktop's SDL files.

use std::path::PathBuf;

use croft_syntax::ast::Identifier;

use crate::program::Program;

/// The C files an adapter's `native:` names and the C libraries its
/// `libraries:` names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdapterC {
    pub native: Vec<NativeFile>,
    /// Each library by the name the linker uses, such as `sdl3`.
    pub libraries: Vec<String>,
}

/// One C file an adapter names.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeFile {
    /// Its path from the folder of the program or package the adapter is
    /// part of, `/` between parts: `src/platform/desktop.c`.
    pub path: String,
    /// The path as the decorator writes it, from the adapter's own file,
    /// and where it's written.
    pub written: Identifier,
    /// The prefix of the package the adapter is part of, such as `money`,
    /// or `None` for the program's own.
    pub package: Option<String>,
    /// The folder `path` is read from, when the files are on this machine.
    pub folder: Option<PathBuf>,
}

impl NativeFile {
    /// The file on this machine, when the program was read from one.
    pub fn on_disk(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|folder| folder.join(&self.path))
    }
}

/// The C a target builds for the adapters it takes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TargetC {
    /// Each file once, in the order of the ports the target fills, then the
    /// order each decorator writes them.
    pub native: Vec<NativeFile>,
    /// Each library once, in the same order.
    pub libraries: Vec<String>,
}

impl Program {
    /// The C files and libraries `target` builds: those of every adapter
    /// `croft check` bound to a port on it.
    pub fn target_c(&self, target: &str) -> TargetC {
        let mut c = TargetC::default();

        let bound = (self.facts.bindings.get(target).into_iter()).flatten();

        for (_, adapter) in bound {
            let key = (adapter.context.clone(), adapter.name.clone());

            let Some(named) = self.facts.adapter_c.get(&key) else {
                continue;
            };

            for file in &named.native {
                let built = (c.native.iter())
                    .any(|other| other.path == file.path && other.package == file.package);

                if !built {
                    c.native.push(file.clone());
                }
            }

            for library in &named.libraries {
                if !c.libraries.contains(library) {
                    c.libraries.push(library.clone());
                }
            }
        }

        c
    }
}

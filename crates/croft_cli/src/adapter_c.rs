//! The C a target builds for the adapters it binds: each `[adapter.<name>]`
//! table, the project's own and its packages', whose adapter the target
//! binds in `croft.toml`. A table for an adapter the target doesn't bind is
//! left out, so a desktop build can link libpq while a Spectrum build of
//! the same program never sees it. An adapter's table can also have a
//! table for each machine, `[adapter.<name>.<machine>]`, whose C a target
//! builds only when its `machine` is that one.

use std::path::{Path, PathBuf};

use croft_analysis::manifest::{ERRORS_FILE, GENERATED_FILES};
use croft_analysis::{Program, TargetConfig};
use croft_syntax::ast::Identifier;

use crate::project::Project;

/// The C the bound adapters need on one target.
#[derive(Debug, Default)]
pub struct AdapterC {
    /// Each native file, and the name it's copied to beside the generated
    /// C. Every file from an `[adapter]` table gets its package's name in
    /// front, whether the package is the project or one it uses, so two
    /// packages can each have a `storage.c` and a file's C includes its
    /// package's other files by one name.
    pub native: Vec<(PathBuf, String)>,
    /// The C libraries they call, each once.
    pub libraries: Vec<String>,
}

/// The C for the adapters `target` binds, from the tables in the project's
/// croft.toml and its packages'. Fails when two native files would be
/// copied to one name, or one would replace a file Croft writes.
pub fn adapter_c(
    project: &Project,
    program: &Program,
    target: &TargetConfig,
) -> Result<AdapterC, String> {
    let bound = bound_adapters(program, target);
    let mut needed = AdapterC::default();

    let Some(manifest) = program.manifest.as_ref() else {
        return Ok(needed);
    };

    let own_tables = (manifest.adapters.iter())
        .map(|table| (None, manifest.name.name.as_str(), &project.folder, table));

    let package_tables = (project.packages.iter()).flat_map(|package| {
        (package.adapters.iter()).map(move |table| {
            let prefix = Some(package.prefix.as_str());

            (prefix, package.name.as_str(), &package.folder, table)
        })
    });

    for (prefix, package_name, folder, table) in own_tables.chain(package_tables) {
        let binds = (bound.iter()).any(|(context, adapter)| {
            *adapter == table.name.name && program.contexts[context].package() == prefix
        });

        if !binds {
            continue;
        }

        // A machine's table adds to the adapter's own. A target with no
        // `machine`, or one the adapter has no table for, has already been
        // told so by `croft check`.
        let machine = (target.machine.as_ref()).and_then(|machine| table.machine(&machine.name));

        let native = table
            .native
            .iter()
            .chain(machine.map_or(&[][..], |m| &m.native[..]));
        let libraries =
            (table.libraries.iter()).chain(machine.map_or(&[][..], |m| &m.libraries[..]));

        // The package's own targets copy its C by the same name a program
        // using it does, so its C can include its other files by one name.
        for native in native {
            let copy_as = format!("{package_name}_{}", file_name(&native.name));

            add_native(
                &mut needed,
                folder.join(&native.name),
                copy_as,
                &target.name.name,
            )?;
        }

        add_libraries(&mut needed, libraries);
    }

    Ok(needed)
}

/// Each adapter `target` binds, as its context and name.
fn bound_adapters(program: &Program, target: &TargetConfig) -> Vec<(String, String)> {
    let mut bound = Vec::new();

    for (_, written) in &target.adapters {
        let (context, name) = match written.name.rsplit_once('.') {
            Some((context, name)) => (Some(context), name),
            None => (None, written.name.as_str()),
        };

        for (context_name, declared) in &program.contexts {
            let named = context.is_none_or(|context| context == context_name);
            let declares = declared.adapters.iter().any(|a| a.name.name == name);

            if named && declares {
                bound.push((context_name.clone(), name.to_string()));
            }
        }
    }

    bound
}

/// Adds a native file to copy as `copy_as`, unless the same file is there
/// already. Two files can't take one name, and none can take the name of
/// a file Croft writes. Names are compared whatever their case, since macOS
/// and Windows don't tell `Storage.c` from `storage.c`.
fn add_native(
    needed: &mut AdapterC,
    source: PathBuf,
    copy_as: String,
    target: &str,
) -> Result<(), String> {
    if let Some(generated) = croft_file(&copy_as) {
        return Err(format!(
            "native file `{}` would replace Croft's own `{generated}` in `target/croft/{target}`: rename it",
            source.display()
        ));
    }

    let taken = (needed.native.iter()).find(|(_, name)| name.eq_ignore_ascii_case(&copy_as));

    match taken {
        Some((first, _)) if *first == source => Ok(()),
        Some((first, _)) => Err(format!(
            "native files `{}` and `{}` would overwrite each other in `target/croft/{target}`: rename one",
            first.display(),
            source.display()
        )),
        None => {
            needed.native.push((source, copy_as));
            Ok(())
        }
    }
}

/// Adds the libraries an adapter's tables list, each once.
fn add_libraries<'a>(needed: &mut AdapterC, libraries: impl Iterator<Item = &'a Identifier>) {
    for library in libraries {
        if !needed.libraries.contains(&library.name) {
            needed.libraries.push(library.name.clone());
        }
    }
}

/// The file Croft writes into a target's folder called `name`, if any.
fn croft_file(name: &str) -> Option<&'static str> {
    let adapters = (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .map(|adapter| adapter.file);

    (GENERATED_FILES.into_iter())
        .chain([ERRORS_FILE])
        .chain(adapters)
        .find(|file| file.eq_ignore_ascii_case(name))
}

/// The last part of a native file's path.
fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

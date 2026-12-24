//! The C a target builds for the adapters it takes: every C file each of
//! those adapters names in its decorator, `@adapter(port, native: [...],
//! libraries: [...])`, each once, with every header in the folder of each
//! file, and the libraries they name. An adapter the target doesn't take
//! builds nothing there, so a desktop build can link SDL while a Spectrum
//! build of the same program never sees it.

use std::path::PathBuf;

use croft_analysis::manifest::{ERRORS_FILE, GENERATED_FILES};
use croft_analysis::native::{copy_name, file_name};
use croft_analysis::{NativeFile, Program, TargetConfig};

use crate::project::Project;

/// The C the adapters a target takes need on it.
#[derive(Debug, Default)]
pub struct AdapterC {
    /// Each file to copy beside the generated C, and the name it's copied
    /// to. The program's own files keep their names. A package's get the
    /// package's name in front, unless they have it already, so two
    /// packages can each have a `storage.c`, and a package's C can include
    /// its own header by a name that works in its own builds too.
    pub native: Vec<(PathBuf, String)>,
    /// The C libraries they call, each once.
    pub libraries: Vec<String>,
}

/// The C for the adapters `target` takes, with the headers beside each C
/// file. Fails when two files would be copied to one name, or one would
/// replace a file Croft writes.
pub fn adapter_c(
    project: &Project,
    program: &Program,
    target: &TargetConfig,
) -> Result<AdapterC, String> {
    let target_c = program.target_c(&target.name.name);
    let mut needed = AdapterC::default();

    for file in &target_c.native {
        let Some((source, package)) = on_disk(project, file) else {
            continue;
        };

        let copy_as = copy_name(package.as_deref(), file_name(&source));
        add_native(&mut needed, source.clone(), copy_as, &target.name.name)?;
    }

    // Each header in the folder of each file is copied beside it, once,
    // under the name program.c includes it by.
    for header in program.target_headers(&target.name.name) {
        let copy_as = header.copy_name(program);
        add_native(&mut needed, header.path, copy_as, &target.name.name)?;
    }

    needed.libraries = target_c.libraries;

    Ok(needed)
}

/// Where `file` is on this machine, from its package's folder or the
/// project's, with the name of the package it's from, if any.
fn on_disk(project: &Project, file: &NativeFile) -> Option<(PathBuf, Option<String>)> {
    match &file.package {
        Some(prefix) => {
            let package = (project.packages.iter()).find(|p| &p.prefix == prefix)?;

            Some((package.folder.join(&file.path), Some(package.name.clone())))
        }
        None => Some((project.folder.join(&file.path), None)),
    }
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

/// The file Croft writes into a target's folder called `name`, if any.
fn croft_file(name: &str) -> Option<&'static str> {
    let adapters = (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .flat_map(|adapter| [adapter.file, adapter.header]);

    (GENERATED_FILES.into_iter())
        .chain([ERRORS_FILE])
        .chain(adapters)
        .find(|file| file.eq_ignore_ascii_case(name))
}

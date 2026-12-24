//! The C a target builds for the adapters it takes: every C file each of
//! those adapters names in its decorator, `@adapter(port, native: [...],
//! assembly: [...], libraries: [...])`, each once, with every assembly file
//! they name, every header and include file in the folder of each file, and
//! the libraries they name. An adapter the target doesn't take builds
//! nothing there, so a desktop build can link SDL while a Spectrum build of
//! the same program never sees it.

use std::path::{Path, PathBuf};

use croft_analysis::manifest::{ERRORS_FILE, GENERATED_FILES, USES_FILE};
use croft_analysis::native::{copy_name, file_name, is_assembly};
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
    /// Each assembly file to copy beside the generated C, named the same
    /// way.
    pub assembly: Vec<(PathBuf, String)>,
    /// The C libraries they call, each once.
    pub libraries: Vec<String>,
}

/// The C and assembly for the adapters `target` takes, with the headers
/// and include files beside each file. Fails when two files would be
/// copied to one name, two would build to one object file, or one would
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

    for file in &target_c.assembly {
        let Some((source, package)) = on_disk(project, file) else {
            continue;
        };

        let copy_as = copy_name(package.as_deref(), file_name(&source));
        add_assembly(&mut needed, source.clone(), copy_as, &target.name.name)?;
    }

    // Each header and include file in the folder of each file is copied
    // beside it, once, under the name program.c or the assembly includes
    // it by.
    let beside = (program.target_headers(&target.name.name).into_iter())
        .chain(program.target_include_files(&target.name.name));

    for header in beside {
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

    let taken = (needed.native.iter())
        .chain(&needed.assembly)
        .find(|(_, name)| name.eq_ignore_ascii_case(&copy_as));

    match taken {
        Some((first, _)) if *first == source => return Ok(()),
        Some((first, _)) => {
            return Err(format!(
                "native files `{}` and `{}` would overwrite each other in `target/croft/{target}`: rename one",
                first.display(),
                source.display()
            ))
        }
        None => {}
    }

    // A C file can't build to the object file an assembly file builds to.
    if copy_as.ends_with(".c") {
        let object = object_of(&copy_as);
        let clash = (needed.assembly.iter()).find(|(_, name)| object_of(name) == object);

        if let Some((assembly, _)) = clash {
            return Err(same_object(assembly, &source, &object, target));
        }
    }

    needed.native.push((source, copy_as));
    Ok(())
}

/// Adds an assembly file to copy as `copy_as`, unless the same file is
/// there already. Besides the rules for a native file, it can't build to
/// the object file of another file the target builds, Croft's own C
/// included, so `beep.s` can't go with `beep.c` or `beep.asm`.
fn add_assembly(
    needed: &mut AdapterC,
    source: PathBuf,
    copy_as: String,
    target: &str,
) -> Result<(), String> {
    if let Some(generated) = croft_file(&copy_as) {
        return Err(format!(
            "assembly file `{}` would replace Croft's own `{generated}` in `target/croft/{target}`: rename it",
            source.display()
        ));
    }

    let object = object_of(&copy_as);

    let generated = (croft_c_files()).find(|file| object_of(file) == object);

    if let Some(generated) = generated {
        return Err(format!(
            "assembly file `{}` and Croft's own `{generated}` would both build to `{object}` in `target/croft/{target}`: rename it",
            source.display()
        ));
    }

    let copied = (needed.native.iter()).chain(&needed.assembly);

    for (other, name) in copied {
        if *other == source {
            return Ok(());
        }

        if name.eq_ignore_ascii_case(&copy_as) {
            return Err(format!(
                "assembly files `{}` and `{}` would overwrite each other in `target/croft/{target}`: rename one",
                other.display(),
                source.display()
            ));
        }

        let builds = name.ends_with(".c") || is_assembly(name);

        if builds && object_of(name) == object {
            return Err(same_object(other, &source, &object, target));
        }
    }

    needed.assembly.push((source, copy_as));
    Ok(())
}

/// The error for two files that would build to the same object file.
fn same_object(first: &Path, second: &Path, object: &str, target: &str) -> String {
    format!(
        "`{}` and `{}` would both build to `{object}` in `target/croft/{target}`: rename one",
        first.display(),
        second.display()
    )
}

/// The object file a C or assembly file called `name` builds to, in lower
/// case, since macOS and Windows don't tell `Beep.o` from `beep.o`:
/// `beep.s` gives `beep.o`.
fn object_of(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);

    format!("{}.o", stem.to_ascii_lowercase())
}

/// The file Croft writes into a target's folder called `name`, if any.
fn croft_file(name: &str) -> Option<&'static str> {
    let adapters = (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .flat_map(|adapter| [adapter.file, adapter.header]);

    (GENERATED_FILES.into_iter())
        .chain([ERRORS_FILE, USES_FILE])
        .chain(adapters)
        .find(|file| file.eq_ignore_ascii_case(name))
}

/// Every C file Croft can write into a target's folder.
fn croft_c_files() -> impl Iterator<Item = &'static str> {
    let adapters = (croft_std::CONTEXTS.iter())
        .flat_map(|context| context.adapters)
        .map(|adapter| adapter.file);

    (GENERATED_FILES.into_iter())
        .chain(adapters)
        .filter(|file| file.ends_with(".c"))
}

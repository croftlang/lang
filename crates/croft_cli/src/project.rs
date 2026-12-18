//! Finding, reading and checking a project: its source files and its `croft.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::manifest::{Manifest, PackageAdapters};
use croft_analysis::{check_sources, Program, Source, MANIFEST_FILE};
use croft_syntax::{Diagnostic, SourceId};

use crate::fetch::Fetching;
pub use crate::resolve::Package;
use crate::resolve::{resolve, Packages};

/// A file of the project, and its text.
pub struct SourceFile {
    pub path: PathBuf,
    pub text: String,
    /// The prefix of the package the file is part of, such as `Money` for
    /// the package `money`, or `None` for the project's own files.
    pub package: Option<String>,
    /// The prefixes of the packages the file may use: those its package,
    /// or the project, lists in `[dependencies]`.
    pub uses_packages: Vec<String>,
}

/// A project is a folder of source files (`.croft`, or `.cro` on machines with
/// 8.3 file names), or a single source file, with the `croft.toml` in that
/// folder. Without one, it is given the default (`Manifest::default_for`).
pub struct Project {
    pub folder: PathBuf,
    /// The packages the project uses, from `[dependencies]`.
    pub packages: Vec<Package>,
    /// The source files, then `croft.toml` last when there is one.
    pub files: Vec<SourceFile>,
    /// What to call the program when there is no `croft.toml` and no domain:
    /// the folder's name, or the file's without its extension.
    fallback_name: String,
}

impl Project {
    /// Reads the project at `path`: a folder, or a single source file. A
    /// package fetched with git that isn't in the cache yet is fetched, and
    /// `croft.lock` is written when what's locked changes.
    pub fn load(path: &Path) -> Result<Project, String> {
        Project::load_fetching(path, Fetching::Allowed)
    }

    /// Reads the project at `path` like `load`, fetching only when
    /// `fetching` allows it. The language server never fetches.
    pub fn load_fetching(path: &Path, fetching: Fetching) -> Result<Project, String> {
        let metadata = fs::metadata(path)
            .map_err(|error| format!("can't open `{}`: {error}", path.display()))?;

        let folder = if metadata.is_file() {
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_path_buf()
        } else {
            path.to_path_buf()
        };

        let manifest_path = folder.join(MANIFEST_FILE);

        let manifest_text = match manifest_path.is_file() {
            true => Some(read(&manifest_path)?),
            false => None,
        };

        // A croft.toml that doesn't read has no packages, and checking the
        // project reports what's wrong with it.
        let manifest =
            (manifest_text.as_deref()).and_then(|text| Manifest::parse(text, SourceId(0)).ok());

        let Packages { packages, uses } = match &manifest {
            Some(manifest) => resolve(&folder, manifest, fetching)?,
            None => Packages {
                packages: Vec::new(),
                uses: Vec::new(),
            },
        };

        // A package kept inside the project's folder has its own
        // croft.toml, so the project's files leave it out and it's read
        // once, as the package.
        let paths = project_paths(path)?;

        if paths.is_empty() {
            return Err(format!(
                "no .croft or .cro files found in `{}`",
                path.display()
            ));
        }

        let mut files = Vec::new();

        for path in paths {
            let text = read(&path)?;

            files.push(SourceFile {
                path,
                text,
                package: None,
                uses_packages: uses.clone(),
            });
        }

        for package in &packages {
            for path in source_paths(&package.folder)? {
                let text = read(&path)?;

                files.push(SourceFile {
                    path,
                    text,
                    package: Some(package.prefix.clone()),
                    uses_packages: package.uses.clone(),
                });
            }
        }

        if let Some(text) = manifest_text {
            files.push(SourceFile {
                path: manifest_path,
                text,
                package: None,
                uses_packages: Vec::new(),
            });
        }

        let fallback_name = fallback_name(path, metadata.is_file());

        Ok(Project {
            folder,
            packages,
            files,
            fallback_name,
        })
    }

    /// Parses and checks every file as one program (`check_sources`), each
    /// named by its path from the project folder, so `croft.toml` is found
    /// by its name.
    pub fn check(&self) -> Result<Program, Vec<Diagnostic>> {
        let sources: Vec<Source> = (self.files.iter())
            .map(|file| {
                let path = file.path.strip_prefix(&self.folder).unwrap_or(&file.path);

                Source {
                    name: path.to_string_lossy().replace('\\', "/"),
                    text: file.text.clone(),
                    package: file.package.clone(),
                    uses_packages: Some(file.uses_packages.clone()),
                }
            })
            .collect();

        check_sources(&sources, &self.fallback_name, &self.package_adapters())
    }

    /// The `[adapter.<name>]` tables of the packages the project uses, each
    /// with its package's prefix, for checking the targets that bind them.
    pub fn package_adapters(&self) -> Vec<PackageAdapters> {
        (self.packages.iter())
            .map(|package| PackageAdapters {
                prefix: package.prefix.clone(),
                adapters: package.adapters.clone(),
            })
            .collect()
    }
}

/// The text of the file at `path`.
fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("can't read `{}`: {error}", path.display()))
}

/// The name of the folder at `path`, or of the file without its extension.
/// `.` is named after the folder it stands for.
fn fallback_name(path: &Path, is_file: bool) -> String {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

    let name = if is_file {
        path.file_stem()
    } else {
        path.file_name()
    };

    name.map_or("program".to_string(), |name| {
        name.to_string_lossy().into_owned()
    })
}

/// The file `croft.toml` in `folder` names as its `domain`, or `None` when
/// it names none, there's no `croft.toml`, or it doesn't read: then the
/// whole folder is read, and checking the project reports what's wrong with
/// the file.
pub fn domain_file(folder: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(folder.join(MANIFEST_FILE)).ok()?;
    let manifest = Manifest::parse(&text, SourceId(0)).ok()?;

    manifest.domain.map(|file| folder.join(file.name))
}

/// The contexts the domain in `text` lists, or `None` when the text doesn't
/// parse or has no domain.
pub fn domain_contexts(text: &str) -> Option<Vec<String>> {
    let file = croft_syntax::parse(text, SourceId(0)).ok()?;
    let domain = file.domains.first()?;

    Some(
        domain
            .contexts
            .iter()
            .map(|context| context.name.clone())
            .collect(),
    )
}

/// Whether the source in `text` declares one of `contexts`. A file that
/// doesn't parse is read word by word for `context` and a name, so a listed
/// context with a mistake in it is still read and its errors are shown.
pub fn declares_any(text: &str, contexts: &[String]) -> bool {
    if let Ok(file) = croft_syntax::parse(text, SourceId(0)) {
        return (file.contexts.iter()).any(|context| contexts.contains(&context.name.name));
    }

    let words: Vec<&str> = text.split_whitespace().collect();

    words.windows(2).any(|pair| {
        let name = pair[1].trim_end_matches('{');
        pair[0] == "context" && contexts.iter().any(|context| context == name)
    })
}

/// The source files of the project at a path: a single file; the file its
/// `croft.toml` names as `domain` and the files declaring the contexts that
/// domain lists; or else every source file in the folder, sorted.
pub fn project_paths(path: &Path) -> Result<Vec<PathBuf>, String> {
    let Some(root) = path.is_dir().then(|| domain_file(path)).flatten() else {
        return source_paths(path);
    };

    let named = root
        .strip_prefix(path)
        .unwrap_or(&root)
        .display()
        .to_string();

    let text = fs::read_to_string(&root).map_err(|_| {
        format!(
            "croft.toml names `{named}` as its `domain`, but there's no `{named}` in `{}`",
            path.display()
        )
    })?;

    // A domain file that doesn't parse is read alone, so its errors are shown.
    if croft_syntax::parse(&text, SourceId(0)).is_err() {
        return Ok(vec![root]);
    }

    let Some(contexts) = domain_contexts(&text) else {
        return Err(format!(
            "`{named}`, which croft.toml names as its `domain`, doesn't declare a `domain`"
        ));
    };

    let mut paths = vec![root.clone()];

    for file in source_paths(path)? {
        if file == root {
            continue;
        }

        let text = fs::read_to_string(&file)
            .map_err(|error| format!("can't read `{}`: {error}", file.display()))?;

        if declares_any(&text, &contexts) {
            paths.push(file);
        }
    }

    paths.sort();

    Ok(paths)
}

/// The source files at a path: the file itself, or every source file in the
/// folder and the folders inside it, sorted. A folder inside it with its own
/// `croft.toml` is a project of its own, so its files are left out.
pub fn source_paths(path: &Path) -> Result<Vec<PathBuf>, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("can't open `{}`: {error}", path.display()))?;

    if metadata.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }

    let mut paths = Vec::new();

    find_source_files(path, &mut paths)
        .map_err(|error| format!("can't read `{}`: {error}", path.display()))?;

    paths.sort();

    Ok(paths)
}

/// Adds every source file under `dir` to `found`, skipping names that
/// start with `.`, folders called `target`, where croft writes its C,
/// folders called `node_modules`, which hold other tools' packages, and
/// folders with a `croft.toml` of their own, which are projects of their
/// own, as Cargo leaves out a package inside another.
fn find_source_files(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();

        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }

        if path.is_dir() {
            if path.join(MANIFEST_FILE).is_file() {
                continue;
            }

            find_source_files(&path, found)?;
        } else if croft_syntax::is_source_file(&path) {
            found.push(path);
        }
    }

    Ok(())
}

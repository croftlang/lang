//! Finding, reading and checking a project: its source files and its `croft.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::{check_sources, Program, Source, MANIFEST_FILE};
use croft_syntax::Diagnostic;

/// A file of the project, and its text.
pub struct SourceFile {
    pub path: PathBuf,
    pub text: String,
}

/// A project is a folder of source files (`.croft`, or `.cro` on machines with
/// 8.3 file names), or a single source file, with the `croft.toml` in that
/// folder. Without one, it is given the default (`Manifest::default_for`).
pub struct Project {
    pub folder: PathBuf,
    /// The source files, then `croft.toml` last when there is one.
    pub files: Vec<SourceFile>,
    /// What to call the program when there is no `croft.toml` and no domain:
    /// the folder's name, or the file's without its extension.
    fallback_name: String,
}

impl Project {
    /// Reads the project at `path`: a folder, or a single source file.
    pub fn load(path: &Path) -> Result<Project, String> {
        let metadata = fs::metadata(path)
            .map_err(|error| format!("cannot open `{}`: {error}", path.display()))?;

        let folder = if metadata.is_file() {
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_path_buf()
        } else {
            path.to_path_buf()
        };

        let paths = source_paths(path)?;

        if paths.is_empty() {
            return Err(format!(
                "no .croft or .cro files found in `{}`",
                path.display()
            ));
        }

        let mut files = Vec::new();

        for path in paths {
            let text = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
            files.push(SourceFile { path, text });
        }

        let manifest_path = folder.join(MANIFEST_FILE);
        if manifest_path.is_file() {
            let text = fs::read_to_string(&manifest_path)
                .map_err(|error| format!("cannot read `{}`: {error}", manifest_path.display()))?;

            files.push(SourceFile {
                path: manifest_path,
                text,
            });
        }

        let fallback_name = fallback_name(path, metadata.is_file());

        Ok(Project {
            folder,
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
                }
            })
            .collect();

        check_sources(&sources, &self.fallback_name)
    }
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

/// The source files at a path: the file itself, or every source file in the
/// folder and the folders inside it, sorted.
pub fn source_paths(path: &Path) -> Result<Vec<PathBuf>, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("cannot open `{}`: {error}", path.display()))?;

    if metadata.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }

    let mut paths = Vec::new();

    find_source_files(path, &mut paths)
        .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;

    paths.sort();

    Ok(paths)
}

/// Adds every source file under `dir` to `found`, skipping names that
/// start with `.` and folders called `target`.
fn find_source_files(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();

        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        if name.starts_with('.') || name == "target" {
            continue;
        }

        if path.is_dir() {
            find_source_files(&path, found)?;
        } else if croft_syntax::is_source_file(&path) {
            found.push(path);
        }
    }

    Ok(())
}

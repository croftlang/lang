//! What the server knows: the files open in the editor, and each project's
//! latest analysis.
//!
//! A project is the folder holding the nearest `croft.toml`, so a folder with
//! a `croft.toml` of its own inside another project is a project of its own.
//! A source file is a project on its own when there's no `croft.toml`, or when
//! `croft.toml` names a `domain` file and the file isn't part of that domain's
//! program. A project is checked again whenever
//! one of its files changes. A file that no longer parses keeps its last good syntax tree, so
//! hover and go to definition keep working while it is being edited.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use croft_analysis::{Analysis, Manifest, MANIFEST_FILE};
use croft_syntax::ast::File;
use croft_syntax::{parse, Diagnostic, SourceId};

use super::sizes::{self, TargetSizes};
use crate::fetch::Fetching;
use crate::project::{declares_any, domain_contexts, domain_file, Project};
use crate::targets::{self, Rules};

/// A file as it was checked: its syntax tree came from `text`.
pub struct CheckedFile {
    pub path: PathBuf,
    pub id: SourceId,
    pub text: String,
}

/// A project as it was last checked.
pub struct ProjectState {
    pub analysis: Analysis,
    pub files: Vec<CheckedFile>,
    /// Syntax errors, then what checking found.
    pub diagnostics: Vec<Diagnostic>,
    /// The rules each target sets that the program breaks, of those that
    /// read only the program (`Rules::WithoutC`). There are none while the
    /// program has errors of its own, as `croft check` stops at those.
    pub target_diagnostics: Vec<Diagnostic>,
    /// What values hold on each target, worked out the first time a hover
    /// asks, and kept until the project is checked again.
    sizes: OnceCell<TargetSizes>,
}

impl ProjectState {
    /// What values hold on each target, worked out once for this check.
    pub fn sizes(&self) -> &TargetSizes {
        self.sizes.get_or_init(|| sizes::measure(self))
    }

    /// The checked file with source id `id`.
    pub fn file(&self, id: SourceId) -> Option<&CheckedFile> {
        self.files.iter().find(|file| file.id == id)
    }

    /// The checked file at `path`.
    pub fn file_at(&self, path: &Path) -> Option<&CheckedFile> {
        self.files.iter().find(|file| file.path == path)
    }

    /// The text of a source: one of the project's files, or the standard library.
    pub fn text(&self, id: SourceId) -> Option<&str> {
        if let Some(file) = self.file(id) {
            return Some(&file.text);
        }

        croft_std::CONTEXTS
            .iter()
            .find(|context| croft_analysis::standard::standard_source_id(context.name) == id)
            .map(|context| context.source)
    }
}

/// Every open file and checked project the server knows about.
#[derive(Default)]
pub struct Session {
    /// The workspace folder: the search for `croft.toml` stops here.
    pub root: Option<PathBuf>,
    /// The text of each file open in the editor, which may not be saved.
    open: HashMap<PathBuf, String>,
    /// Each file keeps one source id for the whole session, so a syntax tree
    /// kept from an earlier check still points at the right file.
    ids: HashMap<PathBuf, SourceId>,
    /// The last text of each file that parsed, and its tree.
    last_parsed: HashMap<PathBuf, (String, File)>,
    pub projects: HashMap<PathBuf, ProjectState>,
}

impl Session {
    /// A session with nothing open yet, for the workspace folder `root`.
    pub fn new(root: Option<PathBuf>) -> Session {
        Session {
            root,
            ..Session::default()
        }
    }

    /// Records the text of a file open in the editor.
    pub fn open(&mut self, path: PathBuf, text: String) {
        self.open.insert(path, text);
    }

    /// Forgets a file the editor has closed, so it is read from disk again.
    pub fn close(&mut self, path: &Path) {
        self.open.remove(path);
    }

    /// The project a file belongs to: its own project when that has been
    /// checked, or else any checked project that reads it, as a program
    /// reads the files of the packages it uses.
    pub fn project_for(&self, path: &Path) -> Option<&ProjectState> {
        let own = self.projects.get(&self.project_key(path));

        if let Some(project) = own.filter(|project| project.file_at(path).is_some()) {
            return Some(project);
        }

        self.projects
            .values()
            .find(|project| project.file_at(path).is_some())
    }

    /// Checks the project `path` belongs to again, and returns its key.
    pub fn refresh(&mut self, path: &Path) -> Result<PathBuf, String> {
        let key = self.project_key(path);
        let state = self.check(&key, path)?;
        self.projects.insert(key.clone(), state);
        Ok(key)
    }

    /// The folder with the nearest `croft.toml`, looking no higher than the
    /// workspace folder, or the file itself. When `croft.toml` names a
    /// `domain` file, a file that is neither it nor declares a context its
    /// domain lists is a program on its own.
    pub fn project_key(&self, path: &Path) -> PathBuf {
        for folder in path.ancestors().skip(1) {
            if folder.join(MANIFEST_FILE).is_file() {
                if self.outside_the_domain(folder, path) {
                    return path.to_path_buf();
                }

                return folder.to_path_buf();
            }

            if Some(folder) == self.root.as_deref() {
                break;
            }
        }

        path.to_path_buf()
    }

    /// Whether `path` is outside the program of the project in `folder`:
    /// its `croft.toml` names a `domain` file, and `path` is neither that
    /// file nor declares a context the domain lists. Each file is read as
    /// the editor has it.
    fn outside_the_domain(&self, folder: &Path, path: &Path) -> bool {
        let Some(root) = domain_file(folder) else {
            return false;
        };

        if path == root {
            return false;
        }

        let text_of = |file: &Path| match self.open.get(file) {
            Some(text) => Some(text.clone()),
            None => std::fs::read_to_string(file).ok(),
        };

        let Some(contexts) = text_of(&root).as_deref().and_then(domain_contexts) else {
            return false;
        };

        !text_of(path).is_some_and(|text| declares_any(&text, &contexts))
    }

    /// The source id of a file, the same for the whole session.
    fn id_for(&mut self, path: &Path) -> SourceId {
        let next = SourceId(self.ids.len() as u32);
        *self.ids.entry(path.to_path_buf()).or_insert(next)
    }

    /// Parses and checks the project at `key`. A file the editor has open is
    /// read as it is there, and `changed` is included even when it is not saved.
    fn check(&mut self, key: &Path, changed: &Path) -> Result<ProjectState, String> {
        // The editor never fetches: opening a project mustn't run git
        // against the addresses a file in it names.
        let (files, package_adapters) = match Project::load_fetching(key, Fetching::Never) {
            Ok(project) => {
                let package_adapters = project.package_adapters();
                (project.files, package_adapters)
            }
            Err(_) if self.open.contains_key(changed) => (Vec::new(), Vec::new()),
            Err(message) => return Err(message),
        };

        // Which package each package file is part of.
        let packages: HashMap<PathBuf, String> = (files.iter())
            .filter_map(|file| Some((file.path.clone(), file.package.clone()?)))
            .collect();

        let mut paths: Vec<PathBuf> = files.into_iter().map(|file| file.path).collect();

        // New files open in the editor that have not been saved yet.
        let is_source = |path: &Path| croft_syntax::is_source_file(path);

        let mut unsaved: Vec<PathBuf> = (self.open.keys())
            .filter(|path| is_source(path) && !paths.contains(path))
            .filter(|path| self.project_key(path) == key)
            .cloned()
            .collect();

        if is_source(changed)
            && !paths.iter().any(|path| path == changed)
            && !unsaved.iter().any(|p| p == changed)
        {
            unsaved.push(changed.to_path_buf());
        }

        unsaved.sort();
        paths.splice(0..0, unsaved);

        let (mut sources, mut manifest) = (Vec::new(), None);
        let (mut files, mut diagnostics) = (Vec::new(), Vec::new());

        for path in paths {
            let text = match self.open.get(&path) {
                Some(text) => text.clone(),
                None => std::fs::read_to_string(&path).unwrap_or_default(),
            };

            let id = self.id_for(&path);

            if path.file_name().is_some_and(|name| name == MANIFEST_FILE) {
                match Manifest::parse(&text, id) {
                    Ok(parsed) => manifest = Some(parsed),
                    Err(error) => diagnostics.push(error),
                }

                files.push(CheckedFile { path, id, text });
                continue;
            }

            let checked_text = match parse(&text, id) {
                Ok(mut tree) => {
                    tree.package = packages.get(&path).cloned();
                    self.last_parsed
                        .insert(path.clone(), (text.clone(), tree.clone()));
                    sources.push(tree);
                    text
                }
                Err(error) => {
                    diagnostics.push(error);

                    match self.last_parsed.get(&path) {
                        Some((old_text, tree)) => {
                            let mut tree = tree.clone();
                            tree.package = packages.get(&path).cloned();
                            sources.push(tree);
                            old_text.clone()
                        }
                        None => text,
                    }
                }
            };

            files.push(CheckedFile {
                path,
                id,
                text: checked_text,
            });
        }

        // Without a croft.toml, the program gets the one `croft check` gives it.
        let mut manifest = manifest.unwrap_or_else(|| {
            let name = key.file_stem().unwrap_or_default().to_string_lossy();
            Manifest::default_for(&sources, &name)
        });

        // The packages' adapter tables, for the targets that bind them.
        manifest.package_adapters = package_adapters;

        let manifest = Some(manifest);

        let analysis = croft_analysis::analyze(sources, manifest);
        diagnostics.extend(analysis.diagnostics.iter().cloned());

        let target_diagnostics = match diagnostics.is_empty() {
            true => targets::diagnostics(&analysis.program, None, Rules::WithoutC),
            false => Vec::new(),
        };

        Ok(ProjectState {
            analysis,
            files,
            diagnostics,
            target_diagnostics,
            sizes: OnceCell::new(),
        })
    }

    /// The project `path` belongs to, checked with `text` in place of the
    /// file's, if that text parses. Nothing is kept: the editor's text and
    /// the last check stay as they were.
    pub fn check_text(&mut self, path: &Path, text: String) -> Option<ProjectState> {
        let id = self.id_for(path);

        if parse(&text, id).is_err() {
            return None;
        }

        let key = self.project_key(path);
        let open = self.open.insert(path.to_path_buf(), text);
        let parsed = self.last_parsed.remove(path);

        let state = self.check(&key, path).ok();

        match open {
            Some(open) => self.open.insert(path.to_path_buf(), open),
            None => self.open.remove(path),
        };

        match parsed {
            Some(parsed) => self.last_parsed.insert(path.to_path_buf(), parsed),
            None => self.last_parsed.remove(path),
        };

        state
    }

    /// The text of a file open in the editor, saved or not.
    pub fn open_text(&self, path: &Path) -> Option<&str> {
        self.open.get(path).map(String::as_str)
    }

    /// The text a diagnostic should be placed against: what the editor shows,
    /// for a file that is open.
    pub fn current_text<'a>(&'a self, file: &'a CheckedFile) -> &'a str {
        self.open.get(&file.path).unwrap_or(&file.text)
    }
}

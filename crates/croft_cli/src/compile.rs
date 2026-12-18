//! `croft compile`: checks a project and writes C for one of its targets.

use std::fs;
use std::path::{Path, PathBuf};

use croft_analysis::manifest::{TargetConfig, ERRORS_FILE};
use croft_analysis::Optimise;
use croft_codegen::TargetError;
use croft_syntax::ast::Identifier;

use crate::adapter_c::{adapter_c, AdapterC};
use crate::load_and_check;
use crate::targets::{check_target, Rules};

/// What `croft compile` wrote for one target.
pub struct Output {
    /// The package name from `croft.toml`, or the default's.
    pub name: String,
    pub target: String,
    /// `target/croft/<target>` in the project folder.
    pub folder: PathBuf,
    /// The C files the compiler wrote, by file name inside `folder`.
    pub sources: Vec<String>,
    /// The project's own native C files from `croft.toml`, copied into `folder`.
    pub native: Vec<String>,
    /// The C libraries the program is linked with: the target's
    /// `libraries`, then those the standard adapters it binds need.
    pub libraries: Vec<String>,
    /// The target's `include_folders`, from the project folder.
    pub include_folders: Vec<PathBuf>,
    /// The target's `library_folders`, from the project folder.
    pub library_folders: Vec<PathBuf>,
    /// The command that builds C for the target, from its `cc` in `croft.toml`.
    pub cc: Option<String>,
    /// What the C compiler makes the code good at, from the target's
    /// `optimise` in `croft.toml`.
    pub optimise: Option<Optimise>,
    /// Whether any value in the program is a `Float`, which z88dk builds
    /// only with its floating point library.
    pub uses_float: bool,
    /// Whether the program calls a function of the C math library, such as
    /// `sqrt`, which Linux links only with `-lm`.
    pub uses_math: bool,
    /// The rules of the target the program's C breaks, such as a stack over
    /// the target's, each as the build commands print it.
    pub broken: Vec<String>,
}

impl Output {
    /// Fails when the program's C breaks a rule of the target, printing
    /// what to change. `croft size` doesn't ask, since it reports the
    /// stack itself.
    pub fn keeps_rules(&self) -> Result<(), String> {
        failed(self.broken.clone())
    }
}

/// `croft compile`: writes C for one target and says where it went, then
/// fails when the program's stack is over the target's, so a build can't
/// go on to make a program that runs out of it.
pub fn compile(arguments: &[String]) -> Result<(), String> {
    let (path, target) = parse_arguments(arguments)?;
    let output = write_c(&path, target)?;
    output.keeps_rules()?;

    println!(
        "Wrote C for target `{}` to {}",
        output.target,
        output.folder.display()
    );

    Ok(())
}

/// Reads `[path] --target <name>` from the arguments.
pub fn parse_arguments(arguments: &[String]) -> Result<(PathBuf, Option<String>), String> {
    let mut path = None;
    let mut target = None;
    let mut rest = arguments.iter();

    while let Some(argument) = rest.next() {
        if argument == "--target" {
            let name = rest
                .next()
                .ok_or("`--target` needs a name, such as `--target desktop`")?;

            target = Some(name.clone());
        } else if let Some(name) = argument.strip_prefix("--target=") {
            target = Some(name.to_string());
        } else if argument.starts_with("--") {
            return Err(format!("unknown option `{argument}`"));
        } else if path.is_none() {
            path = Some(PathBuf::from(argument));
        } else {
            return Err(format!("unexpected argument `{argument}`"));
        }
    }

    Ok((path.unwrap_or_else(|| PathBuf::from(".")), target))
}

/// Checks the project at `path`, then writes its C for `target` to
/// `target/croft/<target>`. It fails without writing anything when the
/// program breaks a rule of the target that's read from the program, such
/// as `debug = false`. A rule that needs the C, such as the stack, goes in
/// `Output::broken` instead, since `croft size` writes C too, and reports it.
pub fn write_c(path: &Path, target: Option<String>) -> Result<Output, String> {
    let (project, program) = load_and_check(path)?;

    let target = choose_target(&program, target, &project.folder)?;
    let manifest = program.manifest.as_ref().ok_or("croft.toml is missing")?;

    let checked = check_target(&program, &target, Rules::All);
    let broken = located(&program, &checked.errors);

    let Some((files, _)) = checked.generated else {
        return Err(failed(broken).err().unwrap_or_default());
    };

    let folder = project.folder.join("target").join("croft").join(&target);
    fs::create_dir_all(&folder)
        .map_err(|error| format!("can't create `{}`: {error}", folder.display()))?;

    // A list of short codes from a build before `error_short_codes` was
    // turned off would no longer match the C.
    let errors = folder.join(ERRORS_FILE);

    if errors.exists() && !files.iter().any(|file| file.name == ERRORS_FILE) {
        fs::remove_file(&errors)
            .map_err(|error| format!("can't remove `{}`: {error}", errors.display()))?;
    }

    let mut sources = Vec::new();

    for file in &files {
        write(&folder.join(&file.name), &file.contents)?;

        if file.name.ends_with(".c") {
            sources.push(file.name.clone());
        }
    }

    let mut native_sources = Vec::new();

    for native in manifest.target(&target).map_or(&[][..], |t| &t.native[..]) {
        let source = project.folder.join(&native.name);
        let name = Path::new(&native.name).file_name().unwrap_or_default();
        fs::copy(&source, folder.join(name))
            .map_err(|error| format!("can't copy native file `{}`: {error}", source.display()))?;

        let name = name.to_string_lossy().into_owned();

        if name.ends_with(".c") {
            native_sources.push(name);
        }
    }

    let config = manifest.target(&target);
    let cc = config.and_then(|config| config.cc.clone());

    let adapter_c = match config {
        Some(config) => adapter_c(&project, &program, config)?,
        None => AdapterC::default(),
    };

    for (source, name) in &adapter_c.native {
        fs::copy(source, folder.join(name))
            .map_err(|error| format!("can't copy native file `{}`: {error}", source.display()))?;

        if name.ends_with(".c") && !native_sources.contains(name) {
            native_sources.push(name.clone());
        }
    }

    let mut libraries: Vec<String> = config
        .map_or(&[][..], |config| &config.libraries[..])
        .iter()
        .map(|library| library.name.clone())
        .collect();

    for library in adapter_c.libraries {
        if !libraries.contains(&library) {
            libraries.push(library);
        }
    }

    // A standard adapter's C can need a library, as `CurlHttp` needs libcurl.
    for library in sources
        .iter()
        .flat_map(|name| croft_std::libraries_for(name))
    {
        if !libraries.iter().any(|named| named == library) {
            libraries.push(library.to_string());
        }
    }

    let folders = |pick: fn(&TargetConfig) -> &Vec<Identifier>| -> Vec<PathBuf> {
        config
            .map_or(&[][..], |config| &pick(config)[..])
            .iter()
            .map(|folder| project.folder.join(&folder.name))
            .collect()
    };

    Ok(Output {
        name: manifest.name.name.clone(),
        cc,
        optimise: config.and_then(|config| config.optimise),
        target,
        folder,
        sources,
        native: native_sources,
        libraries,
        include_folders: folders(|config| &config.include_folders),
        library_folders: folders(|config| &config.library_folders),
        uses_float: program.uses_float(),
        uses_math: program.uses_math(),
        broken,
    })
}

/// Each rule broken, as the build commands print it.
fn located(program: &croft_analysis::Program, errors: &[TargetError]) -> Vec<String> {
    (errors.iter())
        .map(|error| error.located(program))
        .collect()
}

/// Fails when any rule is broken. The last one is the error the command
/// ends with, and any before it are printed first, the same way.
fn failed(mut broken: Vec<String>) -> Result<(), String> {
    let Some(last) = broken.pop() else {
        return Ok(());
    };

    for message in broken {
        eprintln!("error: {message}");
    }

    Err(last)
}

/// Writes `contents` to the file at `path`.
fn write(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|error| format!("can't write `{}`: {error}", path.display()))
}

/// The target named with `--target`, or the only one when there is just one
/// (`Manifest::choose_target`). Fails when the project has no croft.toml,
/// naming its `folder`.
pub fn choose_target(
    program: &croft_analysis::Program,
    target: Option<String>,
    folder: &Path,
) -> Result<String, String> {
    let Some(manifest) = &program.manifest else {
        let folder = folder.display();

        return Err(format!(
            "`{folder}` has no croft.toml, which says what to run and on which targets"
        ));
    };

    manifest.choose_target(target)
}

//! `croft compile`: checks a project and writes C for one of its targets.

use std::fs;
use std::path::{Path, PathBuf};

use croft_codegen::Stack;

use crate::load_and_check;
use crate::stack::StackLimit;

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
    /// The command that builds C for the target, from its `cc` in `croft.toml`.
    pub cc: Option<String>,
    /// Whether any value in the program is a `Float`, which z88dk builds
    /// only with its floating point library.
    pub uses_float: bool,
    /// Whether the program calls a function of the C math library, such as
    /// `sqrt`, which Linux links only with `-lm`.
    pub uses_math: bool,
    /// The deepest stack the program's C takes, as `croft size` works it out.
    pub stack: Stack,
    /// The bytes the target's stack may take.
    pub stack_limit: StackLimit,
}

impl Output {
    /// Whether the program's deepest stack fits the target's, failing
    /// with what to change when it doesn't (`stack::fits`).
    pub fn fits_stack(&self) -> Result<(), String> {
        crate::stack::fits(&self.stack, self.stack_limit, &self.target)
    }
}

/// `croft compile`: writes C for one target and says where it went, then
/// fails when the program's stack is over the target's, so a build can't
/// go on to make a program that runs out of it.
pub fn compile(arguments: &[String]) -> Result<(), String> {
    let (path, target) = parse_arguments(arguments)?;
    let output = write_c(&path, target)?;
    output.fits_stack()?;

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
/// `target/croft/<target>`, working out its deepest stack on the way. It
/// doesn't check that stack: `croft size` writes C too, and reports it.
pub fn write_c(path: &Path, target: Option<String>) -> Result<Output, String> {
    let (project, program) = load_and_check(path)?;

    let target = choose_target(&program, target, &project.folder)?;
    let manifest = program.manifest.as_ref().ok_or("croft.toml is missing")?;

    let (files, report) = croft_codegen::generate_with_report(&program, &target)?;
    let folder = project.folder.join("target").join("croft").join(&target);
    fs::create_dir_all(&folder)
        .map_err(|error| format!("can't create `{}`: {error}", folder.display()))?;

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

    Ok(Output {
        name: manifest.name.name.clone(),
        cc,
        target,
        folder,
        sources,
        native: native_sources,
        uses_float: program.uses_float(),
        uses_math: program.uses_math(),
        stack: report.stack,
        stack_limit: StackLimit::of(config),
    })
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

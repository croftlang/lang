//! What a caller asks of the compiler, as JSON, and what it gets back: the
//! same checks, C and diagnostics as the `croft` command, over files held in
//! memory instead of a folder.

use croft_analysis::{check_sources, error_summary, render_diagnostic, Program, Source};
use croft_analysis::{DEFAULT_MANIFEST_SOURCE, MANIFEST_FILE};
use croft_syntax::{Diagnostic, SourceId};
use serde::{Deserialize, Serialize};

/// What to call a program with no `croft.toml` and no domain, as the
/// `croft` command does when it has no folder or file name to go by.
const FALLBACK_NAME: &str = "program";

/// A request: a command and the files it works on.
#[derive(Deserialize)]
struct Request {
    /// `check`, `compile`, `format` or `version`.
    command: String,
    /// The program's source files, and its `croft.toml` if it has one.
    #[serde(default)]
    files: Vec<File>,
    /// The target to compile for; without one, the only target there is.
    #[serde(default)]
    target: Option<String>,
    /// The file to format; without one, the first file.
    #[serde(default)]
    file: Option<String>,
}

/// A file sent with a request.
#[derive(Deserialize)]
struct File {
    /// Its name, such as `main.croft` or `croft.toml`.
    name: String,
    /// What it holds.
    text: String,
}

/// A file the compiler wrote, such as `program.c`.
#[derive(Serialize)]
struct GeneratedFile {
    /// Its name, such as `program.c`.
    name: String,
    /// Its C.
    contents: String,
}

/// One diagnostic, as data and as `croft check` prints it.
#[derive(Serialize)]
struct DiagnosticReport {
    /// The file it's in, or `None` when it's about the default `croft.toml`
    /// a program without one is given, or no file at all.
    file: Option<String>,
    /// Its line, counting from 1.
    line: u32,
    /// Its column, counting from 1.
    column: u32,
    /// What's wrong.
    message: String,
    /// The text `croft check` prints for it, source line and caret included.
    rendered: String,
}

/// The answer to a request.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Response {
    /// Whether the command did what it was asked, with no diagnostics.
    ok: bool,
    /// The compiler's version.
    version: &'static str,
    /// What's wrong with the program, if anything.
    diagnostics: Vec<DiagnosticReport>,
    /// The `N errors found` line, when there are diagnostics.
    summary: Option<String>,
    /// What went wrong that isn't about a place in the program, such as a
    /// request that isn't JSON or a target that doesn't exist.
    error: Option<String>,
    /// For `check`: how many contexts the program declares, leaving out
    /// its domain and the standard contexts.
    #[serde(skip_serializing_if = "Option::is_none")]
    contexts: Option<usize>,
    /// For `compile`: the target the C was written for.
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    /// For `compile`: every file the compiler wrote.
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<GeneratedFile>>,
    /// For `compile`: what the program must be linked with, for the
    /// standard adapters it binds, such as `-lcurl`.
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<Vec<String>>,
    /// For `format`: the formatted file.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

impl Response {
    /// A response that hasn't failed yet.
    fn new() -> Response {
        Response {
            version: env!("CARGO_PKG_VERSION"),
            ..Response::default()
        }
    }

    /// A response that failed with `error`.
    fn failed(error: impl Into<String>) -> Response {
        Response {
            error: Some(error.into()),
            ..Response::new()
        }
    }

    /// A response listing `diagnostics` about `sources`.
    fn diagnosed(sources: &[Source], diagnostics: &[Diagnostic]) -> Response {
        Response {
            diagnostics: (diagnostics.iter())
                .map(|diagnostic| report(sources, diagnostic))
                .collect(),
            summary: Some(error_summary(diagnostics.len())),
            ..Response::new()
        }
    }

    /// The response as JSON.
    fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|error| {
            format!(r#"{{"ok":false,"error":"the response can't be written as JSON: {error}"}}"#)
        })
    }
}

/// Answers a JSON request with a JSON response. Never panics on bad input:
/// a request that can't be read gives `ok: false` and an `error`.
pub fn handle_request(request: &str) -> String {
    let request: Request = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => {
            return Response::failed(format!("the request isn't valid: {error}")).to_json()
        }
    };

    let sources: Vec<Source> = (request.files.into_iter())
        .map(|file| Source {
            name: file.name,
            text: file.text,
            package: None,
            uses_packages: None,
        })
        .collect();

    let response = match request.command.as_str() {
        "check" => check(&sources),
        "compile" => compile(&sources, request.target),
        "format" => format(&sources, request.file.as_deref()),
        "version" => Response {
            ok: true,
            ..Response::new()
        },
        other => Response::failed(format!(
            "unknown command `{other}`: use `check`, `compile`, `format` or `version`"
        )),
    };

    response.to_json()
}

/// A response that failed with `error`, as JSON, for a request that
/// couldn't even be read as text.
pub fn failure(error: &str) -> String {
    Response::failed(error).to_json()
}

/// Checks the program, or gives back the response saying why it can't be.
fn checked(sources: &[Source]) -> Result<Program, Box<Response>> {
    if sources.iter().all(|source| source.name == MANIFEST_FILE) {
        return Err(Box::new(Response::failed("no .croft or .cro files given")));
    }

    // A program checked here has no packages.
    check_sources(sources, FALLBACK_NAME, &[])
        .map_err(|diagnostics| Box::new(Response::diagnosed(sources, &diagnostics)))
}

/// `check`: checks the program and counts its contexts, as `croft check` does.
fn check(sources: &[Source]) -> Response {
    let program = match checked(sources) {
        Ok(program) => program,
        Err(response) => return *response,
    };

    let contexts = (program.contexts.values())
        .filter(|context| !context.is_domain && !context.is_standard)
        .count();

    Response {
        ok: true,
        contexts: Some(contexts),
        ..Response::new()
    }
}

/// `compile`: checks the program, then writes its C for `target`, or for
/// its only target, as `croft compile` does.
fn compile(sources: &[Source], target: Option<String>) -> Response {
    let failed = |error: String, target: Option<String>| Response {
        target,
        files: Some(Vec::new()),
        links: Some(Vec::new()),
        ..Response::failed(error)
    };

    let program = match checked(sources) {
        Ok(program) => program,
        Err(response) => {
            return Response {
                files: Some(Vec::new()),
                links: Some(Vec::new()),
                ..*response
            }
        }
    };

    // Checking always gives a program a project file, its own or the default.
    let Some(manifest) = &program.manifest else {
        return failed("the program has no croft.toml".to_string(), None);
    };

    let target = match manifest.choose_target(target) {
        Ok(target) => target,
        Err(error) => return failed(error, None),
    };

    let generated = match croft_codegen::generate(&program, &target) {
        Ok(generated) => generated,
        Err(error) => return failed(error, Some(target)),
    };

    let mut links: Vec<String> = Vec::new();

    for library in generated
        .iter()
        .flat_map(|file| croft_std::libraries_for(&file.name))
    {
        let link = format!("-l{library}");

        if !links.contains(&link) {
            links.push(link);
        }
    }

    let files = (generated.into_iter())
        .map(|file| GeneratedFile {
            name: file.name,
            contents: file.contents,
        })
        .collect();

    Response {
        ok: true,
        target: Some(target),
        files: Some(files),
        links: Some(links),
        ..Response::new()
    }
}

/// `format`: lays out the file called `name`, or the first file, in the
/// Croft style, as `croft fmt` does.
fn format(sources: &[Source], name: Option<&str>) -> Response {
    let found = match name {
        Some(name) => sources.iter().position(|source| source.name == name),
        None => (!sources.is_empty()).then_some(0),
    };

    let Some(index) = found else {
        return match name {
            Some(name) => Response::failed(format!("there's no file called `{name}` to format")),
            None => Response::failed("there's no file to format"),
        };
    };

    match croft_format::format_source(&sources[index].text) {
        Ok(text) => Response {
            ok: true,
            text: Some(text),
            ..Response::new()
        },
        Err(mut diagnostic) => {
            // The formatter reads one file on its own, so point its
            // diagnostic at that file's place in the request.
            diagnostic.span.source = SourceId(index as u32);

            Response::diagnosed(sources, &[diagnostic])
        }
    }
}

/// `diagnostic` as data, with the text `croft check` prints for it.
fn report(sources: &[Source], diagnostic: &Diagnostic) -> DiagnosticReport {
    let span = diagnostic.span;

    let file = match span.source {
        DEFAULT_MANIFEST_SOURCE => None,
        source => sources
            .get(source.0 as usize)
            .map(|source| source.name.clone()),
    };

    DiagnosticReport {
        file,
        line: span.line,
        column: span.column,
        message: diagnostic.message.clone(),
        rendered: render_diagnostic(sources, diagnostic),
    }
}

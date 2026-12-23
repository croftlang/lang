//! The C an adapter names in its decorator, `@adapter(engine.screen_clear,
//! native: ["../platform/desktop.c"], libraries: ["sdl3"])`, and the C a
//! target builds: that of every adapter it takes, each file and library
//! once. An adapter a target doesn't take builds nothing there, so a
//! Spectrum build never sees a desktop's SDL files.

use std::fs;
use std::path::{Path, PathBuf};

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

/// A header Croft copies beside the C files a target builds: every `.h` in
/// the folder of each of them. program.c includes each one, so the natives
/// the adapters call are declared by the user's own headers.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeHeader {
    /// The header on this machine.
    pub path: PathBuf,
    /// The prefix of the package whose C file it's beside, or `None` for
    /// the program's own.
    pub package: Option<String>,
}

impl NativeHeader {
    /// The name the header is copied to and included by: its own for the
    /// program's, with the package's name in front for a package's unless
    /// it starts with it already (see `copy_name`).
    pub fn copy_name(&self, program: &Program) -> String {
        let package = (self.package.as_ref()).map(|prefix| {
            (program.package_names.get(prefix))
                .unwrap_or(prefix)
                .as_str()
        });

        copy_name(package, file_name(&self.path))
    }
}

impl Program {
    /// The headers `target` copies beside the generated C: those in the
    /// folder of each C file it builds, each folder once, in the order
    /// `target_c` gives the files, each folder's headers sorted by name.
    pub fn target_headers(&self, target: &str) -> Vec<NativeHeader> {
        headers_beside(&self.target_c(target).native)
    }
}

/// Every header in the folder of each of `files` that's on this machine,
/// each folder once, in the order of the files, each folder's headers
/// sorted by name.
pub fn headers_beside(files: &[NativeFile]) -> Vec<NativeHeader> {
    let mut folders: Vec<(PathBuf, Option<String>)> = Vec::new();

    for file in files {
        let Some(folder) = file
            .on_disk()
            .and_then(|path| path.parent().map(Path::to_path_buf))
        else {
            continue;
        };

        let key = (folder, file.package.clone());

        if !folders.contains(&key) {
            folders.push(key);
        }
    }

    (folders.into_iter())
        .flat_map(|(folder, package)| {
            (headers_in(&folder).into_iter()).map(move |path| NativeHeader {
                path,
                package: package.clone(),
            })
        })
        .collect()
}

/// Every `.h` file in `folder`, sorted, or none when it can't be read.
pub fn headers_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut headers: Vec<PathBuf> = (entries.filter_map(Result::ok))
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "h"))
        .collect();

    headers.sort();

    headers
}

/// The name a native file is copied to: its own for the program's, and
/// with the package's name in front for a package's, unless it starts
/// with it already.
pub fn copy_name(package: Option<&str>, name: &str) -> String {
    match package {
        Some(package) if !name.starts_with(&format!("{package}_")) => {
            format!("{package}_{name}")
        }
        _ => name.to_string(),
    }
}

/// The last part of a file's path.
pub fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

/// A function a header declares, as a careful scan of its text finds it:
/// a name followed by `(`, outside comments, strings and character
/// constants. That's every prototype and function-like macro, along with
/// calls in any code the header holds, which is all a check for whether a
/// native is declared needs. It's no C parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    /// What's written from the end of the last declaration up to the `)`
    /// that closes the parameters, on one line: `void lamp(int level)`.
    pub declaration: String,
}

/// Each function `header` declares (see `Declared`), in the order written.
pub fn declared_functions(header: &str) -> Vec<Declared> {
    let code = without_comments(header);
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let byte = bytes[at];

        if !(byte.is_ascii_alphabetic() || byte == b'_') {
            at += 1;
            continue;
        }

        let start = at;

        while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
            at += 1;
        }

        let name = &code[start..at];
        let mut next = at;

        while next < bytes.len() && bytes[next].is_ascii_whitespace() {
            next += 1;
        }

        if bytes.get(next) != Some(&b'(') {
            continue;
        }

        // A declaration may run over several lines: it starts after the
        // last `;`, `}` or `{`, or after the last preprocessor line.
        let begins = (code[..start].rfind([';', '}', '{']))
            .map_or(0, |end| end + 1)
            .max(line_start_after_directive(&code, start));

        let mut depth = 0;
        let mut end = next;

        while end < bytes.len() {
            match bytes[end] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;

                    if depth == 0 {
                        end += 1;
                        break;
                    }
                }
                _ => {}
            }

            end += 1;
        }

        let declaration: Vec<&str> = code[begins..end].split_whitespace().collect();

        found.push(Declared {
            name: name.to_string(),
            declaration: declaration.join(" ").replace("( ", "(").replace(" )", ")"),
        });
    }

    found
}

/// Where a declaration ending at `at` can start once preprocessor lines
/// are left out: after the end of the last line starting with `#`.
fn line_start_after_directive(code: &str, at: usize) -> usize {
    let mut start = 0;
    let mut line_start = 0;

    for line in code[..at].split_inclusive('\n') {
        if line.trim_start().starts_with('#') {
            start = line_start + line.len();
        }

        line_start += line.len();
    }

    start.min(at)
}

/// `text` with each comment, string and character constant turned into
/// spaces, keeping line breaks, so nothing in them reads as a name.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;

    let blank = |out: &mut Vec<u8>, byte: u8| out.push(if byte == b'\n' { b'\n' } else { b' ' });

    while at < bytes.len() {
        match (bytes[at], bytes.get(at + 1)) {
            (b'/', Some(b'*')) => {
                let end = text[at + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| at + 2 + end + 2);

                for &byte in &bytes[at..end] {
                    blank(&mut out, byte);
                }

                at = end;
            }
            (b'/', Some(b'/')) => {
                let end = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
                out.extend(std::iter::repeat_n(b' ', end - at));
                at = end;
            }
            (quote @ (b'"' | b'\''), _) => {
                let mut end = at + 1;

                while end < bytes.len() && bytes[end] != quote && bytes[end] != b'\n' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }

                let end = (end + 1).min(bytes.len());

                for &byte in &bytes[at..end] {
                    blank(&mut out, byte);
                }

                at = end;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }

    String::from_utf8(out).unwrap_or_default()
}

/// The names in headers, found by a scan of their text.
#[cfg(test)]
mod tests {
    use super::*;

    /// The name of each function `header` declares.
    fn names(header: &str) -> Vec<String> {
        (declared_functions(header).into_iter())
            .map(|declared| declared.name)
            .collect()
    }

    #[test]
    fn finds_prototypes_and_function_like_macros() {
        let header = "#ifndef LAMP_H\n#define LAMP_H\n#include \"program.h\"\n\nlong lamp_light(long level);\nvoid lamp_dim (int level,\n    int fade);\n#define lamp_off() lamp_dim(0, 0)\n#endif\n";

        assert_eq!(
            names(header),
            ["lamp_light", "lamp_dim", "lamp_off", "lamp_dim"]
        );
    }

    #[test]
    fn leaves_out_names_in_comments_and_strings() {
        let header = "/* lamp_light(level) */\n// lamp_dim(level)\nconst char *lamp_name(void); /* \"x\" */\n#define LAMP \"lamp_glow(\"\n";

        assert_eq!(names(header), ["lamp_name"]);
    }

    #[test]
    fn quotes_each_declaration_on_one_line() {
        let header = "#include \"program.h\"\n\nvoid lamp_light(lamp_light_level level,\n    croft_int *out);\nlong lamp_dim( long level );\n";

        let declared = declared_functions(header);

        assert_eq!(
            declared[0].declaration,
            "void lamp_light(lamp_light_level level, croft_int *out)"
        );
        assert_eq!(declared[1].declaration, "long lamp_dim(long level)");
    }
}

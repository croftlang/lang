//! The C an adapter names in its decorator, `@adapter(engine.screen_clear,
//! native: ["../platform/desktop.c"], libraries: ["sdl3"])`, with any
//! assembly it names in `assembly:`, and what a target builds: that of
//! every adapter it takes, each file and library once. An adapter a target
//! doesn't take builds nothing there, so a Spectrum build never sees a
//! desktop's SDL files.

use std::fs;
use std::path::{Path, PathBuf};

use croft_syntax::ast::Identifier;

use crate::program::Program;

/// The C files an adapter's `native:` names, the assembly files its
/// `assembly:` names and the C libraries its `libraries:` names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdapterC {
    pub native: Vec<NativeFile>,
    pub assembly: Vec<NativeFile>,
    /// Each library by the name the linker uses, such as `sdl3`.
    pub libraries: Vec<String>,
}

/// One C or assembly file an adapter names.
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
    /// Each assembly file once, in the same order.
    pub assembly: Vec<NativeFile>,
    /// Each library once, in the same order.
    pub libraries: Vec<String>,
}

impl Program {
    /// The C files, assembly files and libraries `target` builds: those of
    /// every adapter `croft check` bound to a port on it.
    pub fn target_c(&self, target: &str) -> TargetC {
        let mut c = TargetC::default();

        let bound = (self.facts.bindings.get(target).into_iter()).flatten();

        for (_, adapter) in bound {
            let key = (adapter.context.clone(), adapter.name.clone());

            let Some(named) = self.facts.adapter_c.get(&key) else {
                continue;
            };

            add_files(&mut c.native, &named.native);
            add_files(&mut c.assembly, &named.assembly);

            for library in &named.libraries {
                if !c.libraries.contains(library) {
                    c.libraries.push(library.clone());
                }
            }
        }

        c
    }
}

/// Adds each of `files` to `built` that isn't there already.
fn add_files(built: &mut Vec<NativeFile>, files: &[NativeFile]) {
    for file in files {
        let there =
            (built.iter()).any(|other| other.path == file.path && other.package == file.package);

        if !there {
            built.push(file.clone());
        }
    }
}

/// The endings of the assembly files `assembly:` takes: those every
/// compiler driver Croft supports hands to its assembler, ca65 through
/// `cl65`, z80asm through `zcc` and gas through gcc and clang.
pub const ASSEMBLY_ENDINGS: [&str; 3] = [".s", ".S", ".asm"];

/// Whether `path` ends in one of `ASSEMBLY_ENDINGS`.
pub fn is_assembly(path: &str) -> bool {
    ASSEMBLY_ENDINGS.iter().any(|ending| path.ends_with(ending))
}

/// A header Croft copies beside the C and assembly files a target builds:
/// every `.h` in the folder of each of them. program.c includes each one
/// that declares a native the program calls, so the natives the adapters
/// call are declared by the user's own headers. An include file, an `.inc`
/// in one of those folders, is copied the same way but never included.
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
    /// folder of each C or assembly file it builds, each folder once, in
    /// the order `target_c` gives the files, C first, each folder's
    /// headers sorted by name.
    pub fn target_headers(&self, target: &str) -> Vec<NativeHeader> {
        headers_beside(&self.target_files(target))
    }

    /// The include files `target` copies beside the generated C: every
    /// `.inc` in the folder of each C or assembly file it builds, in the
    /// order `target_headers` gives headers. They're copied for the
    /// assembly to include, and program.c never includes them.
    pub fn target_include_files(&self, target: &str) -> Vec<NativeHeader> {
        files_beside(&self.target_files(target), "inc")
    }

    /// Every C file `target` builds, then every assembly file.
    fn target_files(&self, target: &str) -> Vec<NativeFile> {
        let c = self.target_c(target);

        (c.native.into_iter()).chain(c.assembly).collect()
    }
}

/// Every header in the folder of each of `files` that's on this machine,
/// each folder once, in the order of the files, each folder's headers
/// sorted by name.
pub fn headers_beside(files: &[NativeFile]) -> Vec<NativeHeader> {
    files_beside(files, "h")
}

/// Every file ending in `.<ending>` in the folder of each of `files` that's
/// on this machine, each folder once, in the order of the files, each
/// folder's sorted by name.
fn files_beside(files: &[NativeFile], ending: &str) -> Vec<NativeHeader> {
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
            (files_in(&folder, ending).into_iter()).map(move |path| NativeHeader {
                path,
                package: package.clone(),
            })
        })
        .collect()
}

/// Every `.h` file in `folder`, sorted, or none when it can't be read.
pub fn headers_in(folder: &Path) -> Vec<PathBuf> {
    files_in(folder, "h")
}

/// Every file ending in `.<ending>` in `folder`, sorted, or none when it
/// can't be read.
fn files_in(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut headers: Vec<PathBuf> = (entries.filter_map(Result::ok))
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == ending))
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

/// The words of C that a declaration may write before `(` or `;` but that
/// never name what it declares.
const C_WORDS: [&str; 32] = [
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else",
    "enum", "extern", "float", "for", "goto", "if", "int", "long", "register", "return", "short",
    "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void",
    "volatile", "while",
];

/// Every name `text`, a header or Croft's own C, declares at file scope, as
/// a careful scan of its text finds them: each macro `#define` names, each
/// function, variable and type a declaration names, and each constant of an
/// `enum`. Fields, parameters, struct tags and what a body or a macro
/// holds are left out, as are names in comments and strings. It's no C
/// parser, and may find a name or two more than C would, which is all
/// keeping Croft's names clear of the user's needs.
pub fn declared_names(text: &str) -> Vec<String> {
    let code = without_comments(text);
    let mut found: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !C_WORDS.contains(&name) && !name.starts_with("__") && !found.iter().any(|n| n == name) {
            found.push(name.to_string());
        }
    };

    // A preprocessor line, with any lines it goes on to, gives only the
    // name it defines, if it's a `#define`.
    let mut lines = String::new();
    let mut going_on = false;

    for line in code.split_inclusive('\n') {
        let directive = going_on || line.trim_start().starts_with('#');

        if !going_on {
            let defined = (line.trim_start().strip_prefix('#'))
                .and_then(|rest| rest.trim_start().strip_prefix("define"));

            if let Some(rest) = defined.filter(|rest| rest.starts_with([' ', '\t'])) {
                let name: String = (rest.trim_start().chars())
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();

                if !name.is_empty() {
                    add(&name);
                }
            }
        }

        going_on = directive && line.trim_end().ends_with('\\');

        match directive {
            true => lines.push('\n'),
            false => lines.push_str(line),
        }
    }

    let tokens = c_tokens(&lines);

    // What each open brace is: an enum's list, or anything else.
    let mut braces: Vec<bool> = Vec::new();
    let mut parens = 0;
    // After `=` at file scope or in an enum's list, up to the next `,` or
    // `;`, names are values.
    let mut value = false;

    for (at, token) in tokens.iter().enumerate() {
        let next = tokens.get(at + 1).map(String::as_str);
        let before = at.checked_sub(1).map(|at| tokens[at].as_str());

        match token.as_str() {
            "{" => {
                let enum_list = (tokens[..at].iter().rev().take(2)).any(|token| token == "enum");
                braces.push(enum_list);
                value = false;
                continue;
            }
            "}" => {
                braces.pop();
                value = false;
                continue;
            }
            "(" => parens += 1,
            ")" => parens -= 1,
            "=" if parens == 0 => value = true,
            "," | ";" if parens == 0 => value = false,
            _ => {}
        }

        let is_name = token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');

        if !is_name || value {
            continue;
        }

        let tagged = before.is_some_and(|before| ["struct", "union", "enum"].contains(&before));

        match braces.last() {
            // File scope: a function's name before its `(`, a pointer's in
            // `(*name)`, and any other name before what ends it.
            None => {
                let pointer = before == Some("*")
                    && at >= 2
                    && tokens[at - 2] == "("
                    && next == Some(")")
                    && parens == 1;

                let named =
                    parens == 0 && !tagged && matches!(next, Some("(" | ";" | "," | "=" | "["));

                if named || pointer {
                    add(token);
                }
            }
            // An enum's constants, before `,`, `=` or the closing brace.
            Some(true) if parens == 0 && matches!(next, Some("," | "=" | "}")) => add(token),
            Some(_) => {}
        }
    }

    found
}

/// `code`'s tokens, for `declared_names`: each name or number whole, and
/// each other character but white space alone.
fn c_tokens(code: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = code.chars().peekable();

    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }

        let mut token = c.to_string();

        if c.is_ascii_alphanumeric() || c == '_' {
            while let Some(&next) = chars.peek() {
                if !(next.is_ascii_alphanumeric() || next == '_') {
                    break;
                }

                token.push(next);
                chars.next();
            }
        }

        tokens.push(token);
    }

    tokens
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

    /// Every name a header declares at file scope, of each kind, and none
    /// it only uses: parameters, fields, tags, values, a macro's body.
    #[test]
    fn finds_every_name_a_header_declares() {
        let header = "#ifndef LAMP_H\n#define LAMP_H\n#include \"program.h\"\n\
                      #define LAMP_MOST(a, b) \\\n    lamp_most(a, b)\n\
                      /* long lamp_hidden; */\n\
                      extern long lamp_level, lamp_levels[4];\n\
                      static const int lamp_start = LAMP_DIM;\n\
                      typedef long lamp_number;\n\
                      typedef struct lamp_shade { int width; Shop_Item item; } lamp_shade;\n\
                      struct lamp_tag;\n\
                      typedef void (*lamp_handler)(int (*inner)(void), long level);\n\
                      enum lamp_colour { lamp_Red, lamp_Green = lamp_Red + 2, lamp_Blue };\n\
                      void lamp_light(const Shop_Item *item, long level);\n\
                      static int lamp_inline(int x) { int lamp_inside = x; return lamp_called(x); }\n\
                      #endif\n";

        assert_eq!(
            declared_names(header),
            [
                "LAMP_H",
                "LAMP_MOST",
                "lamp_level",
                "lamp_levels",
                "lamp_start",
                "lamp_number",
                "lamp_shade",
                "lamp_handler",
                "lamp_Red",
                "lamp_Green",
                "lamp_Blue",
                "lamp_light",
                "lamp_inline",
            ]
        );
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

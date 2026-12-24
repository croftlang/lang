//! Checking the C each adapter names in its decorator, `@adapter(port,
//! native: [...], assembly: [...], libraries: [...])`, and reporting the
//! places croft.toml used to name it: a target's `native` and `libraries`,
//! and `[adapter.<module>]` tables.

use croft_syntax::ast::{AdapterDecl, FileLocation, Identifier};

use super::manifest::and_list;
use super::Checker;
use crate::manifest::{
    generated_file, generated_stem, is_plain_file, is_plain_library, library_error, AdapterFiles,
    Manifest,
};
use crate::native::{is_assembly, AdapterC, NativeFile};
use crate::program::Context;

impl<'a> Checker<'a> {
    /// Each adapter's `native:` files are `.c` files and its `assembly:`
    /// files `.s`, `.S` or `.asm` files, with plain names, read from the
    /// folder of the adapter's own file, inside its program or package and
    /// there on the disk, and its `libraries:` have plain names. What each
    /// names is kept for the targets that take it.
    pub(super) fn check_adapter_c(&mut self) {
        let program = self.program;
        let mut faulty = Vec::new();

        for context in program.contexts.values() {
            if context.is_standard {
                continue;
            }

            for adapter in &context.adapters {
                let before = self.errors.len();
                let key = (context.name.name.clone(), adapter.name.name.clone());

                if let Some(c) = self.adapter_c(context, adapter) {
                    self.facts.adapter_c.insert(key.clone(), c);
                }

                // Its headers can't be looked for until its C files are right.
                if self.errors.len() > before {
                    faulty.push(key);
                }
            }
        }

        self.check_native_declarations(&faulty);
    }

    /// The C `adapter` names, when it names any, reporting each path or
    /// library that's wrong.
    fn adapter_c(&mut self, context: &Context, adapter: &AdapterDecl) -> Option<AdapterC> {
        let decorator = adapter.operations.first()?.decorator("adapter")?;

        let native = decorator.texts("native");
        let assembly = decorator.texts("assembly");
        let libraries = decorator.texts("libraries");

        if native.is_empty() && assembly.is_empty() && libraries.is_empty() {
            return None;
        }

        let location = self.program.locations.get(&adapter.name.span.source);
        let package = context.package().map(str::to_string);

        let mut c = AdapterC::default();

        let port = adapter.port.text();

        for written in native {
            let file =
                self.native_file(&written, Kind::Native, &port, location, package.as_deref());
            c.native.extend(file);
        }

        for written in assembly {
            let file = self.native_file(
                &written,
                Kind::Assembly,
                &port,
                location,
                package.as_deref(),
            );
            c.assembly.extend(file);
        }

        for library in libraries {
            if !is_plain_library(&library.name) {
                let error = library_error(&library);
                self.error(error.message, error.span);

                continue;
            }

            if !c.libraries.contains(&library.name) {
                c.libraries.push(library.name);
            }
        }

        Some(c)
    }

    /// The file `written` names in the list `kind` says, from the folder of
    /// the file at `location`, or the error for it. `port` is the port the
    /// adapter fills, for the examples.
    fn native_file(
        &mut self,
        written: &Identifier,
        kind: Kind,
        port: &str,
        location: Option<&FileLocation>,
        package: Option<&str>,
    ) -> Option<NativeFile> {
        let path = &written.name;

        if let Some(message) = kind.ending_error(path, port) {
            self.error(message, written.span);
            return None;
        }

        let what = kind.what();

        if !is_plain_file(path) {
            let message = format!(
                "{what} `{path}` needs a name of ASCII letters, digits, `_`, `-` and `.`, not starting with `-` or `.`, such as `platform/desktop.{}`",
                kind.ending()
            );

            self.error(message, written.span);
            return None;
        }

        let source = location.map_or("", |location| location.path.as_str());

        let Some(resolved) = from_file(source, path) else {
            let (place, goes) = match package {
                Some(package) => (format!("package `{package}`"), "the package does"),
                None => ("the project".to_string(), "the project does"),
            };

            let message = format!(
                "{what} `{path}` isn't inside {place}: an adapter's {} files must be, so they go wherever {goes}. The path is read from the folder of `{source}`, the file the adapter is in",
                kind.language()
            );

            self.error(message, written.span);
            return None;
        };

        // A package's files are copied with its name in front, so only the
        // program's own can take the name of a file Croft writes.
        if let Some(generated) = generated_file(&resolved).filter(|_| package.is_none()) {
            let message = format!(
                "{what} `{path}` would replace Croft's own `{generated}` in each target's folder: rename it"
            );

            self.error(message, written.span);
            return None;
        }

        // Nor can an assembly file take the name of one of Croft's C files
        // with another ending, since both would build to one object file.
        let stem =
            generated_stem(&resolved).filter(|_| package.is_none() && kind == Kind::Assembly);

        if let Some(generated) = stem {
            let object = generated.replace(".c", ".o");
            let message = format!(
                "{what} `{path}` has the same name as Croft's own `{generated}`, and both would build to `{object}` in each target's folder: rename it"
            );

            self.error(message, written.span);
            return None;
        }

        let folder = location.and_then(|location| location.folder.clone());

        if let Some(folder) = &folder {
            if !folder.join(&resolved).is_file() {
                let message = format!(
                    "{what} `{resolved}` doesn't exist: `{path}` is read from the folder of `{source}`, the file the adapter is in"
                );

                self.error(message, written.span);
                return None;
            }
        }

        Some(NativeFile {
            path: resolved,
            written: written.clone(),
            package: package.map(str::to_string),
            folder,
        })
    }

    /// The places croft.toml named an adapter's C before it moved into the
    /// decorator: a target's `native` and `libraries`, and the program's
    /// `[adapter.<module>]` tables with their machines' tables. Each is an
    /// error showing the decorator to write in its place.
    pub(super) fn report_old_native(&mut self, manifest: &Manifest) {
        for target in &manifest.targets {
            let first = (target.native.first()).or(target.libraries.first());

            let Some(first) = first else {
                continue;
            };

            let written = |items: &[Identifier]| -> Vec<String> {
                items.iter().map(|item| item.name.clone()).collect()
            };

            let files = written(&target.native);
            let libraries = written(&target.libraries);

            // A port the target maps to an adapter of the program's own,
            // whose file the paths are written from.
            let taken = (self.facts.bindings.get(&target.name.name).into_iter())
                .flatten()
                .find_map(|(port, adapter)| {
                    let context = self.program.contexts.get(&adapter.context)?;

                    if context.is_standard || context.package().is_some() {
                        return None;
                    }

                    let declared =
                        (context.adapters.iter()).find(|a| a.name.name == adapter.name)?;

                    Some((format!("{}.{}", port.context, port.name), declared))
                });

            let (port, place, source) = match taken {
                Some((port, adapter)) => {
                    let source = self.source_path(adapter);
                    let place = place_of(adapter, &source);

                    (port, place, source)
                }
                None => ("<module>.<port>".to_string(), String::new(), String::new()),
            };

            let c_files: Vec<String> = (files.iter())
                .filter(|file| !file.ends_with(".h"))
                .map(|file| relative_to(&source, file))
                .collect();

            let headers: Vec<String> = (files.iter())
                .filter(|file| file.ends_with(".h"))
                .map(|file| format!("`{file}`"))
                .collect();

            let decorator = decorator_line(&port, &c_files, &libraries);
            let target_name = &target.name.name;

            let mut message = format!(
                "`native` and `libraries` don't go under `[target.{target_name}]` any more: an adapter names its own C, and a target builds the C of the adapters it takes."
            );

            match c_files.is_empty() {
                true => message.push_str(&format!(
                    " Put each library on the adapters whose C calls it, such as `{decorator}`{place}."
                )),
                false => message.push_str(&format!(
                    " Put each file on the adapters that call its natives, such as `{decorator}`{place}, since a path is read from the folder of the adapter's file."
                )),
            }

            if !headers.is_empty() {
                let need = match headers.len() {
                    1 => "needs",
                    _ => "need",
                };

                message.push_str(&format!(
                    " Croft copies every `.h` beside a C file it builds, so {} {need} no line.",
                    and_list(&headers)
                ));
            }

            self.error(message, first.span);
        }

        for table in &manifest.adapters {
            self.report_adapter_table(table);
        }
    }

    /// The error for an `[adapter.<module>]` table, and for each machine's
    /// table in it.
    fn report_adapter_table(&mut self, table: &AdapterFiles) {
        let module = &table.name.name;

        // The module's first adapter, whose decorator the C goes on.
        let adapter = (self.program.contexts.get(module))
            .filter(|context| context.package().is_none())
            .and_then(|context| context.adapters.first());

        let (port, place, source) = match adapter {
            Some(adapter) => {
                let source = self.source_path(adapter);
                let place = place_of(adapter, &source);

                (adapter.port.text(), place, source)
            }
            None => ("<module>.<port>".to_string(), String::new(), String::new()),
        };

        let c_files = |files: &[Identifier]| -> Vec<String> {
            (files.iter())
                .filter(|file| !file.name.ends_with(".h"))
                .map(|file| relative_to(&source, &file.name))
                .collect()
        };

        let libraries: Vec<String> = (table.libraries.iter())
            .map(|library| library.name.clone())
            .collect();

        let decorator = decorator_line(&port, &c_files(&table.native), &libraries);

        // A table of machines' tables alone has no C of its own to show in
        // a decorator, so only each machine's error is reported.
        let own_c = !table.native.is_empty() || !table.libraries.is_empty();

        let message = format!(
            "croft.toml doesn't take `[adapter.{module}]` any more: an adapter names its own C, as in `{decorator}`{place}, since a path is read from the folder of the adapter's file. A target builds that C when it takes the adapter, and Croft copies every `.h` beside it."
        );

        if own_c || table.machines.is_empty() {
            self.error(message, table.name.span);
        }

        for machine in &table.machines {
            let files = c_files(&machine.native);
            let named = match files.is_empty() {
                true => String::new(),
                false => format!(" that names `native: {}`", strings(&files)),
            };

            let machine_name = &machine.name.name;

            let message = format!(
                "croft.toml doesn't take `[adapter.{module}.{machine_name}]` any more: C for one machine goes on an adapter of its own, such as one in a module `{module}_{machine_name}`{named}, and the adapters table of the machine's target takes that adapter."
            );

            self.error(message, machine.name.span);
        }
    }

    /// The path of the file `adapter` is written in, from its program's or
    /// package's folder, or empty when nothing said where it is.
    fn source_path(&self, adapter: &AdapterDecl) -> String {
        (self.program.locations.get(&adapter.name.span.source))
            .map_or(String::new(), |location| location.path.clone())
    }
}

/// Which list of `@adapter` a file is named in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `native:`, the C files.
    Native,
    /// `assembly:`, the assembly files.
    Assembly,
}

impl Kind {
    /// What a message calls a file in the list.
    fn what(self) -> &'static str {
        match self {
            Kind::Native => "native file",
            Kind::Assembly => "assembly file",
        }
    }

    /// The language the list's files are written in.
    fn language(self) -> &'static str {
        match self {
            Kind::Native => "C",
            Kind::Assembly => "assembly",
        }
    }

    /// The ending of an example file in the list, without the `.`.
    fn ending(self) -> &'static str {
        match self {
            Kind::Native => "c",
            Kind::Assembly => "s",
        }
    }

    /// The error for a file at `path` whose ending the list doesn't take,
    /// or `None` when it takes it. `port` is the port the adapter fills,
    /// for the example that moves a file to the other list.
    fn ending_error(self, path: &str, port: &str) -> Option<String> {
        match self {
            Kind::Native if path.ends_with(".h") => Some(format!(
                "native file `{path}` is a header: `native:` names only `.c` files, and Croft copies every `.h` in the folder of a C file it builds"
            )),
            Kind::Native if is_assembly(path) => Some(format!(
                "native file `{path}` is assembly: `native:` names only `.c` files, so put it in `assembly:`, as in `@adapter({port}, assembly: \"{path}\")`"
            )),
            Kind::Native if !path.ends_with(".c") => Some(format!(
                "native file `{path}` isn't a C file: `native:` names the `.c` files that hold an adapter's natives"
            )),
            Kind::Assembly if path.ends_with(".c") => Some(format!(
                "assembly file `{path}` is C: `assembly:` names only `.s`, `.S` and `.asm` files, so put it in `native:`, as in `@adapter({port}, native: \"{path}\")`"
            )),
            Kind::Assembly if path.ends_with(".h") || path.ends_with(".inc") => Some(format!(
                "assembly file `{path}` is {}: `assembly:` names only `.s`, `.S` and `.asm` files, and Croft copies every `.h` and `.inc` in the folder of a file it builds",
                match path.ends_with(".h") {
                    true => "a header",
                    false => "an include file",
                }
            )),
            Kind::Assembly if !is_assembly(path) => Some(format!(
                "assembly file `{path}` needs to end in `.s`, `.S` or `.asm`, the endings a target's `cc` hands to its assembler: rename it"
            )),
            _ => None,
        }
    }
}

/// `path`, written from the folder of the file at `source`, as a path from
/// the folder of the program or package both are in: `src/engine/screen.croft`
/// and `../platform/desktop.c` give `src/platform/desktop.c`. `None` when
/// it leaves that folder or starts at the top of the disk.
fn from_file(source: &str, path: &str) -> Option<String> {
    let from_top = path.starts_with(['/', '\\']) || path.contains(':');

    if from_top {
        return None;
    }

    let mut parts: Vec<&str> = source.split('/').collect();
    parts.pop();

    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }

    (!parts.is_empty()).then(|| parts.join("/"))
}

/// `path`, from the program's folder, written from the folder of the file
/// at `source`, also from the program's folder: `src/platform/desktop.c`
/// from `src/engine/screen.croft` is `../platform/desktop.c`.
fn relative_to(source: &str, path: &str) -> String {
    let mut from: Vec<&str> = source.split('/').filter(|part| !part.is_empty()).collect();
    from.pop();

    let to: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();

    let shared = (from.iter().zip(&to)).take_while(|(a, b)| a == b).count();

    let ups = std::iter::repeat_n("..", from.len() - shared);
    let rest = to[shared..].iter().copied();

    ups.chain(rest).collect::<Vec<&str>>().join("/")
}

/// Where `adapter` is written, for a message: ` above `fn clear` in
/// `src/screen.croft``, leaving out the file when nothing said where it is.
fn place_of(adapter: &AdapterDecl, source: &str) -> String {
    match source.is_empty() {
        true => format!(" above `fn {}`", adapter.name.name),
        false => format!(" above `fn {}` in `{source}`", adapter.name.name),
    }
}

/// `@adapter(port, native: [...], libraries: [...])`, leaving out a list
/// that's empty.
fn decorator_line(port: &str, files: &[String], libraries: &[String]) -> String {
    let mut arguments = vec![port.to_string()];

    if !files.is_empty() {
        arguments.push(format!("native: {}", strings(files)));
    }

    if !libraries.is_empty() {
        arguments.push(format!("libraries: {}", strings(libraries)));
    }

    format!("@adapter({})", arguments.join(", "))
}

/// `["a.c", "b.c"]`, as Croft writes a list of strings.
fn strings(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();

    format!("[{}]", quoted.join(", "))
}

/// Tests for reading paths from a file's folder.
#[cfg(test)]
mod tests {
    use super::{from_file, relative_to};

    #[test]
    fn reads_a_path_from_the_folder_of_its_file() {
        assert_eq!(
            from_file("src/engine/screen.croft", "../platform/desktop.c").as_deref(),
            Some("src/platform/desktop.c")
        );
        assert_eq!(
            from_file("screen.croft", "./c/desktop.c").as_deref(),
            Some("c/desktop.c")
        );
        assert_eq!(from_file("screen.croft", "../desktop.c"), None);
        assert_eq!(from_file("src/screen.croft", "/usr/desktop.c"), None);
        assert_eq!(from_file("src/screen.croft", "C:\\desktop.c"), None);
    }

    #[test]
    fn writes_a_path_from_the_folder_of_a_file() {
        assert_eq!(
            relative_to("src/engine/screen.croft", "src/platform/desktop.c"),
            "../platform/desktop.c"
        );
        assert_eq!(relative_to("screen.croft", "c/desktop.c"), "c/desktop.c");
        assert_eq!(relative_to("", "c/desktop.c"), "c/desktop.c");
        assert_eq!(
            relative_to(
                "src/engine/rendering/renderer.croft",
                "src/platform/rendering/desktop.c"
            ),
            "../../platform/rendering/desktop.c"
        );
    }
}

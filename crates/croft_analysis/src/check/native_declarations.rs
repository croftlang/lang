//! Each native an adapter calls must be declared by a header Croft copies
//! beside the adapter's C or assembly, in the folder of a C or assembly
//! file it names, since program.c includes those headers and writes no
//! prototypes of its own.
//! A header found by a careful scan of its text (`declared_functions`), not
//! a C parser. A native still declared in the shape natives had before,
//! with a `croft_unit *` or `croft_string_view`, is an error showing the
//! plain C to write instead. An `@extern` function whose C name such a
//! header declares too is an error, since C outside the program calls it by
//! that name, so codegen can't give it another as it does Croft's other C
//! names (`program/own_names.rs` in croft_codegen).

use std::fs;

use croft_syntax::ast::{AdapterDecl, Expr, ExprKind, Identifier};

use super::Checker;
use crate::naming::c_name;
use crate::native::{
    declared_functions, declared_names, file_name, headers_beside, is_assembly, AdapterC, Declared,
    NativeFile,
};
use crate::program::Context;
use crate::symbols::SymbolKind;
use crate::types::Type;

/// What a parameter of a native declared the old way takes, which plain C
/// natives never do.
const OLD_SHAPES: [&str; 5] = [
    "croft_unit",
    "croft_string_view",
    "croft_bytes_view",
    "croft_bytes_writer",
    "croft_result_",
];

impl<'a> Checker<'a> {
    /// Reports each native an adapter calls that no header beside its C
    /// declares, or that a header declares the old way.
    /// An adapter in `faulty`, whose C files had a mistake reported, is
    /// left out, as is one in a file read from no folder.
    pub(super) fn check_native_declarations(&mut self, faulty: &[(String, String)]) {
        let program = self.program;

        for context in program.contexts.values() {
            if context.is_standard {
                continue;
            }

            for adapter in &context.adapters {
                let key = (context.name.name.clone(), adapter.name.name.clone());
                let location = program.locations.get(&adapter.name.span.source);
                let on_disk = location.is_some_and(|location| location.folder.is_some());

                if !faulty.contains(&key) && on_disk {
                    self.check_adapter_natives(context, adapter);
                }
            }
        }

        self.check_extern_names(faulty);
    }

    /// Reports each `@extern` function whose C name a header beside an
    /// adapter's C declares too. Codegen gives its other C names another
    /// name when they meet one the user's C declares, but C outside the
    /// program calls an `@extern` function by its C name, so that one has
    /// to stay as it is.
    fn check_extern_names(&mut self, faulty: &[(String, String)]) {
        let program = self.program;
        let mut files = Vec::new();

        for context in program.contexts.values() {
            for adapter in &context.adapters {
                let key = (context.name.name.clone(), adapter.name.name.clone());

                if context.is_standard || faulty.contains(&key) {
                    continue;
                }

                let named = self.facts.adapter_c.get(&key);
                files.extend(named.into_iter().flat_map(named_files));
            }
        }

        let mut headers: Vec<(String, Vec<String>)> = Vec::new();

        for header in headers_beside(&files) {
            let name = file_name(&header.path).to_string();

            if headers.iter().any(|(seen, _)| *seen == name) {
                continue;
            }

            let text = fs::read_to_string(&header.path).unwrap_or_default();
            headers.push((name, declared_names(&text)));
        }

        if headers.is_empty() {
            return;
        }

        for context in program.contexts.values() {
            let external = (context.functions.iter()).filter(|function| function.has("extern"));

            for function in external {
                let c = c_name(&context.name.name, &function.name.name);

                let Some((header, _)) = (headers.iter()).find(|(_, names)| names.contains(&c))
                else {
                    continue;
                };

                let message = format!(
                    "`{name}` is `@extern`, so C outside the program calls it by its C name, `{c}`, and `{header}` declares `{c}` too. Croft can't give an `@extern` function another C name, so rename `{name}` or the `{c}` in `{header}`",
                    name = function.name.name
                );

                self.error(message, function.name.span);
            }
        }
    }

    /// The natives `adapter` calls, against the headers in the folders of
    /// the C and assembly files it names.
    fn check_adapter_natives(&mut self, context: &Context, adapter: &AdapterDecl) {
        let mut calls = Vec::new();

        for operation in &adapter.operations {
            if let Some(body) = &operation.body {
                native_calls(body, &mut calls);
            }
        }

        if calls.is_empty() {
            return;
        }

        let key = (context.name.name.clone(), adapter.name.name.clone());
        let files: Vec<NativeFile> = (self.facts.adapter_c.get(&key).into_iter())
            .flat_map(named_files)
            .collect();

        let headers: Vec<(String, Vec<Declared>)> = (headers_beside(&files).into_iter())
            .map(|header| {
                let text = fs::read_to_string(&header.path).unwrap_or_default();
                (
                    file_name(&header.path).to_string(),
                    declared_functions(&text),
                )
            })
            .collect();

        for (name, call) in calls {
            // A `Result` or `Option` from `native` is an error of its own,
            // which says what C gives back instead.
            let wraps = matches!(
                self.facts.types.get(&call.id),
                Some(Type::Result(..) | Type::Option(_))
            );

            if wraps {
                continue;
            }

            let plain = self.plain_declaration(&name.name, call);

            let found = (headers.iter()).find_map(|(header, declared)| {
                (declared.iter())
                    .find(|declared| declared.name == name.name)
                    .map(|declared| (header, declared))
            });

            let Some((header, declared)) = found else {
                let message =
                    self.undeclared(context, adapter, &name.name, &headers, &files, &plain);
                self.error(message, name.span);
                continue;
            };

            let old =
                (OLD_SHAPES.iter()).any(|shape| parameters(&declared.declaration).contains(shape));

            if old {
                let message = format!(
                    "`{header}` declares `{}` the way natives were written before Croft 0.20: `{};`. A native now takes plain C values and gives back its result, so declare it as `{plain}` and change its C to match",
                    name.name, declared.declaration
                );

                self.error(message, name.span);
            }
        }
    }

    /// The message for `native` declared in none of `headers`.
    fn undeclared(
        &self,
        context: &Context,
        adapter: &AdapterDecl,
        native: &str,
        headers: &[(String, Vec<Declared>)],
        files: &[NativeFile],
        plain: &str,
    ) -> String {
        let Some(first) = files.first() else {
            return format!(
                "no header declares `native {native}`: name the C file that holds it after the port, such as `@adapter({port}, native: \"{module}.c\")`, and declare it in a header beside that file, such as `{module}.h` with `{plain}` in it",
                port = adapter.port.text(),
                module = context.name.name
            );
        };

        let c_file = first.path.rsplit('/').next().unwrap_or(&first.path);
        let header = c_file.rsplit_once('.').map_or(c_file, |(stem, _)| stem);

        if headers.is_empty() {
            return format!(
                "no header declares `native {native}`: there's no header beside the {} files the adapter names, so add one, such as `{header}.h` beside `{c_file}`, with `{plain}` in it",
                languages(files)
            );
        }

        let names: Vec<String> = headers
            .iter()
            .map(|(name, _)| format!("`{name}`"))
            .collect();

        format!(
            "no header declares `native {native}`: Croft looked in {}, beside the {} files the adapter names. Declare it in a header beside its {} file, such as `{plain}`",
            super::manifest::and_list(&names),
            languages(files),
            languages(files).replace(" and ", " or ")
        )
    }

    /// The plain C declaration of `native`, from the types `call` gives
    /// it, such as `long lamp_light(long level);`.
    fn plain_declaration(&self, native: &str, call: &Expr) -> String {
        let ExprKind::Native(_, arguments) = &call.kind else {
            return String::new();
        };

        let mut parameters: Vec<String> = (arguments.iter().enumerate())
            .map(|(index, argument)| {
                let ty = self.facts.types.get(&argument.value.id).cloned();
                let name = match (&argument.name, &argument.value.kind) {
                    (Some(name), _) => name.name.clone(),
                    (None, ExprKind::Name(name)) => name.clone(),
                    (None, ExprKind::Field(_, field)) => field.name.clone(),
                    _ => format!("argument_{}", index + 1),
                };

                let c = match ty {
                    Some(ty) => self.plain_parameter(&ty),
                    None => "long".to_string(),
                };

                match c.ends_with('*') {
                    true => format!("{c}{name}"),
                    false => format!("{c} {name}"),
                }
            })
            .collect();

        let result = self
            .facts
            .types
            .get(&call.id)
            .cloned()
            .unwrap_or(Type::Unit);

        let returns = match &result {
            Type::Unit | Type::Unknown => "void".to_string(),
            Type::Bool => "int".to_string(),
            Type::Int => "long".to_string(),
            Type::Float => "double".to_string(),
            Type::String => "const char *".to_string(),
            Type::Bytes => {
                parameters.push("unsigned char *out".to_string());
                parameters.push("long room".to_string());
                "long".to_string()
            }
            Type::Named(named) if self.is_plain(named) => "int".to_string(),
            other => {
                parameters.push(format!("{} *out", self.c_name_of(other)));
                "void".to_string()
            }
        };

        let parameters = match parameters.is_empty() {
            true => "void".to_string(),
            false => parameters.join(", "),
        };

        match returns.ends_with('*') {
            true => format!("{returns}{native}({parameters});"),
            false => format!("{returns} {native}({parameters});"),
        }
    }

    /// The plain C type of a native's parameter of type `ty`.
    fn plain_parameter(&self, ty: &Type) -> String {
        match ty {
            Type::Bool => "int".to_string(),
            Type::Int => "long".to_string(),
            Type::Float => "double".to_string(),
            Type::String => "const char *".to_string(),
            Type::Bytes => "const unsigned char *".to_string(),
            Type::Named(named) if self.is_plain(named) => "int".to_string(),
            other => format!("const {} *", self.c_name_of(other)),
        }
    }

    /// Whether `named` is an enum whose variants carry no fields, which C
    /// takes as a number.
    fn is_plain(&self, named: &crate::types::Resolved) -> bool {
        if named.kind != SymbolKind::Enum {
            return false;
        }

        let context = self.program.contexts.get(&named.context);
        let declared = context.and_then(|c| c.enums.iter().find(|e| e.name.name == named.name));

        declared.is_some_and(|e| !e.error && e.variants.iter().all(|v| v.fields.is_empty()))
    }

    /// program.h's name for the type of a struct, enum or anything else a
    /// native takes by pointer, as near as the checker can tell it.
    fn c_name_of(&self, ty: &Type) -> String {
        match ty {
            Type::Named(named) => format!("{}_{}", named.context.replace('.', "_"), named.name),
            _ => "croft_list".to_string(),
        }
    }
}

/// Every C file `named` holds, then every assembly file.
fn named_files(named: &AdapterC) -> impl Iterator<Item = NativeFile> + '_ {
    (named.native.iter()).chain(&named.assembly).cloned()
}

/// What a message calls the languages of `files`: `C`, `assembly`, or
/// `C and assembly`.
fn languages(files: &[NativeFile]) -> &'static str {
    let assembly = files.iter().any(|file| is_assembly(&file.path));
    let c = files.iter().any(|file| !is_assembly(&file.path));

    match (c, assembly) {
        (true, true) => "C and assembly",
        (false, true) => "assembly",
        _ => "C",
    }
}

/// Each `native` call in `value`, with the name it calls.
fn native_calls<'e>(value: &'e Expr, calls: &mut Vec<(&'e Identifier, &'e Expr)>) {
    if let ExprKind::Native(name, _) = &value.kind {
        calls.push((name, value));
    }

    for child in value.children() {
        native_calls(child, calls);
    }
}

/// What's inside the brackets of `declaration`, its parameters.
fn parameters(declaration: &str) -> &str {
    declaration.split_once('(').map_or("", |(_, rest)| rest)
}

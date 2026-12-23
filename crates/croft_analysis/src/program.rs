//! The whole program, with every file's part of a context merged into one.
//!
//! A module may be split across files with `module fares` header lines.
//! Parts with the same name are joined here, so the checks never need to
//! know which file a declaration came from.

mod merge;
mod ports;

use std::collections::{BTreeMap, HashMap, HashSet};

use croft_syntax::ast::*;
use croft_syntax::SourceId;

/// The whole program: every context with its parts merged, the project
/// file, and what checking learned.
#[derive(Debug, Default)]
pub struct Program {
    pub contexts: BTreeMap<String, Context>,
    /// The project file, when there is one.
    pub manifest: Option<crate::manifest::Manifest>,
    /// Types and meanings of expressions, filled in by checking.
    pub facts: crate::facts::Facts,
    /// The generic instances made so far, with the type arguments each was
    /// made for.
    pub instances: Vec<crate::generics::Request>,
    /// Each source file's path from the project folder, by its `SourceId`,
    /// such as `engine/parser.croft`, for what `debug` writes out. Empty
    /// until whoever read the files fills it in.
    pub sources: Vec<String>,
    /// The files the program was checked from, as they were given, so it
    /// can be checked again for a target that sets constants of its own.
    pub parsed: Vec<File>,
    /// Where each source file is, by its `SourceId`, for the paths written
    /// in it: only files whose reader said where they are.
    pub locations: HashMap<SourceId, FileLocation>,
    /// The name of each package the program uses, by its prefix, for the
    /// names its native files are copied to.
    pub package_names: BTreeMap<String, String>,
}

/// One context, with the declarations from every file's part of it.
#[derive(Debug)]
pub struct Context {
    /// The doc comment above the part that exports, or else above the
    /// first part that has one.
    pub doc: Vec<String>,
    pub name: Identifier,
    pub exports: Vec<Path>,
    pub imports: Vec<ImportDecl>,
    pub values: Vec<ValueDecl>,
    pub enums: Vec<EnumDecl>,
    /// The errors with fields, or none: `error Overbooked { requested: Int }`.
    pub errors: Vec<RecordDecl>,
    /// The errors with variants, by name, `error FerryError { Cancelled }`:
    /// they're kept in `enums`, and each of their own variants is an error.
    pub error_enums: HashSet<String>,
    pub consts: Vec<ConstDecl>,
    pub constraints: Vec<ConstraintDecl>,
    /// Function types: `signature Handler(request: Request): Response`.
    pub signatures: Vec<FunctionDecl>,
    /// Functions, with neither `@port` nor `@adapter(...)` above them.
    pub functions: Vec<FunctionDecl>,
    /// Each `@port fn`, as a port with itself as its one operation.
    pub ports: Vec<PortDecl>,
    /// Each `@adapter(...) fn`, as an adapter for that port.
    pub adapters: Vec<AdapterDecl>,
    /// Queues of values that tasks pass to each other.
    pub channels: Vec<ChannelDecl>,
    /// Part of the standard library, such as `std.files`.
    pub is_standard: bool,
    /// The name of each part of the context, where its file names it, such
    /// as each `context Shipping` header line. The first is `name`.
    pub parts: Vec<Identifier>,
}

impl Context {
    /// The prefix of the package this context comes from, such as `Money`
    /// for `Money.Pricing`, or `None` for the program's own and the
    /// standard contexts. The program can't name its own contexts with
    /// dots, so a dotted name that isn't standard is a package's.
    pub fn package(&self) -> Option<&str> {
        if self.is_standard {
            return None;
        }

        self.name.name.split_once('.').map(|(prefix, _)| prefix)
    }
}

impl Program {
    /// Whether any value in the program is a `Float`, written as a type or
    /// worked out, such as `2.5 * 2.0`. A Z80 compiler then needs its
    /// floating point library to build the C.
    pub fn uses_float(&self) -> bool {
        let written = (self.facts.builtins.iter()).any(|builtin| builtin.name == "Float");

        written || (self.facts.types.values()).any(|ty| *ty == crate::types::Type::Float)
    }

    /// Whether the program calls a function the C library keeps in its math
    /// library: `sqrt`, which Linux keeps in libm, so a program that takes a
    /// square root there only links with `-lm`.
    pub fn uses_math(&self) -> bool {
        (self.facts.builtins.iter()).any(|builtin| builtin.name == "sqrt")
    }

    /// Where a message about the whole program is shown when it has no
    /// croft.toml: the name of the first context its own files declare,
    /// such as `Snake` in `context Snake`.
    pub fn first_context(&self) -> Option<croft_syntax::Span> {
        (self.contexts.values())
            .filter(|context| !context.is_standard && context.package().is_none())
            .map(|context| context.name.span)
            .min_by_key(|span| (span.source.0, span.line, span.column))
    }

    /// Merges the parsed files into one program, joining the parts of each
    /// context, service and adapter.
    pub fn from_files(files: Vec<File>) -> Program {
        let mut program = Program::default();

        for file in files {
            if let Some(location) = &file.location {
                for source in sources_in(&file) {
                    program.locations.insert(source, location.clone());
                }
            }

            for part in file.contexts {
                let name = part.name.name.clone();

                let context = program
                    .contexts
                    .entry(name)
                    .or_insert_with(|| Context::new(part.name.clone()));

                // The part that exports says what other contexts see, so
                // its comment is the context's doc. Others describe a file.
                let exports = (part.items.iter()).any(|i| matches!(i, ContextItem::Export(_)));

                if !part.doc.is_empty() && (exports || context.doc.is_empty()) {
                    context.doc = part.doc;
                }

                context.parts.push(part.name.clone());
                context.add_items(part.items);
            }
        }

        program.call_ports();

        program
    }
}

/// The source ids the declarations of `file` are written under: its
/// modules' names and its functions'. A file is parsed under one, but a
/// file with no module header gets its name later, so each is taken.
fn sources_in(file: &File) -> Vec<SourceId> {
    let mut sources = Vec::new();

    for part in &file.contexts {
        sources.push(part.name.span.source);

        for item in &part.items {
            if let ContextItem::Function(function) = item {
                sources.push(function.name.span.source);
            }
        }
    }

    sources.sort_by_key(|source| source.0);
    sources.dedup();

    sources
}

//! The whole program, with every file's part of a context merged into one.
//!
//! A context may be split across files with `context Dungeon` header lines,
//! an aggregate with `aggregate Room` header lines, a service with `service
//! Movement` header lines, and an adapter with `adapter FixedClock for Clock`
//! header lines. Parts with the same name are joined here, so the checks
//! never need to know which file a declaration came from. A service's `calls` are
//! the exception: they apply only to the operations in the same part.

mod merge;

use std::collections::BTreeMap;

use croft_syntax::ast::*;

/// The whole program: every context with its parts merged, the domain, the
/// project file, and what checking learned.
#[derive(Debug, Default)]
pub struct Program {
    pub contexts: BTreeMap<String, Context>,
    /// Every `domain` declared. A program has one; more are reported.
    pub domains: Vec<DomainDecl>,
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
    pub errors: Vec<RecordDecl>,
    pub consts: Vec<ConstDecl>,
    pub identities: Vec<IdentityDecl>,
    pub constraints: Vec<ConstraintDecl>,
    /// Function types: `signature Handler(request: Request): Response`.
    pub signatures: Vec<FunctionDecl>,
    pub aggregates: Vec<AggregateDecl>,
    /// Functions, translations, the domain's body, and every service's
    /// operations, each named with its service in front: `Movement.take`.
    pub functions: Vec<FunctionDecl>,
    /// Each file's part of each service, as written. Its operations are
    /// also in `functions`, under their full names.
    pub services: Vec<ServiceDecl>,
    pub policies: Vec<PolicyDecl>,
    pub ports: Vec<PortDecl>,
    pub adapters: Vec<AdapterDecl>,
    pub repositories: Vec<RepositoryDecl>,
    /// Queues of values that tasks pass to each other.
    pub channels: Vec<ChannelDecl>,
    /// Made from the `domain`: its `import` lines, and one service, its body.
    pub is_domain: bool,
    /// Part of the standard library, such as `Std.Files`: it needs no place
    /// in the domain's `contexts`, and no `uses` line to be used.
    pub is_standard: bool,
    /// The name of each part of the context, where its file names it, such
    /// as each `context Shipping` header line. The first is `name`.
    pub parts: Vec<Identifier>,
    /// The name of each part of each aggregate, where its file names it,
    /// such as an `aggregate Cargo` header line.
    pub aggregate_parts: Vec<Identifier>,
    /// Each part of each adapter, where its file names it, such as an
    /// `adapter FixedClock for Clock` header line, with the port that part
    /// names. Every part must name the same one.
    pub adapter_parts: Vec<AdapterPart>,
}

/// One part of an adapter as its file names it: `adapter FixedClock for Clock`.
#[derive(Debug)]
pub struct AdapterPart {
    pub name: Identifier,
    pub port: Path,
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

    /// Whether the operation `full`, written with its service in front as
    /// `Game.play`, is in an `export` of any part of its service, so other
    /// services can call it.
    pub fn exports_operation(&self, full: &str) -> bool {
        let Some((service, operation)) = crate::symbols::split_name(full) else {
            return false;
        };

        (self.services.iter())
            .filter(|part| part.name.name == service)
            .flat_map(|part| &part.exports)
            .any(|name| name.name == operation)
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

    /// Merges the parsed files into one program, joining the parts of each
    /// context and aggregate.
    pub fn from_files(files: Vec<File>) -> Program {
        let mut program = Program::default();

        for file in files {
            program.domains.extend(file.domains);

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

        for context in program.contexts.values_mut() {
            context.mark_identity_fields();
        }

        if let Some(domain) = program.domains.first() {
            if !program.contexts.contains_key(&domain.name.name) {
                let context = Context::from_domain(domain);
                program.contexts.insert(domain.name.name.clone(), context);
            }
        }

        program
    }
}

impl Context {
    /// Marks the field that holds each aggregate's and entity's own identity:
    /// the one of the identity type declared `for` it.
    fn mark_identity_fields(&mut self) {
        for aggregate in &mut self.aggregates {
            let owner = aggregate.name.name.clone();

            if let Some(identity) = identity_for(&self.identities, &owner, None) {
                mark_fields(&mut aggregate.fields, identity);
            }

            for entity in &mut aggregate.entities {
                let name = entity.name.name.as_str();

                if let Some(identity) = identity_for(&self.identities, &owner, Some(name)) {
                    mark_fields(&mut entity.fields, identity);
                }
            }
        }
    }

    /// The identity declared for an aggregate, or for an entity inside it.
    pub fn identity_for(&self, aggregate: &str, entity: Option<&str>) -> Option<&IdentityDecl> {
        identity_for(&self.identities, aggregate, entity)
    }
}

/// The identity in `identities` declared for an aggregate, or for an entity inside it.
fn identity_for<'a>(
    identities: &'a [IdentityDecl],
    aggregate: &str,
    entity: Option<&str>,
) -> Option<&'a IdentityDecl> {
    identities
        .iter()
        .find(|identity| identifies(&identity.owner, aggregate, entity))
}

/// Whether an identity's `for` names this aggregate or entity. An entity is
/// written by its own name or, to tell it apart, as `Room.Enemy`.
pub fn identifies(owner: &Path, aggregate: &str, entity: Option<&str>) -> bool {
    let names: Vec<&str> = owner.segments.iter().map(|s| s.name.as_str()).collect();

    match (entity, names.as_slice()) {
        (None, [name]) => *name == aggregate,
        (Some(entity), [name]) => *name == entity,
        (Some(entity), [outer, name]) => *outer == aggregate && *name == entity,
        _ => false,
    }
}

/// Marks which of `fields` hold `identity`: those whose type is that identity.
fn mark_fields(fields: &mut [Field], identity: &IdentityDecl) {
    for field in fields {
        let path = &field.ty.path.segments;
        field.is_identity = path.len() == 1 && path[0].name == identity.name.name;
    }
}

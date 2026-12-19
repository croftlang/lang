//! What is under the cursor, what to show on hover, and where it is declared.

use croft_analysis::builtin_member_docs::method_standard;
use croft_analysis::facts::FormatCodesUse;
use croft_analysis::formatting::describe_format;
use croft_analysis::standard::{standard_context_of, standard_names};
use croft_analysis::symbols::{last_part, SymbolKind};
use croft_analysis::types::{Resolved, Type};
use croft_analysis::{
    built_in_doc, built_in_member, BuiltInMember, BuiltinName, Context, LocalName, Member,
    MemberKind, Model, Reference,
};
use croft_syntax::ast::{DomainDecl, Field, Identifier};
use croft_syntax::lexer::block_comment_doc;
use croft_syntax::{SourceId, Span};

use super::session::ProjectState;
use super::sizes::describe_size;

/// Something with a name under the cursor.
pub enum Found<'a> {
    /// A name that refers to a declaration.
    Reference(&'a Reference),
    /// A parameter, `let` name, binding or loop counter.
    Local(&'a LocalName),
    /// A field, port operation or built-in method after a value, or a field
    /// named in a record.
    Member(&'a Member),
    /// The name in a declaration itself.
    Declaration(Resolved, Span),
    /// The name of a field or operation where it is declared.
    MemberDeclaration(DeclaredMember<'a>),
    /// A context's name: in `import { ... } from Greeter`, the domain's
    /// `contexts`, or `context Greeter` itself.
    Context(String, Span),
    /// A built-in type, function or constraint, such as `Int`, `Range` or `max`.
    Builtin(&'a BuiltinName),
    /// Format codes, such as the `.9` in `"{energy:.9}"`.
    Format(&'a FormatCodesUse),
}

/// A field or operation as declared: `x` in `value Position { x: Int }`.
#[derive(Clone)]
pub struct DeclaredMember<'a> {
    pub name: &'a Identifier,
    /// What it belongs to, as its context names it: `Position`, `Room.Enemy`.
    pub owner: String,
    pub context: &'a str,
    pub kind: MemberKind,
}

/// Every field and operation a context declares, in its values, errors,
/// enums' variants, aggregates, ports, adapters and repositories.
pub fn declared_members<'a>(context: &'a Context) -> Vec<DeclaredMember<'a>> {
    let mut members = Vec::new();
    let at = context.name.name.as_str();

    let fields = |members: &mut Vec<DeclaredMember<'a>>, owner: &str, fields: &'a [Field]| {
        for field in fields {
            members.push(DeclaredMember {
                name: &field.name,
                owner: owner.to_string(),
                context: at,
                kind: MemberKind::Field,
            });
        }
    };

    for value in &context.values {
        fields(&mut members, &value.name.name, &value.fields);
    }

    for error in &context.errors {
        fields(&mut members, &error.name.name, &error.fields);
    }

    for decl in &context.enums {
        for variant in &decl.variants {
            let owner = format!("{}.{}", decl.name.name, variant.name.name);
            fields(&mut members, &owner, &variant.fields);
        }
    }

    for aggregate in &context.aggregates {
        let name = &aggregate.name.name;
        fields(&mut members, name, &aggregate.fields);

        for entity in &aggregate.entities {
            fields(
                &mut members,
                &format!("{name}.{}", entity.name.name),
                &entity.fields,
            );
        }

        for record in aggregate.errors.iter().chain(&aggregate.events) {
            fields(
                &mut members,
                &format!("{name}.{}", record.name.name),
                &record.fields,
            );
        }
    }

    for adapter in &context.adapters {
        fields(&mut members, &adapter.name.name, &adapter.fields);
    }

    let ports = (context.ports.iter()).map(|p| (&p.name.name, &p.operations));
    let adapters = (context.adapters.iter()).map(|a| (&a.name.name, &a.operations));

    // A repository with no braces declares no operations of its own.
    let repositories =
        (context.repositories.iter()).filter_map(|r| Some((&r.name.name, r.operations.as_ref()?)));

    for (owner, operations) in ports.chain(adapters).chain(repositories) {
        for operation in operations {
            members.push(DeclaredMember {
                name: &operation.name,
                owner: owner.clone(),
                context: at,
                kind: MemberKind::Operation,
            });
        }
    }

    members
}

impl Found<'_> {
    /// Where the name under the cursor is written, and how long it is.
    pub fn written(&self) -> (Span, usize) {
        match self {
            Found::Reference(reference) => (reference.span, reference.name.chars().count()),
            Found::Local(local) => (local.span, local.name.chars().count()),
            Found::Member(member) => (member.span, member.name.chars().count()),
            Found::Declaration(target, span) => (*span, last_part(&target.name).chars().count()),
            Found::MemberDeclaration(member) => {
                (member.name.span, member.name.name.chars().count())
            }
            Found::Context(name, span) => (*span, name.chars().count()),
            Found::Builtin(builtin) => (builtin.span, builtin.name.chars().count()),
            Found::Format(format) => (format.span, format.length),
        }
    }
}

/// Whether a name `length` characters long, written at `span`, covers
/// `line` and `column` of the file `id`.
fn covers(span: Span, length: usize, id: SourceId, line: u32, column: u32) -> bool {
    span.source == id
        && span.line == line
        && span.column <= column
        && column < span.column + length as u32
}

/// The name written at `line` and `column` of a file.
pub fn find_at(state: &ProjectState, id: SourceId, line: u32, column: u32) -> Option<Found<'_>> {
    let facts = &state.analysis.program.facts;
    let at = |span: Span, name: &str| covers(span, name.chars().count(), id, line, column);

    if let Some(reference) = facts.references.iter().find(|r| at(r.span, &r.name)) {
        return Some(Found::Reference(reference));
    }

    if let Some(builtin) = facts.builtins.iter().find(|b| at(b.span, &b.name)) {
        return Some(Found::Builtin(builtin));
    }

    if let Some(format) =
        (facts.formats.iter()).find(|f| covers(f.span, f.length, id, line, column))
    {
        return Some(Found::Format(format));
    }

    if let Some(member) = facts.members.iter().find(|m| at(m.span, &m.name)) {
        return Some(Found::Member(member));
    }

    if let Some(local) = facts.locals.iter().find(|l| at(l.span, &l.name)) {
        return Some(Found::Local(local));
    }

    // Any part of `Std.Files` in `Std.Files.FileError` is the context.
    if let Some(context) = facts.contexts.iter().find(|c| at(c.span, &c.name)) {
        return Some(Found::Context(context.name.clone(), context.span));
    }

    for (context, table) in &state.analysis.symbols {
        for (name, symbol) in &table.symbols {
            if at(symbol.span, last_part(name)) {
                // The domain's body is checked as a service named after it,
                // but its name is the domain's.
                if is_domain(state, context) && name == context {
                    return Some(Found::Context(name.clone(), symbol.span));
                }

                let target = Resolved {
                    context: context.clone(),
                    name: name.clone(),
                    kind: symbol.kind,
                };

                return Some(Found::Declaration(target, symbol.span));
            }
        }
    }

    // A service, aggregate or adapter written in parts names itself again at
    // the top of each part's file: `service Booking`, `aggregate Cargo`,
    // `adapter FixedClock for Clock`.
    for context in state.analysis.program.contexts.values() {
        let services = context.services.iter().map(|service| &service.name);
        let adapters = context.adapter_parts.iter().map(|part| &part.name);

        for part in services.chain(&context.aggregate_parts).chain(adapters) {
            if !at(part.span, &part.name) {
                continue;
            }

            let table = state.analysis.symbols.get(&context.name.name)?;
            let symbol = table.get(&part.name)?;

            let target = Resolved {
                context: context.name.name.clone(),
                name: part.name.clone(),
                kind: symbol.kind,
            };

            return Some(Found::Declaration(target, part.span));
        }
    }

    let contexts = state.analysis.program.contexts.values();

    let member = (contexts.flat_map(declared_members))
        .find(|m| at(m.name.span, &m.name.name))
        .map(Found::MemberDeclaration);

    member.or_else(|| {
        let (name, span) = context_names(state).find(|(name, span)| at(*span, name))?;
        Some(Found::Context(name, span))
    })
}

/// Whether `context` is the domain.
fn is_domain(state: &ProjectState, context: &str) -> bool {
    let contexts = &state.analysis.program.contexts;
    contexts.get(context).is_some_and(|c| c.is_domain)
}

/// Each place a context is named, and the name as written.
fn context_names(state: &ProjectState) -> impl Iterator<Item = (String, Span)> + '_ {
    let program = &state.analysis.program;
    // Every part's own `context Shipping` line, the first part's included.
    let declared = (program.contexts.values())
        .flat_map(|c| std::iter::once(&c.name).chain(&c.parts))
        .map(|name| (name.name.clone(), name.span));

    let used = (program.contexts.values())
        .flat_map(|c| &c.imports)
        .map(|import| (import.from.text(), import.from.span()));

    // `Std.Files` in `calls { Files } from Std.Files`, in an operation, a
    // service part's shared `calls`, or the domain.
    let called = (program.contexts.values())
        .flat_map(|c| {
            let functions = c.functions.iter().flat_map(|f| &f.calls);
            functions.chain(c.services.iter().flat_map(|s| &s.calls))
        })
        .filter_map(|called| called.from.as_ref())
        .map(|from| (from.text(), from.span()));

    let listed = (program.domains.iter()).flat_map(|domain| {
        let uses = (domain.relations.iter()).flat_map(|uses| [&uses.downstream, &uses.upstream]);

        (domain.contexts.iter().chain(uses)).map(|name| (name.name.clone(), name.span))
    });

    declared.chain(used).chain(called).chain(listed)
}

/// Where a declaration's name is written. `written` is the name as used:
/// for an enum's variant it is the variant, and the target is the enum.
pub fn declaration_span(state: &ProjectState, target: &Resolved, written: &str) -> Option<Span> {
    if target.kind == SymbolKind::Enum && last_part(&target.name) != written {
        let context = state.analysis.program.contexts.get(&target.context)?;

        let enum_decl = context
            .enums
            .iter()
            .find(|e| e.name.name == last_part(&target.name))?;

        let variant = enum_decl.variants.iter().find(|v| v.name.name == written)?;
        return Some(variant.name.span);
    }

    let symbol = state
        .analysis
        .symbols
        .get(&target.context)?
        .get(&target.name)?;

    Some(symbol.span)
}

/// Where the thing under the cursor is declared, and the length of its name.
pub fn definition(state: &ProjectState, found: &Found) -> Option<(Span, usize)> {
    match found {
        Found::Reference(reference) => {
            let span = declaration_span(state, &reference.target, &reference.name)?;
            Some((span, reference.name.chars().count()))
        }
        Found::Local(local) => match (&local.defined, &local.ty) {
            (Some(span), _) => Some((*span, local.name.chars().count())),
            // `Screen` in a body that `calls { Screen }` goes to the port.
            (None, Type::Port(port) | Type::Repository(port)) => {
                let span = declaration_span(state, port, last_part(&port.name))?;
                Some((span, last_part(&port.name).chars().count()))
            }
            (None, _) => None,
        },
        Found::Member(member) => Some((member.defined?, member.name.chars().count())),
        // A header line such as `aggregate Cargo` goes to where it's declared first.
        Found::Declaration(target, span) => {
            let name = last_part(&target.name);
            let declared = declaration_span(state, target, name).unwrap_or(*span);
            Some((declared, name.chars().count()))
        }
        Found::MemberDeclaration(member) => {
            Some((member.name.span, member.name.name.chars().count()))
        }
        Found::Context(name, _) => {
            let context = state.analysis.program.contexts.get(name)?;
            Some((context.name.span, name.chars().count()))
        }
        // Written into the compiler, with no declaration to go to.
        Found::Builtin(_) | Found::Format(_) => None,
    }
}

/// Markdown for hovering over the thing under the cursor: what it is, and
/// for a `let`, parameter, field or function, what it holds on each target.
pub fn hover(state: &ProjectState, found: &Found) -> Option<String> {
    let markdown = described(state, found)?;

    let Some(size) = declared_at(state, found).and_then(|span| describe_size(state, span)) else {
        return Some(markdown);
    };

    // The size goes straight under the declaration, before its doc.
    let Some(end) = markdown.find("\n```").map(|at| at + "\n```".len()) else {
        return Some(format!("{markdown}\n\n{size}"));
    };

    Some(format!(
        "{}\n\n{size}{}",
        &markdown[..end],
        &markdown[end..]
    ))
}

/// Where the name under the cursor is declared, for finding its size: a
/// `let` or parameter, a field, or a function for its result.
fn declared_at(state: &ProjectState, found: &Found) -> Option<Span> {
    match found {
        Found::Local(local) => local.defined,
        Found::Reference(reference) => declaration_span(state, &reference.target, &reference.name),
        Found::Declaration(target, span) => {
            Some(declaration_span(state, target, last_part(&target.name)).unwrap_or(*span))
        }
        Found::Member(member) => member.defined,
        Found::MemberDeclaration(member) => Some(member.name.span),
        Found::Context(..) | Found::Builtin(_) | Found::Format(_) => None,
    }
}

/// Markdown for what the thing under the cursor is.
fn described(state: &ProjectState, found: &Found) -> Option<String> {
    let (target, written) = match found {
        Found::Local(local) => {
            let mut text = format!("```croft\n{}: {}\n```", local.name, local.ty);

            if let Type::Port(port) | Type::Repository(port) = &local.ty {
                if let Some(port_text) = describe(state, port, last_part(&port.name)) {
                    text = format!("{text}\n\n---\n\n{port_text}");
                }
            }

            return Some(text);
        }
        Found::Reference(reference) => (&reference.target, reference.name.as_str()),
        Found::Declaration(target, _) => (target, last_part(&target.name)),
        Found::Member(member) if member.defined.is_none() && built_in(&member.receiver) => {
            let model = Model::new(&state.analysis.program);
            let found = model.built_in_member(&member.receiver, &member.name, Some(&member.ty));

            if let Some(found) = found {
                let about = about_built_in_member(&found, &member.receiver);
                return Some(format!("```croft\n{}\n```\n\n{about}", found.written()));
            }

            let written = Written {
                name: &member.name,
                ty: Some(&member.ty),
                kind: member.kind,
                defined: None,
            };

            return Some(describe_member(
                state,
                written,
                &format!("`{}`", member.receiver),
                true,
            ));
        }
        Found::Member(member) => {
            let of = match &member.receiver {
                Type::Named(owner) | Type::Port(owner) | Type::Repository(owner)
                    if !owner.context.is_empty() =>
                {
                    format!("`{}` in `{}`", owner.name, owner.context)
                }
                receiver => format!("`{receiver}`"),
            };

            let written = Written {
                name: &member.name,
                ty: Some(&member.ty),
                kind: member.kind,
                defined: member.defined,
            };

            return Some(describe_member(
                state,
                written,
                &of,
                built_in(&member.receiver),
            ));
        }
        Found::MemberDeclaration(member) => {
            let of = format!("`{}` in `{}`", member.owner, member.context);

            let written = Written {
                name: &member.name.name,
                ty: None,
                kind: member.kind,
                defined: Some(member.name.span),
            };

            return Some(describe_member(state, written, &of, false));
        }
        Found::Context(name, _) => return describe_context(state, name),
        Found::Builtin(builtin) => return describe_builtin(&builtin.name, builtin.from),
        Found::Format(format) => {
            return Some(format!(
                "```croft\n{}\n```\n\n{}",
                format.codes,
                describe_format(&format.codes, &format.ty)
            ))
        }
    };

    describe(state, target, written)
}

/// The signature of something declared that can be called, on one line, and
/// its doc comment: a function, a service's or port's operation, a command
/// or a factory.
pub fn declared_signature(state: &ProjectState, found: &Found) -> Option<(String, String)> {
    let (span, kind, is_variant) = match found {
        Found::Reference(reference) => {
            let target = &reference.target;
            let span = declaration_span(state, target, &reference.name)?;
            let is_variant =
                target.kind == SymbolKind::Enum && last_part(&target.name) != reference.name;
            (span, target.kind, is_variant)
        }
        Found::Member(member) if member.kind == MemberKind::Operation => {
            (member.defined?, SymbolKind::Function, false)
        }
        _ => return None,
    };

    let text = state.text(span.source)?;
    let header = declaration_text(text, span.line, kind, is_variant);

    if !header.contains('(') {
        return None;
    }

    let header = (header.lines().map(str::trim))
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(", )", ")")
        .replace(" )", ")");

    Some((header, doc_above(text, span.line)))
}

/// What a built-in field or method does, and what it belongs to: its doc, and
/// `*A method of `String`, from `Std.Text`*`.
pub fn about_built_in_member(member: &BuiltInMember, receiver: &Type) -> String {
    let what = match member.kind {
        MemberKind::Field => "A field",
        MemberKind::Operation => "A method",
        MemberKind::Parameter => "A parameter",
    };

    let from = (member.from)
        .map(|context| format!(", from `{context}`"))
        .unwrap_or_default();

    format!("{}\n\n*{what} of `{receiver}`{from}*", member.doc)
}

/// Whether a value of this type is one the language provides, whose methods
/// are not operations of a port.
fn built_in(receiver: &Type) -> bool {
    !matches!(receiver, Type::Port(_) | Type::Repository(_))
}

/// A field or operation, as used or as declared.
struct Written<'a> {
    name: &'a str,
    /// Its type, or what calling it gives back, when known.
    ty: Option<&'a Type>,
    kind: MemberKind,
    defined: Option<Span>,
}

/// Markdown for a field or operation: how it is declared, its doc comment,
/// and what it belongs to.
fn describe_member(state: &ProjectState, member: Written, of: &str, method: bool) -> String {
    let declared = member.defined.and_then(|span| {
        let text = state.text(span.source)?;

        let line = text.lines().nth(span.line as usize - 1)?;

        let written = match member.kind {
            MemberKind::Field => strip_comment(line).trim().to_string(),
            MemberKind::Parameter => parameter_text(line, span.column),
            MemberKind::Operation => declaration_text(text, span.line, SymbolKind::Function, false),
        };

        // A parameter on its declaration's own line has no doc of its own:
        // the comment above is the declaration's.
        let alone = member.kind != MemberKind::Parameter || line.trim().starts_with(member.name);
        let doc = if alone {
            doc_above(text, span.line)
        } else {
            String::new()
        };

        Some((written, doc))
    });

    let unknown = Type::Unknown;
    let ty = member.ty.unwrap_or(&unknown);

    let (written, doc) = declared.unwrap_or_else(|| match member.kind {
        MemberKind::Field | MemberKind::Parameter => {
            (format!("{}: {ty}", member.name), String::new())
        }
        MemberKind::Operation => (format!("fn {}(…): {ty}", member.name), String::new()),
    });

    let what = match member.kind {
        MemberKind::Field => "A field",
        MemberKind::Parameter => "A parameter",
        MemberKind::Operation if method => "A method",
        MemberKind::Operation => "An operation",
    };

    let mut markdown = format!("```croft\n{written}\n```");

    if !doc.is_empty() {
        markdown.push_str(&format!("\n\n{doc}"));
    }

    markdown.push_str(&format!("\n\n*{what} of {of}*"));

    markdown
}

/// A declaration's first lines, its doc comment, and what kind of thing it is.
fn describe(state: &ProjectState, target: &Resolved, written: &str) -> Option<String> {
    let span = declaration_span(state, target, written)?;
    let text = state.text(span.source)?;
    let is_variant = target.kind == SymbolKind::Enum && last_part(&target.name) != written;

    let header = match target.kind {
        SymbolKind::Aggregate => aggregate_outline(state, target)?,
        SymbolKind::Service => service_outline(state, target)?,
        SymbolKind::Adapter => adapter_outline(state, target)?,
        kind => declaration_text(text, span.line, kind, is_variant),
    };

    let doc = doc_above(text, span.line);

    let outer = target.name.strip_suffix(last_part(&target.name));

    let owner = match outer.and_then(|outer| outer.strip_suffix('.')) {
        Some(outer) => format!("{}.{outer}", target.context),
        None => target.context.clone(),
    };

    let what = if is_variant {
        format!("A variant of `{}`", last_part(&target.name))
    } else {
        capitalize(target.kind.describe())
    };

    let mut markdown = format!("```croft\n{header}\n```");

    if !doc.is_empty() {
        markdown.push_str(&format!("\n\n{doc}"));
    }

    markdown.push_str(&format!("\n\n*{what} in `{owner}`*"));

    if target.kind == SymbolKind::Const {
        markdown.push_str(&target_values_note(state, target));
    }

    Some(markdown)
}

/// The value each target in croft.toml gives a constant in place of the
/// one in the code, as a paragraph to go under its hover, or nothing when
/// no target sets it.
fn target_values_note(state: &ProjectState, target: &Resolved) -> String {
    let program = &state.analysis.program;
    let values = croft_analysis::target_values(program, &target.context, &target.name);

    if values.is_empty() {
        return String::new();
    }

    let lines: Vec<String> = (values.iter())
        .map(|(name, value)| format!("On `{name}`, croft.toml sets it to `{}`.", value.written()))
        .collect();

    format!(
        "\n\nEvery other target uses the value in the code. {}",
        lines.join(" ")
    )
}

/// A built-in type, function or constraint, which has no declaration to show,
/// as the standard context it is imported from, `from`, gives it.
fn describe_builtin(name: &str, from: Option<&str>) -> Option<String> {
    let from = from.or_else(|| standard_context_of(name));

    let Some((written, doc)) = built_in_doc(name, from) else {
        return describe_imported_method(name, from?);
    };

    let what = match from {
        Some(context) => format!("From `{context}`"),
        None => "Built in: it needs no import".to_string(),
    };

    Some(format!("```croft\n{written}\n```\n\n{doc}\n\n*{what}*"))
}

/// A method a standard context provides, as named in an import such as
/// `import { split } from Std.Text`: each type it's a method of, from there.
fn describe_imported_method(name: &str, from: &str) -> Option<String> {
    let receivers = [
        Type::String,
        Type::Bytes,
        Type::Int,
        Type::list(Type::String),
    ];

    let described: Vec<String> = (receivers.iter())
        .filter(|receiver| method_standard(receiver, name) == Some(from))
        .filter_map(|receiver| {
            let member = built_in_member(receiver, name, None, &|_| Type::Unknown)?;
            let about = about_built_in_member(&member, receiver);
            Some(format!("```croft\n{}\n```\n\n{about}", member.written()))
        })
        .collect();

    (!described.is_empty()).then(|| described.join("\n\n---\n\n"))
}

/// A context: what it exports, or what a standard context provides.
fn describe_context(state: &ProjectState, name: &str) -> Option<String> {
    let program = &state.analysis.program;

    let (names, doc, what) = match program.contexts.get(name) {
        Some(context) => {
            let names: Vec<String> = context.exports.iter().map(|path| path.text()).collect();

            let what = if context.is_standard {
                "A standard context"
            } else if context.is_domain {
                "The domain"
            } else {
                "A context"
            };

            (names, context.doc.join("\n"), what)
        }
        None => {
            let names = (standard_names(name)?.iter())
                .map(|n| n.to_string())
                .collect();

            (names, String::new(), "A standard context")
        }
    };

    let domain = (program.domains.first()).filter(|d| d.name.name == name);

    let header = match domain {
        Some(domain) => domain_outline(domain),
        None if names.is_empty() => format!("context {name}"),
        None => format!("context {name} {{\n  export {{ {} }}\n}}", names.join(", ")),
    };

    let mut markdown = format!("```croft\n{header}\n```");

    if !doc.is_empty() {
        markdown.push_str(&format!("\n\n{doc}"));
    }

    markdown.push_str(&format!("\n\n*{what}*"));

    let users: Vec<&str> = (program.contexts.values())
        .filter(|c| !c.is_domain && c.imports.iter().any(|u| u.from.text() == name))
        .map(|c| c.name.name.as_str())
        .collect();

    if !users.is_empty() {
        let users: Vec<String> = users.iter().map(|u| format!("`{u}`")).collect();
        markdown.push_str(&format!("\n\nUsed by {}", users.join(", ")));
    }

    Some(markdown)
}

/// A domain as it is declared, without its body: its context map, what it
/// uses and the ports it calls.
fn domain_outline(domain: &DomainDecl) -> String {
    let mut lines = vec![format!("domain {} {{", domain.name.name)];
    let uses = (domain.relations.iter()).flat_map(|uses| [&uses.downstream, &uses.upstream]);
    let in_uses: Vec<&str> = uses.map(|name| name.name.as_str()).collect();

    lines.push("  contexts {".to_string());

    for uses in &domain.relations {
        lines.push(format!(
            "    {} uses {}",
            uses.downstream.name, uses.upstream.name
        ));
    }

    let mut alone: Vec<&str> = (domain.contexts.iter())
        .map(|name| name.name.as_str())
        .filter(|name| !in_uses.contains(name))
        .collect();

    alone.dedup();
    lines.extend(alone.iter().map(|name| format!("    {name}")));
    lines.push("  }".to_string());

    for import in &domain.imports {
        let names: Vec<String> = import.names.iter().map(|name| name.text()).collect();

        lines.push(format!(
            "  import {{ {} }} from {}",
            names.join(", "),
            import.from.text()
        ));
    }

    // One `calls` line for each context the ports come from, in the order written.
    let mut calls: Vec<(Option<String>, Vec<String>)> = Vec::new();

    for called in &domain.calls {
        let from = called.from.as_ref().map(|path| path.text());

        match calls.iter_mut().find(|(listed, _)| *listed == from) {
            Some((_, names)) => names.push(called.name.text()),
            None => calls.push((from, vec![called.name.text()])),
        }
    }

    for (from, names) in calls {
        let from = from.map(|from| format!(" from {from}")).unwrap_or_default();
        lines.push(format!("  calls {{ {} }}{from}", names.join(", ")));
    }

    lines.push("}".to_string());

    lines.join("\n")
}

/// The text with its first letter in capitals.
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();

    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The comments directly above a line, `//` lines and `/* */` comments
/// that start their own line, without their slashes and stars.
fn doc_above(text: &str, line: u32) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut parts: Vec<Vec<String>> = Vec::new();
    let mut index = line as usize - 1;

    while index > 0 {
        index -= 1;

        let trimmed = lines[index].trim();

        if let Some(comment) = trimmed.strip_prefix("//") {
            parts.push(vec![comment.trim().to_string()]);
            continue;
        }

        if !trimmed.ends_with("*/") {
            break;
        }

        // The `/*` that starts the comment is the nearest one above, since
        // comments don't nest.
        let Some(start) = (0..=index).rev().find(|&at| lines[at].contains("/*")) else {
            break;
        };

        let written = lines[start..=index].join("\n");
        let written = written.trim();

        let Some(inside) = (written.strip_prefix("/*")).and_then(|w| w.strip_suffix("*/")) else {
            break;
        };

        // A `*/` inside means these are two comments with code between them.
        if inside.contains("*/") {
            break;
        }

        parts.push(block_comment_doc(inside));
        index = start;
    }

    parts.reverse();

    parts.concat().join("\n")
}

/// How a declaration is written. Small declarations whose body says what
/// they are, such as a value's fields or a port's operations, are shown
/// whole. Others show their signature without the body.
fn declaration_text(text: &str, line: u32, kind: SymbolKind, is_variant: bool) -> String {
    use SymbolKind::*;

    let lines: Vec<&str> = text.lines().skip(line as usize - 1).take(40).collect();
    let whole = !is_variant && matches!(kind, Value | Entity | Error | Event | Enum | Port);
    let mut taken = Vec::new();
    let (mut parens, mut braces) = (0i32, 0i32);

    let mut in_block = false;

    for line in &lines {
        let code = line_code(line, &mut in_block);

        for c in code.chars() {
            match c {
                '(' | '[' => parens += 1,
                ')' | ']' => parens -= 1,
                '{' => braces += 1,
                '}' => braces -= 1,
                _ => {}
            }
        }

        // Comments and blank lines are left out of the lines shown.
        if !code.trim().is_empty() {
            taken.push(code.trim_end().to_string());
        }

        let open = parens > 0 || (whole && braces > 0);

        if !open {
            break;
        }
    }

    let indent = taken
        .first()
        .map_or(0, |first| first.len() - first.trim_start().len());

    let mut written: Vec<String> = taken
        .iter()
        .map(|line| line.get(indent..).unwrap_or(line.trim_start()).to_string())
        .collect();

    if !whole {
        if let Some(last) = written.last_mut() {
            *last = signature(last, kind);
        }
    }

    written.join("\n")
}

/// An aggregate with what it holds, from every file it is written in: its
/// fields, entities, errors and events, and its factories' and commands'
/// signatures.
fn aggregate_outline(state: &ProjectState, target: &Resolved) -> Option<String> {
    let context = state.analysis.program.contexts.get(&target.context)?;
    let aggregate = (context.aggregates.iter()).find(|a| a.name.name == target.name)?;

    let line_at = |name: &Identifier| -> Option<String> {
        let text = state.text(name.span.source)?;
        let line = text.lines().nth(name.span.line as usize - 1)?;
        Some(signature(strip_comment(line).trim(), SymbolKind::Command))
    };

    let mut lines = vec![format!("aggregate {} {{", target.name)];
    let fields = aggregate.fields.iter().map(|f| &f.name);
    let entities = aggregate.entities.iter().map(|e| &e.name);
    let records = (aggregate.errors.iter().chain(&aggregate.events)).map(|r| &r.name);

    for name in fields.chain(entities).chain(records) {
        lines.extend(line_at(name).map(|line| format!("  {line}")));
    }

    for command in aggregate.factories.iter().chain(&aggregate.commands) {
        let Some(text) = state.text(command.name.span.source) else {
            continue;
        };

        let written = declaration_text(text, command.name.span.line, SymbolKind::Command, false);
        lines.extend(written.lines().map(|line| format!("  {line}")));
    }

    lines.push("}".to_string());

    Some(lines.join("\n"))
}

/// An adapter with its fields and its operations' signatures, from every
/// file it is written in.
fn adapter_outline(state: &ProjectState, target: &Resolved) -> Option<String> {
    let context = state.analysis.program.contexts.get(&target.context)?;
    let adapter = (context.adapters.iter()).find(|a| a.name.name == target.name)?;

    let mut lines = vec![format!(
        "adapter {} for {} {{",
        target.name,
        adapter.port.text()
    )];

    for field in &adapter.fields {
        let Some(text) = state.text(field.name.span.source) else {
            continue;
        };

        let line = text.lines().nth(field.name.span.line as usize - 1)?;
        lines.push(format!("  {}", strip_comment(line).trim()));
    }

    for operation in &adapter.operations {
        let Some(text) = state.text(operation.name.span.source) else {
            continue;
        };

        let line = operation.name.span.line;
        let written = declaration_text(text, line, SymbolKind::Operation, false);
        lines.extend(written.lines().map(|line| format!("  {line}")));
    }

    lines.push("}".to_string());

    Some(lines.join("\n"))
}

/// A service with its operations' signatures, from every file it is written in.
fn service_outline(state: &ProjectState, target: &Resolved) -> Option<String> {
    let context = state.analysis.program.contexts.get(&target.context)?;
    let mut lines = vec![format!("service {} {{", target.name)];

    let parts = || (context.services.iter()).filter(|part| part.name.name == target.name);
    let exports: Vec<&str> = (parts().flat_map(|part| &part.exports))
        .map(|name| name.name.as_str())
        .collect();

    if !exports.is_empty() {
        lines.push(format!("  export {{ {} }}", exports.join(", ")));
    }

    let operations = parts().flat_map(|part| &part.operations);

    for operation in operations {
        let Some(text) = state.text(operation.name.span.source) else {
            continue;
        };

        let line = operation.name.span.line;
        let written = declaration_text(text, line, SymbolKind::Operation, false);
        lines.extend(written.lines().map(|line| format!("  {line}")));
    }

    lines.push("}".to_string());

    Some(lines.join("\n"))
}

/// A parameter as written from `column` (counted from 1) of `line`, up to
/// the comma or bracket that ends it: `id: BedId` in `factory Open(id: BedId)`,
/// with its `where` clause if it has one.
fn parameter_text(line: &str, column: u32) -> String {
    let start: usize = line
        .chars()
        .take(column as usize - 1)
        .map(char::len_utf8)
        .sum();
    let Some(rest) = line.get(start..) else {
        return String::new();
    };

    let rest = strip_comment(rest);
    let mut depth = 0;

    for (index, c) in rest.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ',' | ')' | ']' | '}' | '>' | '=' if depth == 0 => {
                return rest[..index].trim_end().to_string();
            }
            ')' | ']' | '}' | '>' => depth -= 1,
            _ => {}
        }
    }

    rest.trim_end().to_string()
}

/// A line without its comments, ignoring comment marks inside strings.
fn strip_comment(line: &str) -> String {
    line_code(line, &mut false)
}

/// A line's code without its `//` and `/* */` comments, ignoring comment
/// marks inside strings. `in_block` says whether the line starts inside a
/// `/* */` comment, and is left saying whether it ends inside one. Where a
/// comment is left out, the spaces around it are tidied so that
/// `f(/* note */ x)` reads `f(x)`.
fn line_code(line: &str, in_block: &mut bool) -> String {
    let mut code = String::new();
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    let mut previous = ' ';

    while let Some(c) = chars.next() {
        if *in_block {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                *in_block = false;
                tidy_after_comment(&mut code, &mut chars);
            }

            continue;
        }

        match c {
            '"' if previous != '\\' => in_string = !in_string,
            '/' if !in_string && chars.peek() == Some(&'/') => break,
            '/' if !in_string && chars.peek() == Some(&'*') => {
                chars.next();
                *in_block = true;
                continue;
            }
            _ => {}
        }

        code.push(c);
        previous = c;
    }

    code
}

/// Tidies the spaces where a `/* */` comment was left out of `code`, with
/// the rest of the line still to read in `rest`.
fn tidy_after_comment(code: &mut String, rest: &mut std::iter::Peekable<std::str::Chars>) {
    let spaced = code.ends_with(char::is_whitespace) || code.is_empty();
    let opened = code.ends_with(['(', '[']);

    if spaced || opened {
        while rest.next_if(|c| c.is_whitespace()).is_some() {}
    }

    let closes = rest.peek().is_none_or(|c| matches!(c, ',' | ')' | ']'));

    if closes && !code.trim().is_empty() {
        code.truncate(code.trim_end().len());
    } else if !spaced && !opened && rest.peek().is_some_and(|c| !c.is_whitespace()) {
        code.push(' ');
    }
}

/// A declaration's line without the body that follows: `= { ...`, `{` or,
/// for something with a signature, `= expression`.
fn signature(line: &str, kind: SymbolKind) -> String {
    use SymbolKind::*;

    let mut line = line.trim_end();

    if let Some(open) = line.strip_suffix('{') {
        line = open.trim_end();
        line = line.strip_suffix('=').unwrap_or(line).trim_end();
    }

    let has_body = matches!(
        kind,
        Command | Factory | Function | Operation | Translation | Constraint | Policy | Adapter
    );

    if has_body {
        let mut depth = 0;

        for (index, c) in line.char_indices() {
            match c {
                '(' | '[' | '{' | '<' => depth += 1,
                ')' | ']' | '}' | '>' => depth -= 1,
                '=' if depth == 0 && line[index..].starts_with("= ") => {
                    return line[..index].trim_end().to_string()
                }
                _ => {}
            }
        }
    }

    line.to_string()
}

/// Tests for how declarations are shown on hover.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_leaves_out_the_body() {
        let line =
            "fn act(room: Room, key: Key): Result<Room, Room.Error> = match direction_for(key) {";

        assert_eq!(
            signature(line, SymbolKind::Function),
            "fn act(room: Room, key: Key): Result<Room, Room.Error>"
        );

        let line = "command Attack(enemy_id: EnemyId, damage: Int where Range(1, 20)) {";

        assert_eq!(
            signature(line, SymbolKind::Command),
            "command Attack(enemy_id: EnemyId, damage: Int where Range(1, 20))"
        );

        assert_eq!(
            signature("adapter A for Screen {", SymbolKind::Adapter),
            "adapter A for Screen"
        );

        assert_eq!(
            signature("const MAX: Int = 16", SymbolKind::Const),
            "const MAX: Int = 16"
        );
    }

    #[test]
    fn a_port_is_shown_whole_and_without_comments() {
        let text = "// The screen.\nport Screen {\n    // Wipes it.\n    fn clear(): Unit // wipes it\n}\nport Other {}";

        assert_eq!(
            declaration_text(text, 2, SymbolKind::Port, false),
            "port Screen {\n    fn clear(): Unit\n}"
        );

        assert_eq!(doc_above(text, 2), "The screen.");
    }

    #[test]
    fn a_port_is_shown_without_its_block_comments() {
        let text = "/**\n * The screen.\n */\nport Screen {\n    /* Wipes\n       it. */\n    fn clear(/* now */ at: Int /* row */, b: Int): Unit /* wipes it */\n}\nport Other {}";

        assert_eq!(
            declaration_text(text, 4, SymbolKind::Port, false),
            "port Screen {\n    fn clear(at: Int, b: Int): Unit\n}"
        );

        assert_eq!(doc_above(text, 4), "The screen.");
        assert_eq!(doc_above(text, 7), "Wipes\nit.");
    }

    #[test]
    fn line_and_block_comments_above_make_one_doc() {
        let text = "// First.\n/* Second. */\nconst A: Int = 1\nconst B: Int = 2 /* not a doc */\nconst C: Int = 3";

        assert_eq!(doc_above(text, 3), "First.\nSecond.");
        assert_eq!(doc_above(text, 5), "");
    }

    #[test]
    fn a_line_with_code_between_two_block_comments_is_not_doc() {
        let text = "/* one */ const A: Int = 1 /* two */\nconst B: Int = 2";

        assert_eq!(doc_above(text, 2), "");
    }

    #[test]
    fn a_signature_can_span_lines() {
        let text = "fn play(\n    room_id: RoomId,\n): Unit = {\n}";

        assert_eq!(
            declaration_text(text, 1, SymbolKind::Operation, false),
            "fn play(\n    room_id: RoomId,\n): Unit"
        );
    }
}

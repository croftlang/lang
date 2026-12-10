//! How much each `let`, parameter, function result and field holds on one
//! target, the bytes it takes, and where that size comes from, for the
//! editor's hover. Sizes are read from the C the program generates, so the
//! editor shows what a build would keep; nothing is compiled.

use std::collections::HashMap;

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Program, Type};
use croft_syntax::ast::{ConstraintUse, FunctionDecl, Parameter};
use croft_syntax::Span;

use crate::types::bounds::{is_bytes, is_string};
use crate::types::width::{declared_range, width_for};
use crate::Generator;

/// How much a string, `Bytes` or collection holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// A string, of up to this many characters.
    Characters(i64),
    /// A `Bytes`, of up to this many values.
    Values(i64),
    /// A list, set or map, with room for this many items.
    Items(i64),
}

/// Where a size comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SizeSource {
    /// A `Length` written on it, or, for a whole number, a `Range`.
    Written,
    /// Its value: a `let` that's never set is kept in its value's size.
    Value,
    /// A function's body: what it gives back, when that's less than the
    /// target's default.
    Body,
    /// An inferred size: the most the compiler worked out it can hold.
    Inferred,
    /// The target's default: `setting` is `strings_length`, `bytes_length`
    /// or `the default list size`, and `reason` says why nothing smaller
    /// was worked out, when there's one to give.
    Default {
        setting: String,
        reason: Option<String>,
    },
    /// The longest `Length` on any other value of the same type, such as
    /// `List<Phrase>`, which every one with no `Length` of its own shares.
    Shared(String),
    /// Nothing sizes it but its type, as for a record or a plain `Int`.
    Type,
}

/// How much one `let`, parameter, function result or field holds, and the
/// bytes it takes on one target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueSize {
    /// What it holds, for a string, `Bytes`, list, set or map, inside an
    /// `Option` too; nothing for any other type.
    pub holds: Option<Holds>,
    /// The bytes it takes. A parameter that's borrowed takes only the view
    /// or pointer it's passed as.
    pub bytes: i64,
    /// Whether it's a parameter passed by view or pointer, so `bytes` is
    /// that and not the value's own.
    pub borrowed: bool,
    pub from: SizeSource,
    /// For a field: the type it's a field of, and the bytes one takes.
    pub owner: Option<(String, i64)>,
    /// The most characters, and `Bytes` values, any string or `Bytes` it
    /// holds itself can hold, such as each item of a `List<String>`; not
    /// those inside a value or record it holds. Size hints read it.
    pub(crate) inside: (Option<i64>, Option<i64>),
}

/// The size of everything sized in a program on one target, by where its
/// name is declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueSizes {
    sizes: HashMap<(u32, u32, u32), ValueSize>,
}

impl ValueSizes {
    /// The size of the `let`, parameter, field or function (for its
    /// result) whose name is declared at `span`.
    pub fn get(&self, span: Span) -> Option<&ValueSize> {
        self.sizes.get(&key(span))
    }

    /// Every size kept, with the source, line and column of its name.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&(u32, u32, u32), &ValueSize)> {
        self.sizes.iter()
    }

    /// Keeps `size` for the name at `span`. When one name has several sizes,
    /// as a generic function's `let` does in each instance, the largest wins.
    pub(crate) fn note(&mut self, span: Span, size: ValueSize) {
        let entry = self.sizes.entry(key(span));

        match entry {
            std::collections::hash_map::Entry::Occupied(mut kept) => {
                if size.bytes > kept.get().bytes {
                    kept.insert(size);
                }
            }
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(size);
            }
        }
    }
}

impl ValueSizes {
    /// Keeps `size` for the name at `span` unless a size is already kept
    /// for it: what a body noted wins over what a declaration says.
    fn note_missing(&mut self, span: Span, size: ValueSize) {
        self.sizes.entry(key(span)).or_insert(size);
    }
}

/// The map key for a span: its source, line and column.
pub(crate) fn key(span: Span) -> (u32, u32, u32) {
    (span.source.0, span.line, span.column)
}

/// How much every `let`, parameter, function result and field of a program
/// holds on `target`, found by generating its C without compiling it.
pub fn value_sizes(program: &Program, target: &str) -> Result<ValueSizes, String> {
    let generator = Generator::new(program, target)?;

    Ok(generator.final_sizes())
}

impl<'a> Generator<'a> {
    /// Works out every inferred size, then writes every body once more to
    /// note the size each value is kept in, as `value_sizes` gives them.
    pub(crate) fn final_sizes(&self) -> ValueSizes {
        self.settle_sizes();

        // Only the sizes the last pass keeps count: those noted while results
        // were still being worked out may be wider.
        self.noted_sizes.take();

        // Every body a `let` can be written in, without the rest of the C.
        let mut prototypes = Vec::new();
        self.constants();
        self.functions(&mut prototypes);
        self.commands(&mut prototypes);
        self.events(&mut prototypes);
        self.adapters(&mut prototypes);
        self.main_function();

        let mut sizes = self.noted_sizes.take();
        self.declared_sizes(&mut sizes);

        sizes
    }

    /// What a value of `ty` holds and the bytes it takes, with `from` for
    /// a string, `Bytes` or list that has a size of its own, and the
    /// target's default or the shared size for one that doesn't.
    pub(crate) fn value_size(&self, ty: &Type, from: SizeSource) -> ValueSize {
        ValueSize {
            holds: self.holds(ty),
            bytes: self.memory_size(ty),
            borrowed: false,
            from: self.source_of(ty, from),
            owner: None,
            inside: (self.inside(ty, false), self.inside(ty, true)),
        }
    }

    /// What a value of `ty` holds, looking inside an `Option`.
    pub(crate) fn holds(&self, ty: &Type) -> Option<Holds> {
        match ty {
            Type::Option(item) => self.holds(item),
            ty if is_string(ty) => Some(Holds::Characters(self.bound(ty))),
            ty if is_bytes(ty) => Some(Holds::Values(self.bound(ty))),
            Type::List(_) | Type::SizedList(..) => Some(Holds::Items(self.capacity(ty))),
            Type::Map(..) => Some(Holds::Items(self.sizes.map_capacity(ty))),
            Type::Set(_) => Some(Holds::Items(self.sizes.set_capacity(ty))),
            _ => None,
        }
    }

    /// The most any string, or with `bytes` any `Bytes`, that a value of
    /// `ty` holds itself can hold: in a list, set, map, `Option` or
    /// `Result` too, but not inside a value or record.
    pub(crate) fn inside(&self, ty: &Type, bytes: bool) -> Option<i64> {
        match ty {
            ty if is_string(ty) => (!bytes).then(|| self.bound(ty)),
            ty if is_bytes(ty) => bytes.then(|| self.bound(ty)),
            Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
                self.inside(item, bytes)
            }
            Type::Map(a, b) | Type::Result(a, b) => {
                let (a, b) = (self.inside(a, bytes), self.inside(b, bytes));
                a.max(b)
            }
            _ => None,
        }
    }

    /// Where the size of a value of `ty` comes from: `sized`, when it's
    /// kept in a size of its own, or else the size every such value shares.
    fn source_of(&self, ty: &Type, sized: SizeSource) -> SizeSource {
        // A size written by hand always wins, even one that's the same as
        // the default, and a default kept because inference gave up says why.
        if matches!(sized, SizeSource::Written | SizeSource::Default { .. }) {
            return sized;
        }

        let default = |setting: &str| SizeSource::Default {
            setting: setting.to_string(),
            reason: None,
        };

        match ty {
            Type::Option(item) => self.source_of(item, sized),
            Type::String => default("strings_length"),
            Type::Bytes => default("bytes_length"),
            Type::List(item) if self.sizes.has_list_length(item) => {
                SizeSource::Shared(format!("List<{item}>"))
            }
            Type::Map(..) | Type::Set(_) if self.sizes.has_length(ty) => {
                SizeSource::Shared(ty.to_string())
            }
            Type::List(_) | Type::Map(..) | Type::Set(_) => default("the default list size"),
            ty if self.holds(ty).is_some() => sized,
            _ => SizeSource::Type,
        }
    }

    /// Notes that the `let` or function result declared at `span` is kept
    /// as `ty`, sized from `from` when it's kept in a size of its own.
    pub(crate) fn note_size(&self, span: Span, ty: &Type, from: SizeSource) {
        let size = self.value_size(ty, from);
        self.noted_sizes.borrow_mut().note(span, size);
    }

    /// What a parameter of `ty` holds, and the view or pointer it's passed
    /// as: a number is passed as itself.
    pub(crate) fn parameter_size(&self, ty: &Type, from: SizeSource) -> ValueSize {
        let mut size = self.value_size(ty, from);

        if is_string(ty) || is_bytes(ty) {
            size.bytes = self.c_layout("croft_string_view").map_or(0, |l| l.size);
            size.borrowed = true;
        } else if !self.is_scalar(ty) {
            size.bytes = self.sizes.pointer_size;
            size.borrowed = true;
        }

        size
    }

    /// Notes the size a `let` declared at `span`, in `context`, is kept
    /// in, as `ty`: from its `Length` when `set` changes it or when its
    /// value fills it, or else from its value.
    pub(crate) fn note_let_size(
        &self,
        context: &str,
        span: Span,
        ty: &Type,
        constraints: &[ConstraintUse],
        set_later: bool,
    ) {
        let length = self.length_bound(context, constraints);

        let held = match self.holds(ty) {
            Some(Holds::Characters(n) | Holds::Values(n) | Holds::Items(n)) => Some(n),
            None => None,
        };

        let from = match set_later || (length.is_some() && held == length) {
            true => written_source(constraints),
            false => SizeSource::Value,
        };

        // A `let` that `set` changes says where its inferred size came from.
        let from = (self.let_sources.borrow().get(&key(span)).cloned()).unwrap_or(from);

        self.note_size(span, ty, from);
    }

    /// Notes the size of a whole number `let` declared at `span`, kept in
    /// the C type `c_type` because of the values it can be.
    pub(crate) fn note_number_size(&self, span: Span, c_type: &str) {
        let bytes = self.c_layout(c_type).map_or(4, |layout| layout.size);

        let size = ValueSize {
            holds: None,
            bytes,
            borrowed: false,
            from: SizeSource::Value,
            owner: None,
            inside: (None, None),
        };

        self.noted_sizes.borrow_mut().note(span, size);
    }

    /// Adds the sizes written in declarations: every field, every
    /// function's and port operation's parameters and result, and every
    /// adapter operation's, command's and factory's parameters.
    fn declared_sizes(&self, sizes: &mut ValueSizes) {
        use SymbolKind::{Adapter, Aggregate, Entity, Event, Value};

        for kind in [Value, Entity, Aggregate, Event, Adapter] {
            for named in self.model.all(kind) {
                self.field_sizes(&named, sizes);
            }
        }

        for named in self.model.all(SymbolKind::Enum) {
            self.variant_sizes(&named, sizes);
        }

        for (name, context) in &self.program.contexts {
            for function in &context.functions {
                let found = self.model.lookup(name, &function.name.name);
                self.function_sizes(name, None, function, found.as_ref(), sizes);
            }

            for port in &context.ports {
                let found = self.model.lookup(name, &port.name.name);

                for operation in &port.operations {
                    self.parameter_sizes(name, None, operation.parameters.as_deref(), sizes);

                    if let Some(port) = &found {
                        let result = self.operation_result(port, &operation.name.name);
                        let from = written_source(&operation.return_constraints);
                        sizes.note_missing(operation.name.span, self.value_size(&result, from));
                    }
                }
            }

            for adapter in &context.adapters {
                for operation in &adapter.operations {
                    self.parameter_sizes(name, None, operation.parameters.as_deref(), sizes);
                }
            }

            for aggregate in &context.aggregates {
                let scope = Some(aggregate.name.name.as_str());

                for command in aggregate.commands.iter().chain(&aggregate.factories) {
                    self.parameter_sizes(name, scope, command.parameters.as_deref(), sizes);
                }
            }
        }
    }

    /// Adds the size of each field of `named` and what one `named` takes.
    fn field_sizes(&self, named: &Resolved, sizes: &mut ValueSizes) {
        if named.context.starts_with("Std.") {
            return;
        }

        let total = self.memory_size(&Type::Named(named.clone()));
        let declared = self.model.fields(named);

        for (name, ty, c_type) in self.struct_fields(named) {
            let Some((_, _, field)) = declared.iter().find(|(n, _, _)| *n == name) else {
                continue;
            };

            let kept = self.own_size(named, &name);
            let shown = kept.unwrap_or(ty);

            let bytes = match self.flag_bit(named, &name) {
                // A `Bool` packed into a bit of `croft_flags` takes no byte of its own.
                Some(_) => 0,
                None => {
                    (self.c_layout(&c_type)).map_or_else(|| self.memory_size(&shown), |l| l.size)
                }
            };

            // An adapter keeps full strings and lists, whatever their `Length`.
            let from = match named.kind {
                SymbolKind::Adapter => SizeSource::Type,
                _ => written_source(&field.constraints),
            };

            let mut size = self.value_size(&shown, from);
            size.bytes = bytes;
            size.owner = Some((named.name.clone(), total));

            sizes.note(field.name.span, size);
        }
    }

    /// Adds the size of each field of each variant of the enum `named`.
    fn variant_sizes(&self, named: &Resolved, sizes: &mut ValueSizes) {
        if named.context.starts_with("Std.") || self.model.is_error(&Type::Named(named.clone())) {
            return;
        }

        let Some(decl) = (self.program.contexts.get(&named.context))
            .and_then(|context| context.enums.iter().find(|e| e.name.name == named.name))
        else {
            return;
        };

        let total = self.memory_size(&Type::Named(named.clone()));

        for variant in self.variants(named) {
            let Some(written) = decl.variants.iter().find(|v| v.name.name == variant.name) else {
                continue;
            };

            for (name, ty) in &variant.fields {
                let Some(field) = written.fields.iter().find(|f| f.name.name == *name) else {
                    continue;
                };

                let from = written_source(&field.constraints);
                let mut size = self.value_size(ty, from);
                size.owner = Some((named.name.clone(), total));

                sizes.note(field.name.span, size);
            }
        }
    }

    /// Adds the sizes of a function's parameters, and of its result.
    fn function_sizes(
        &self,
        context: &str,
        aggregate: Option<&str>,
        function: &FunctionDecl,
        found: Option<&Resolved>,
        sizes: &mut ValueSizes,
    ) {
        self.parameter_sizes(context, aggregate, function.parameters.as_deref(), sizes);

        if function.return_type.is_none() || !function.type_parameters.is_empty() {
            return;
        }

        let declared = self.function_result(context, function);
        let returned = found.and_then(|found| self.result_of(found));

        let from = match &returned {
            Some(_)
                if self
                    .length_bound(context, &function.return_constraints)
                    .is_some() =>
            {
                SizeSource::Written
            }
            Some(_) => SizeSource::Body,
            None => SizeSource::Type,
        };

        let ty = returned.unwrap_or(declared);
        sizes.note_missing(function.name.span, self.value_size(&ty, from));
    }

    /// Adds the size of each parameter: what it holds, and the view or
    /// pointer it's passed as.
    fn parameter_sizes(
        &self,
        context: &str,
        aggregate: Option<&str>,
        parameters: Option<&[Parameter]>,
        sizes: &mut ValueSizes,
    ) {
        let parameters = parameters.unwrap_or(&[]);
        let lowered = self.lower_parameters(context, aggregate, parameters);

        for (parameter, (_, ty)) in parameters.iter().zip(lowered) {
            let mut size = self.parameter_size(&ty, written_source(&parameter.constraints));

            let range = (ty == Type::Int)
                .then(|| declared_range(self.program, &self.model, context, &parameter.constraints))
                .flatten();

            if let Some((low, high)) = range {
                size.bytes = self.c_layout(width_for(low, high)).map_or(4, |l| l.size);
            }

            sizes.note_missing(parameter.name.span, size);
        }
    }
}

/// `Written` when `constraints` hold a `Length` or a `Range`, a size
/// written by hand; otherwise the type decides.
fn written_source(constraints: &[ConstraintUse]) -> SizeSource {
    let written = (constraints.iter())
        .any(|c| !c.each && matches!(c.name.text().as_str(), "Length" | "Range"));

    match written {
        true => SizeSource::Written,
        false => SizeSource::Type,
    }
}

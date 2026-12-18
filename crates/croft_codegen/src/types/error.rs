//! Errors: every error in the program shares one C type, `croft_error`, which
//! holds a code and the fields of whichever error it is. `croft_error` can't
//! hold itself, so an error's field that holds another error is kept in a
//! narrower type of its own, with room for just the errors it can be.

use std::collections::HashSet;

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Type, VariantInfo};

use super::define::struct_definition;
use crate::names::{c_field, c_name, error_code};
use crate::Generator;

impl<'a> Generator<'a> {
    /// Every error, with its fields: declared errors, and the variants an
    /// error enum declares itself, such as `GameError.KeyboardUnavailable`.
    pub fn errors(&self) -> Vec<(Resolved, Vec<(String, Type)>)> {
        let mut errors: Vec<(Resolved, Vec<(String, Type)>)> =
            (self.model.all(SymbolKind::Error).into_iter())
                .map(|error| {
                    let fields = self
                        .model
                        .fields(&error)
                        .into_iter()
                        .map(|(name, ty, _)| (name, ty))
                        .collect();

                    (error, fields)
                })
                .collect();

        for enum_decl in self.model.all(SymbolKind::Enum) {
            if !self.model.is_error(&Type::Named(enum_decl.clone())) {
                continue;
            }

            for variant in self
                .model
                .variants(&enum_decl)
                .into_iter()
                .filter(|v| v.error.is_none())
            {
                let error = self.own_error(&enum_decl, &variant);

                // An included enum's variant is the same error in every enum
                // that includes it, so it's listed once.
                if errors.iter().all(|(listed, _)| *listed != error) {
                    errors.push((error, variant.fields));
                }
            }
        }

        errors
    }

    /// The error a variant of `owner`, an error enum, stands for. A variant
    /// an error enum declares itself is an error named after that enum, such
    /// as `Inner.Closed`, and stays that error in an enum that includes
    /// `Inner`, so it's matched the same however it was passed up.
    pub fn own_error(&self, owner: &Resolved, variant: &VariantInfo) -> Resolved {
        if let Some(error) = &variant.error {
            return error.clone();
        }

        let holder = self.error_holder(owner, variant);

        Resolved {
            context: holder.context.clone(),
            name: format!("{}.{}", holder.name, variant.name),
            kind: SymbolKind::Error,
        }
    }

    /// The error enum a variant of `owner` is an error of: the enum that
    /// declares it, or for a variant of an enum that isn't one of errors,
    /// such as `Coin` in `enum Trouble { include Coin, include Locked }`, the
    /// error enum that includes that enum, found through `owner`'s includes.
    fn error_holder(&self, owner: &Resolved, variant: &VariantInfo) -> Resolved {
        let declared = &variant.declared_in;

        if self.model.is_error(&Type::Named(declared.clone())) {
            return declared.clone();
        }

        for included in self.model.includes(owner) {
            let is_error = self.model.is_error(&Type::Named(included.clone()));

            let holds = (self.model.variants(&included).iter())
                .any(|v| v.name == variant.name && v.declared_in == *declared);

            if is_error && holds {
                return self.error_holder(&included, variant);
            }
        }

        owner.clone()
    }

    /// Where the fields of one error are kept in `value`, a `croft_error`
    /// holding it: `value.fields.<error>`. `None` when `ty` isn't one error,
    /// such as an enum of errors, which is matched to reach its fields.
    pub fn error_fields(&self, value: &str, ty: &Type) -> Option<String> {
        let Type::Named(error) = ty else {
            return None;
        };

        if error.kind != SymbolKind::Error {
            return None;
        }

        Some(format!("{value}.fields.{}", c_name(error)))
    }

    /// The C type and the errors of a field of an error whose type is an
    /// error, an error set or an enum of errors, such as `inner: Locked`. It's
    /// kept in `croft_error_<type>`, which is laid out as `croft_error` is but
    /// only has room for those errors. `None` for any other type.
    pub fn kept_error(&self, ty: &Type) -> Option<(String, Vec<Resolved>)> {
        let Type::Named(named) = ty else {
            return None;
        };

        if !self.model.is_error(ty) {
            return None;
        }

        let mut members: Vec<Resolved> = (self.model.variants(named).into_iter())
            .map(|variant| self.own_error(named, &variant))
            .collect();

        members.sort_by(|a, b| (&a.context, &a.name).cmp(&(&b.context, &b.name)));
        members.dedup();

        Some((format!("croft_error_{}", c_name(named)), members))
    }

    /// The struct that holds the fields of one error.
    pub fn fields_type(error: &Resolved) -> String {
        format!("croft_fields_{}", c_name(error))
    }

    /// A `#define` for each error's code, the struct for each error's
    /// fields, each after what it holds, then the `croft_error` struct.
    pub fn error_definition(&self) -> String {
        let errors = self.errors();
        let mut out = String::new();

        for (index, (error, _)) in errors.iter().enumerate() {
            out.push_str(&format!("#define {} {}\n", error_code(error), index + 1));
        }

        out.push('\n');

        let mut done = HashSet::new();

        for (error, _) in &errors {
            self.define_error_fields(error, &errors, &mut done, &mut out);
        }

        let all: Vec<Resolved> = errors.into_iter().map(|(error, _)| error).collect();
        out.push_str(&self.error_struct("croft_error", &all));

        out
    }

    /// The struct for an error that holds a code and the fields of any of
    /// `members`: `croft_error`, or the narrower type of a field.
    fn error_struct(&self, name: &str, members: &[Resolved]) -> String {
        let cases: String = (members.iter())
            .filter(|error| self.has_error_fields(error))
            .map(|error| format!("        {} {};\n", Self::fields_type(error), c_name(error)))
            .collect();

        let body = format!(
            "    croft_u16 code;\n    union {{\n{cases}        croft_u8 none;\n    }} fields;\n"
        );

        struct_definition(name, &body)
    }

    /// Whether an error has fields of its own.
    pub fn has_error_fields(&self, error: &Resolved) -> bool {
        (self.errors().into_iter()).any(|(found, fields)| found == *error && !fields.is_empty())
    }

    /// Adds the struct for one error's fields to `out`, after the narrower
    /// types of the errors it holds, unless it's already there. `done` names
    /// each struct written.
    fn define_error_fields(
        &self,
        error: &Resolved,
        errors: &[(Resolved, Vec<(String, Type)>)],
        done: &mut HashSet<String>,
        out: &mut String,
    ) {
        let Some((_, fields)) = errors.iter().find(|(found, _)| found == error) else {
            return;
        };

        let name = Self::fields_type(error);

        if fields.is_empty() || !done.insert(name.clone()) {
            return;
        }

        let mut body = String::new();

        for (field, ty) in fields {
            let Some((kept, members)) = self.kept_error(ty) else {
                body.push_str(&format!("    {} {};\n", self.c_type(ty), c_field(field)));
                continue;
            };

            for member in &members {
                self.define_error_fields(member, errors, done, out);
            }

            if done.insert(kept.clone()) {
                out.push_str(&self.error_struct(&kept, &members));
            }

            body.push_str(&format!("    {kept} {};\n", c_field(field)));
        }

        out.push_str(&struct_definition(&name, &body));
    }
}

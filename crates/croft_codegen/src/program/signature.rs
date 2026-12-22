//! Parameters and C signatures of generated functions. Numbers are passed by
//! value, strings as a borrowed `croft_string_view`, `Bytes` as a borrowed
//! `croft_bytes_view`, everything else by pointer, and every result through
//! `out`.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, FunctionDecl, Parameter};

use crate::function::range::Span;
use crate::function::Writer;
use crate::names::{c_local, c_name, c_parameter};
use crate::types::bounds::{is_bytes, is_string};
use crate::types::width::{declared_range, ranged_width, width_for};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The Croft type of each parameter, each bounded by its `Length`.
    pub(crate) fn lower_parameters(
        &self,
        context: &str,
        service: Option<&str>,
        parameters: &[Parameter],
    ) -> Vec<(String, Type)> {
        let lower = |p: &Parameter| {
            p.types.first().map_or(Type::Unknown, |ty| {
                self.model.lower_type(context, service, ty)
            })
        };

        parameters
            .iter()
            .map(|p| {
                let written = p.types.first();
                let ty = self.written_parameter_type(context, lower(p), &p.constraints, written);
                (p.name.name.clone(), ty)
            })
            .collect()
    }

    /// `void name(croft_int p_a, const Position *p_b, Result *out)`. A whole
    /// number is passed as a `croft_int` whatever its `Range`, so the check
    /// on the way in sees the number as it was given (`narrowed_signature`
    /// is the exception).
    pub fn signature(
        &self,
        name: &str,
        leading: &[String],
        parameters: &[(String, Type)],
        result: Option<&Type>,
    ) -> String {
        let mut list: Vec<String> = leading.to_vec();
        list.extend(self.parameter_list(parameters));

        self.signature_from(name, list, result)
    }

    /// `signature`, with each whole-number parameter named in `narrow`, by
    /// its place among `parameters`, passed in the C type given with it.
    /// Only a function every call to which proves those parameters' `Range`s
    /// is written this way, so a number is never cut short on the way in.
    pub fn narrowed_signature(
        &self,
        name: &str,
        parameters: &[(String, Type)],
        narrow: &[(usize, String)],
        result: Option<&Type>,
    ) -> String {
        let mut list = self.parameter_list(parameters);

        for (index, width) in narrow {
            if let (Some(written), Some((parameter, _))) =
                (list.get_mut(*index), parameters.get(*index))
            {
                *written = format!("{width} {}", c_parameter(parameter));
            }
        }

        self.signature_from(name, list, result)
    }

    /// `void name(list..., Result *out)`.
    fn signature_from(&self, name: &str, mut list: Vec<String>, result: Option<&Type>) -> String {
        if let Some(result) = result {
            list.push(format!("{} *out", self.c_type(result)));
        }

        let list = if list.is_empty() {
            "void".to_string()
        } else {
            list.join(", ")
        };

        format!("void {name}({list})")
    }

    /// The C declaration of each parameter, as `signature` writes it:
    /// `croft_string_view p_name`, `croft_int p_times` or
    /// `const Position *p_at`.
    pub fn parameter_list(&self, parameters: &[(String, Type)]) -> Vec<String> {
        let mut list = Vec::new();

        for (parameter, ty) in parameters {
            // A borrowed string or `Bytes` never names its own C type, so a
            // long `Length` on one adds no type to the program.
            if is_string(ty) {
                list.push(format!("croft_string_view {}", c_parameter(parameter)));
                continue;
            }

            if is_bytes(ty) {
                list.push(format!("croft_bytes_view {}", c_parameter(parameter)));
                continue;
            }

            let c_type = self.c_type(ty);

            list.push(if self.is_scalar(ty) {
                format!("{c_type} {}", c_parameter(parameter))
            } else {
                format!("const {c_type} *{}", c_parameter(parameter))
            });
        }

        list
    }
}

impl<'a> Generator<'a> {
    /// The declaration of a signature.
    pub(crate) fn signature_decl(&self, signature: &Resolved) -> Option<&'a FunctionDecl> {
        let context = self.program.contexts.get(&signature.context)?;

        (context.signatures.iter()).find(|s| s.name.name == signature.name)
    }

    /// The parameters of a signature, each bounded by its `Length`, as a
    /// function that fits it has them.
    pub fn signature_parameters(&self, signature: &Resolved) -> Vec<(String, Type)> {
        let parameters = (self.signature_decl(signature))
            .and_then(|decl| decl.parameters.as_deref())
            .unwrap_or(&[]);

        // One written in a service is looked up from inside it.
        let service =
            croft_analysis::symbols::split_name(&signature.name).map(|(service, _)| service);
        self.lower_parameters(&signature.context, service, parameters)
    }

    /// What a signature gives back, as a function that fits it does: bounded
    /// by a `Length` on its result, or by its type arguments' constraints.
    pub fn signature_result(&self, signature: &Resolved) -> Type {
        let Some(decl) = self.signature_decl(signature) else {
            return Type::Unknown;
        };

        self.declared_result(&signature.context, decl)
    }

    /// `typedef void (*Site_Handler)(const std_http_Request *p_request,
    /// std_http_Response *out);`: the C type of a value of a signature, a
    /// pointer to a function written as every function that fits it is.
    pub fn signature_definition(&self, signature: &Resolved) -> String {
        if self.signature_decl(signature).is_none() {
            return String::new();
        }

        if self.is_closing(signature) {
            return self.closing_definition(signature);
        }

        let parameters = self.signature_parameters(signature);
        let result = self.signature_result(signature);
        let pointer = format!("(*{})", c_name(signature));
        let written = self.signature(&pointer, &[], &parameters, Some(&result));

        format!("typedef {written};\n\n")
    }

    /// The values each whole-number parameter of a signature can be, from
    /// its `Range`, for `parameters` given under any names.
    pub fn signature_ranges(
        &self,
        signature: &Resolved,
        parameters: &[(String, Type)],
    ) -> Vec<Option<Span>> {
        let decl = self.signature_decl(signature);
        let constraints: Vec<&[ConstraintUse]> = (decl.iter())
            .flat_map(|decl| decl.parameters.iter().flatten())
            .map(|p| p.constraints.as_slice())
            .collect();

        self.parameter_ranges(&signature.context, parameters, &constraints)
    }

    /// The types a signature's C type names: its parameters' and its
    /// result's.
    pub fn signature_types(&self, signature: &Resolved) -> Vec<Type> {
        let mut types: Vec<Type> = (self.signature_parameters(signature).into_iter())
            .map(|(_, ty)| ty)
            .filter(|ty| !is_string(ty) && !is_bytes(ty))
            .collect();

        types.push(self.signature_result(signature));
        types
    }

    /// The values each whole-number parameter can be, from its `Range`.
    pub fn parameter_ranges(
        &self,
        context: &str,
        parameters: &[(String, Type)],
        constraints: &[&[ConstraintUse]],
    ) -> Vec<Option<Span>> {
        (parameters.iter().zip(constraints))
            .map(|((_, ty), constraints)| {
                if *ty != Type::Int {
                    return None;
                }

                let (low, high) = declared_range(self.program, &self.model, context, constraints)?;

                Some(Span::new(low, high))
            })
            .collect()
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// Records the values each whole-number parameter can be: its `Range`,
    /// which every call checks on the way in.
    pub fn note_parameter_ranges(
        &mut self,
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
    ) {
        self.chain = self.gen.chain_shape(parameters);

        for ((name, _), range) in parameters.iter().zip(ranges) {
            if let Some(range) = range {
                self.note_range(&c_parameter(name), *range);
                self.note_written_range(&c_parameter(name), Some(*range));
            }
        }
    }

    /// Records the values each whole-number parameter in `inferred` can be:
    /// the range every call passes it a number inside. It isn't a `Range`
    /// the program wrote, so a native given the parameter takes no narrow
    /// type from it, which could then differ from target to target.
    pub fn note_inferred_ranges(
        &mut self,
        parameters: &[(String, Type)],
        inferred: &[Option<Span>],
    ) {
        for ((name, _), range) in parameters.iter().zip(inferred) {
            if let Some(range) = range {
                self.note_range(&c_parameter(name), *range);
                self.inferred_parameters.insert(name.clone());
            }
        }
    }

    /// Copies each whole-number parameter whose `Range`, in `ranges`, fits
    /// a narrower C type than `croft_int` into a local of that type (as
    /// `ranged_width` names it, narrow only where `int` has 16 bits), and
    /// makes its Croft name refer to the local, so the body's arithmetic on
    /// it is worked out in an `int` on the Z80. It must be written after the parameters' checks: the check
    /// sees the number as it was given, and only a number inside the
    /// `Range` is copied, so none is ever cut short. `worked_with` says
    /// whether the body works anything out from a parameter; one it only
    /// passes on is left as it is, since a copy wouldn't gain anything.
    pub fn narrow_parameters(
        &mut self,
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
        worked_with: impl Fn(&str) -> bool,
    ) {
        for ((name, ty), range) in parameters.iter().zip(ranges) {
            let Some(range) = range.filter(|_| *ty == Type::Int) else {
                continue;
            };

            let width = width_for(range.low, range.high);

            if width == "croft_int" || !worked_with(name) {
                continue;
            }

            let variable = self.raw_variable(&c_local(name), &ranged_width(width));
            self.line(format!("{variable} = {};", c_parameter(name)));
            self.bind(name, variable.clone(), Type::Int);
            self.note_range(&variable, range);

            if !self.inferred_parameters.contains(name) {
                self.note_written_range(&variable, Some(range));
            }
        }
    }

    /// Makes each parameter's Croft name refer to its C parameter.
    pub fn bind_parameters(&mut self, parameters: &[(String, Type)]) {
        for (name, ty) in parameters {
            let c = c_parameter(name);
            self.parameter(&c);

            if is_string(ty) || is_bytes(ty) {
                self.views.insert(c.clone());
            }

            let value = if self.gen.is_scalar(ty) || is_string(ty) || is_bytes(ty) {
                c
            } else {
                format!("(*{c})")
            };

            self.bind(name, value, ty.clone());
        }
    }
}

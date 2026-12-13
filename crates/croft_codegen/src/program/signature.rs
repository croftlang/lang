//! Parameters and C signatures of generated functions. Numbers are passed by
//! value, strings as a borrowed `croft_string_view`, `Bytes` as a borrowed
//! `croft_bytes_view`, everything else by pointer, and every result through
//! `out`.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{ConstraintUse, FunctionDecl, Parameter};

use crate::function::range::Span;
use crate::function::Writer;
use crate::names::{c_name, c_parameter};
use crate::types::bounds::{is_bytes, is_string};
use crate::types::width::{declared_range, width_for};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The Croft type of each parameter, each bounded by its `Length`.
    pub(crate) fn lower_parameters(
        &self,
        context: &str,
        aggregate: Option<&str>,
        parameters: &[Parameter],
    ) -> Vec<(String, Type)> {
        let lower = |p: &Parameter| {
            p.types.first().map_or(Type::Unknown, |ty| {
                self.model.lower_type(context, aggregate, ty)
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

    /// `void name(croft_int p_a, const Position *p_b, Result *out)`.
    pub fn signature(
        &self,
        name: &str,
        leading: &[String],
        parameters: &[(String, Type)],
        result: Option<&Type>,
    ) -> String {
        self.ranged_signature(name, leading, parameters, &[], result)
    }

    /// A signature in which each whole number with a known range, in
    /// `ranges`, is passed in the smallest type that holds it. Only Croft
    /// calls these functions, so native code never sees the narrow types.
    pub fn ranged_signature(
        &self,
        name: &str,
        leading: &[String],
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
        result: Option<&Type>,
    ) -> String {
        let mut list: Vec<String> = leading.to_vec();
        list.extend(self.parameter_list(parameters, ranges));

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

    /// The C declaration of each parameter, as `ranged_signature` writes it:
    /// `croft_string_view p_name`, `CROFT_RANGED(croft_u8) p_times` or
    /// `const Position *p_at`.
    pub fn parameter_list(
        &self,
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
    ) -> Vec<String> {
        let mut list = Vec::new();

        for (index, (parameter, ty)) in parameters.iter().enumerate() {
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

            let c_type = match ranges.get(index).copied().flatten() {
                Some(range) if width_for(range.low, range.high) != "croft_int" => {
                    format!("CROFT_RANGED({})", width_for(range.low, range.high))
                }
                _ => self.c_type(ty),
            };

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
    fn signature_decl(&self, signature: &Resolved) -> Option<&'a FunctionDecl> {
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

    /// `typedef void (*Site_Handler)(const Std_Http_Request *p_request,
    /// Std_Http_Response *out);`: the C type of a value of a signature, a
    /// pointer to a function written as every function that fits it is.
    pub fn signature_definition(&self, signature: &Resolved) -> String {
        if self.signature_decl(signature).is_none() {
            return String::new();
        }

        if self.is_closing(signature) {
            return self.closing_definition(signature);
        }

        let parameters = self.signature_parameters(signature);
        let ranges = self.signature_ranges(signature, &parameters);
        let result = self.signature_result(signature);
        let pointer = format!("(*{})", c_name(signature));
        let written = self.ranged_signature(&pointer, &[], &parameters, &ranges, Some(&result));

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
    /// Records the values each whole-number parameter can be: its `Range`
    /// when the target checks it, else what its C type holds.
    pub fn note_parameter_ranges(
        &mut self,
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
    ) {
        self.chain = self.gen.chain_shape(parameters);

        for ((name, _), range) in parameters.iter().zip(ranges) {
            let Some(range) = range.and_then(|range| self.gen.held_range(range)) else {
                continue;
            };

            self.note_range(&c_parameter(name), range);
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

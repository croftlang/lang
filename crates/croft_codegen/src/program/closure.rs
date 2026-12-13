//! Closures. A named signature that a closure is made for anywhere in the
//! program is a C struct: the function, and a union with room for what
//! each of its closures copies. The function takes a pointer to that
//! first, as `p_captured`. A named function given as one is called through
//! a small function that takes `p_captured` and passes the rest on, so
//! calls straight to it don't change. A named signature with no closures
//! is still a pointer to a function.

use std::collections::BTreeMap;

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::Expr;

use crate::function::Writer;
use crate::names::{c_field, c_name, c_parameter};
use crate::types::memory::Layout;
use crate::Generator;

/// The first parameter of a function of a named signature with closures:
/// what the closure copied, or nothing for any other function.
pub(crate) const CAPTURED_PARAMETER: &str = "const void *p_captured";

/// What each closure of a named signature copies, by the closure's C name.
pub(crate) type Closures = BTreeMap<String, (Resolved, Vec<(String, Type)>)>;

impl<'a> Generator<'a> {
    /// Whether a closure is made for `signature` anywhere in the program,
    /// so its values are structs rather than pointers to functions.
    pub fn is_closing(&self, signature: &Resolved) -> bool {
        self.facts.closing.contains(signature)
    }

    /// Notes what the closure `lambda` of `signature` copies, each in the
    /// type it's kept in, for the struct its values are written as.
    pub(crate) fn note_closure(
        &self,
        lambda: &str,
        signature: &Resolved,
        captures: &[(String, Type)],
    ) {
        let noted = (signature.clone(), captures.to_vec());
        self.closures.borrow_mut().insert(lambda.to_string(), noted);
    }

    /// Each closure of `signature`, with what it copies, by C name.
    fn closures_of(&self, signature: &Resolved) -> Vec<(String, Vec<(String, Type)>)> {
        (self.closures.borrow().iter())
            .filter(|(_, (of, _))| of == signature)
            .map(|(lambda, (_, captures))| (lambda.clone(), captures.clone()))
            .collect()
    }

    /// The types what `signature`'s closures copy are kept in, which its C
    /// struct needs written first.
    pub(crate) fn closure_types(&self, signature: &Resolved) -> Vec<Type> {
        (self.closures_of(signature).into_iter())
            .flat_map(|(_, captures)| captures.into_iter().map(|(_, ty)| ty))
            .collect()
    }

    /// How a value of `signature`, which has closures, sits in memory: the
    /// function, then room for the largest closure's copies.
    pub(crate) fn closing_layout(&self, signature: &Resolved) -> Layout {
        let mut members = vec![self.scalar(1)];

        for (_, captures) in self.closures_of(signature) {
            members.push(self.record(captures.iter().map(|(_, ty)| self.memory_layout(ty))));
        }

        self.record([self.scalar(self.sizes.pointer_size), self.union(members)])
    }

    /// The C type of a value of `signature`, which has closures: a struct
    /// for each closure's copies, then the struct of the function and a
    /// union with room for any of them.
    pub(crate) fn closing_definition(&self, signature: &Resolved) -> String {
        let name = c_name(signature);
        let parameters = self.signature_parameters(signature);
        let ranges = self.signature_ranges(signature, &parameters);
        let result = self.signature_result(signature);
        let leading = [CAPTURED_PARAMETER.to_string()];
        let call = self.ranged_signature("(*call)", &leading, &parameters, &ranges, Some(&result));

        let mut out = String::new();
        let mut members = vec!["        char none;".to_string()];

        for (lambda, captures) in self.closures_of(signature) {
            let fields: Vec<String> = (captures.iter())
                .map(|(field, ty)| format!("    {} {};\n", self.c_type(ty), c_field(field)))
                .collect();

            out.push_str(&format!(
                "typedef struct {{\n{}}} {lambda}_captured;\n\n",
                fields.concat()
            ));
            members.push(format!("        {lambda}_captured {lambda};"));
        }

        out.push_str(&format!(
            "typedef struct {{\n    {call};\n    union {{\n{}\n    }} captured;\n}} {name};\n\n",
            members.join("\n")
        ));

        out
    }

    /// The C function a named function is called through as a value of
    /// `signature`, which has closures: it takes `p_captured` first, which
    /// it doesn't need, and passes the rest on.
    pub(crate) fn adapter(&self, function: &Resolved, signature: &Resolved) -> String {
        let called = c_name(function);
        let name = format!("{called}_as_{}", c_name(signature));

        if self.adapters.borrow().contains_key(&name) {
            return name;
        }

        let parameters = self.signature_parameters(signature);
        let ranges = self.signature_ranges(signature, &parameters);
        let result = self.signature_result(signature);
        let leading = [CAPTURED_PARAMETER.to_string()];
        let written = self.ranged_signature(&name, &leading, &parameters, &ranges, Some(&result));

        let mut passed: Vec<String> = parameters.iter().map(|(p, _)| c_parameter(p)).collect();
        passed.push("out".to_string());

        let code = format!(
            "{written}\n{{\n    (void)p_captured;\n    {called}({});\n}}\n\n",
            passed.join(", ")
        );

        let prototype = format!("{written};");
        self.adapters
            .borrow_mut()
            .insert(name.clone(), (prototype, code));

        name
    }

    /// Every adapter, as C, with its prototype added to `prototypes`.
    pub fn adapter_functions(&self, prototypes: &mut Vec<String>) -> String {
        let adapters = self.adapters.borrow();

        prototypes.extend(adapters.values().map(|(prototype, _)| prototype.clone()));
        adapters.values().map(|(_, code)| code.as_str()).collect()
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// What the closure `lambda` copies: each name it reads from around
    /// it, in the type it's kept in where the closure is made.
    pub fn capture_types(&self, lambda: &Expr) -> Vec<(String, Type)> {
        let Some(captures) = self.gen.facts.captures.get(&lambda.id) else {
            return Vec::new();
        };

        (captures.iter())
            .map(|(name, ty)| {
                let kept = self.lookup(name).map_or_else(|| ty.clone(), |(_, ty)| ty);
                (name.clone(), self.gen.owned_type(&kept))
            })
            .collect()
    }

    /// A value of `signature`, which has closures: `function`, with a copy
    /// of each of `captures`, which `function` is the closure for, read
    /// where it's made.
    pub fn closure_value(
        &mut self,
        function: &str,
        signature: &Resolved,
        captures: &[(String, Type)],
    ) -> String {
        let value = self.temp(&Type::Signature(signature.clone()));
        self.line(format!("{value}.call = {function};"));

        if captures.is_empty() {
            self.line(format!("{value}.captured.none = 0;"));
        }

        for (name, ty) in captures {
            let target = format!("{value}.captured.{function}.{}", c_field(name));
            let read = self.read_name(name);
            let from = self.lookup(name).map_or_else(|| ty.clone(), |(_, ty)| ty);
            self.store(&target, read, &from, ty);
        }

        value
    }

    /// In the function written for the closure `lambda`, makes each name it
    /// copied refer to its copy.
    pub fn bind_captures(&mut self, lambda: &str, captures: &[(String, Type)]) {
        self.parameter("p_captured");

        for (name, ty) in captures {
            let place = format!("((const {lambda}_captured *)p_captured)->{}", c_field(name));
            self.bind(name, place, ty.clone());
        }
    }
}

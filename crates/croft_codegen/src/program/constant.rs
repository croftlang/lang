//! Constants: a `#define` when the value is a number known now, otherwise a
//! global set once by `croft_init` when the program starts, each after the
//! constants it reads. `croft_init` then gives adapters' fields their
//! starting values, which may read any constant.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::Expr;

use crate::function::{Returns, Writer};
use crate::names::{c_field, c_name};
use crate::types::constant::evaluate;
use crate::Generator;

impl<'a> Generator<'a> {
    /// The `#define`s for the header, the globals, and `croft_init`, which
    /// sets each global after the constants it reads.
    pub fn constants(&self) -> (String, String, String) {
        let (mut defines, mut globals) = (String::new(), String::new());
        let mut set = Vec::new();

        for found in self.model.all(SymbolKind::Const) {
            let context = &self.program.contexts[&found.context];

            let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
                continue;
            };

            let ty = self.constant_type(&found);
            let name = c_name(&found);

            if self.is_scalar(&ty) {
                if let Some(value) = (self.model.constant_setting(&found.context, &found.name))
                    .or_else(|| self.known_constant(&found.context, &constant.value, &ty))
                {
                    defines.push_str(&format!("#define {name} ({value}L)\n"));
                    continue;
                }
            }

            globals.push_str(&format!("{} {name};\n", self.c_type(&ty)));
            set.push((found, constant, ty));
        }

        // In the order checking worked out: a value reads only constants set before it.
        let order = &self.facts.constant_order;
        set.sort_by_key(|(found, _, _)| order.iter().position(|placed| placed == found));

        let mut writer = Writer::new(self, "", Returns::Nothing);

        for (found, constant, ty) in set {
            let name = c_name(&found);
            writer.context = found.context.clone();

            // A value longer than the constant's `Length` is reported as breaking it.
            let written = self.model.lower_type(&found.context, None, &constant.ty);
            let length = writer.place_length(&found.name, &constant.constraints, &written);
            let value = writer.growing_into(length, |writer| writer.value(&constant.value, &ty));

            writer.line(format!("{name} = {value};"));

            // `croft check` has checked a value it could work out.
            if self.model.is_known(&found.context, &constant.value) {
                continue;
            }

            let target = writer.typed(name, &ty);

            for constraint in &constant.constraints {
                writer.check_constraint(&target, &ty, constraint, &found.name);
            }
        }

        self.adapter_starting_values(&mut writer);

        if !defines.is_empty() {
            defines.push('\n');
        }

        (defines, globals, writer.finish("void croft_init(void)"))
    }

    /// The value of a constant of type `ty` as the whole number its C holds,
    /// when it's known: a `Decimal` as its smallest units, so `const HALF:
    /// Decimal<2> = 5 / 2` is 250, as `croft check` works it out.
    fn known_constant(&self, context: &str, value: &Expr, ty: &Type) -> Option<i64> {
        match ty {
            Type::Decimal(places) => self.model.decimal_units(context, value, *places),
            _ => evaluate(self.program, &self.model, context, value),
        }
    }

    /// The type a constant is kept in: its written type, sized by its
    /// `Length` when it's a string, `Bytes` or list.
    pub fn constant_type(&self, found: &Resolved) -> Type {
        let context = &self.program.contexts[&found.context];

        let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
            return Type::Unknown;
        };

        let ty = self.model.lower_type(&found.context, None, &constant.ty);
        self.parameter_type(&found.context, ty, &constant.constraints)
    }

    /// Sets the fields of each adapter the target uses, for a port, a
    /// repository or `Storage`, to their starting values, and checks each
    /// against its field's constraints.
    fn adapter_starting_values(&self, writer: &mut Writer) {
        let mut adapters: Vec<_> = (self.bindings.values())
            .chain(self.storages.values())
            .collect();

        adapters.sort_by_key(|adapter| c_name(adapter));
        adapters.dedup();

        for adapter in adapters {
            let context = &self.program.contexts[&adapter.context];

            let Some(decl) = context
                .adapters
                .iter()
                .find(|a| a.name.name == adapter.name)
            else {
                continue;
            };

            writer.context = adapter.context.clone();

            for field in &decl.fields {
                let Some(value) = &field.value else { continue };
                let ty = self.model.lower_type(&adapter.context, None, &field.ty);
                let target = format!("{}_state.{}", c_name(adapter), c_field(&field.name.name));
                let what = format!("{}: {}", adapter.name, field.name.name);

                let length = writer.place_length(&what, &field.constraints, &ty);
                let value = writer.growing_into(length, |writer| writer.value(value, &ty));

                writer.line(format!("{target} = {value};"));

                for constraint in &field.constraints {
                    writer.check_constraint(&target, &ty, constraint, &what);
                }
            }
        }
    }
}

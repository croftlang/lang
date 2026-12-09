//! Constants: a `#define` when the value is a number known now, otherwise a
//! global set once by `croft_init` when the program starts. `croft_init`
//! also gives adapters' fields their starting values.

use croft_analysis::symbols::SymbolKind;

use crate::function::{Returns, Writer};
use crate::names::{c_field, c_name};
use crate::types::constant::evaluate;
use crate::Generator;

impl<'a> Generator<'a> {
    /// The `#define`s for the header, the globals, and `croft_init`.
    pub fn constants(&self) -> (String, String, String) {
        let (mut defines, mut globals) = (String::new(), String::new());
        let mut writer = Writer::new(self, "", Returns::Nothing);

        for found in self.model.all(SymbolKind::Const) {
            let context = &self.program.contexts[&found.context];

            let Some(constant) = context.consts.iter().find(|c| c.name.name == found.name) else {
                continue;
            };

            let ty = self.model.lower_type(&found.context, None, &constant.ty);
            let name = c_name(&found);

            if self.is_scalar(&ty) {
                if let Some(value) =
                    evaluate(self.program, &self.model, &found.context, &constant.value)
                {
                    defines.push_str(&format!("#define {name} ({value}L)\n"));
                    continue;
                }
            }

            globals.push_str(&format!("{} {name};\n", self.c_type(&ty)));
            writer.context = found.context.clone();

            let value = writer.value(&constant.value, &ty);
            writer.line(format!("{name} = {value};"));
        }

        self.adapter_starting_values(&mut writer);

        if !defines.is_empty() {
            defines.push('\n');
        }

        (defines, globals, writer.finish("void croft_init(void)"))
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

//! Strings with values put in them: `"Hello, {name}"`. Each part is read
//! as a view, numbers through `to_string` or as their format codes say,
//! and all of them are added in turn to one string with room for the
//! longest each can be, as `+` sizes joined text.

use croft_syntax::ast::InterpolatedPart;

use super::Writer;
use crate::types::bounds::is_string;

impl<'g, 'a> Writer<'g, 'a> {
    /// The string `parts` make, in a temporary of its own.
    pub(super) fn interpolation(&mut self, parts: &[InterpolatedPart]) -> String {
        let pieces: Vec<(String, i64)> = (parts.iter())
            .map(|part| self.interpolated_piece(part))
            .collect();

        let length = pieces.iter().map(|(_, length)| length).sum();
        let joined = self.gen.joined_text_type(length);
        let temp = self.temp(&joined);

        self.line(format!("{temp}.length = 0;"));

        for (view, _) in pieces {
            self.line(format!("croft_string_append({view}, CROFT_OUT({temp}));"));
        }

        temp
    }

    /// A view of one part of a string with values put in it, and the most
    /// characters it can hold.
    fn interpolated_piece(&mut self, part: &InterpolatedPart) -> (String, i64) {
        let value = match part {
            InterpolatedPart::Text(text) => {
                let view = format!(
                    "croft_string_view_from({}, {})",
                    self.gen.c_text(text),
                    text.len()
                );
                return (view, text.len() as i64);
            }
            InterpolatedPart::Value(value, Some(codes)) => {
                let (text, longest) = self.formatted(value, &codes.text);
                return (self.view_of(&text), longest);
            }
            InterpolatedPart::Value(value, None) => value,
        };

        let ty = self.type_of(value, None);

        let (view, bounded) = match is_string(&ty) {
            true => self.bounded_view(value),
            false => {
                let (text, digits) = self.number_text(value, &ty);
                (self.view_of(&text), digits)
            }
        };

        (view, self.gen.bound(&bounded))
    }
}

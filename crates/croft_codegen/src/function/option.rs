//! The built-in methods of options, and calling a lambda argument.

use croft_analysis::Type;
use croft_syntax::ast::{Argument, ExprKind};

use super::Writer;
use crate::types::bounds::{is_bytes, is_string};

impl<'g, 'a> Writer<'g, 'a> {
    /// A method of `option`, an option of `item`.
    pub(super) fn option_method(
        &mut self,
        option: &str,
        item: &Type,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        if name != "map" {
            let (present, value) = (format!("{option}.some"), format!("{option}.value"));
            return self.unwrap_or((&present, &value), item, arguments, ty);
        }

        let Type::Option(mapped) = ty else {
            return self.temp(ty);
        };

        let owned = self.gen.owned_type(mapped);

        if is_string(&owned) || is_bytes(&owned) {
            return self.map_text(option, item, arguments, &owned);
        }

        let temp = self.temp(ty);

        self.line(format!("{temp}.some = {option}.some;"));
        self.open(format!("if ({option}.some)"));

        let value = self.lambda(arguments, format!("{option}.value"), item, mapped);
        self.copy_whole(&format!("{temp}.value"), &value, mapped);
        self.close();

        temp
    }

    /// `option.map(lambda)` on `option`, an option of `item`, whose lambda
    /// gives a string or `Bytes` of `mapped`. The option it gives back holds
    /// the lambda's value in the size the value has, as `get` and `find`
    /// keep a list item's, so `.map(w -> w.letter)` on a one-letter field is
    /// a one-letter option copied whole, not one copied into a full string.
    fn map_text(
        &mut self,
        option: &str,
        item: &Type,
        arguments: &[Argument],
        mapped: &Type,
    ) -> String {
        // The lambda is written first, to learn the size of its value, then
        // moved under the test for one.
        let start = self.mark();

        let made = self.in_lambda(
            arguments,
            format!("{option}.value"),
            item,
            |writer, body| writer.eval(body, Some(mapped)),
        );

        let steps = self.take_since(start);

        let Some((value, made)) = made else {
            return self.temp(&Type::option(mapped.clone()));
        };

        let same_kind =
            is_string(&made) && is_string(mapped) || is_bytes(&made) && is_bytes(mapped);

        let kept = match same_kind {
            true => self.gen.owned_type(&made),
            false => mapped.clone(),
        };

        let temp = self.temp(&Type::option(kept.clone()));
        let target = format!("{temp}.value");

        self.line(format!("{temp}.some = {option}.some;"));
        self.open(format!("if ({option}.some)"));
        self.put_back(steps);

        if same_kind {
            self.copy_into(&target, &value, &made, &kept);
        } else {
            let value = self.convert(value, &made, &kept);
            self.copy_whole(&target, &value, &kept);
        }

        self.close();

        temp
    }

    /// `option.unwrap_or(fallback)`, or a result's: `value`, of type `item`,
    /// when `present` holds, and otherwise the fallback, in a value with room
    /// for the strings of either.
    pub(super) fn unwrap_or(
        &mut self,
        (present, value): (&str, &str),
        item: &Type,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        let Some(argument) = arguments.first() else {
            return "0".to_string();
        };

        // A literal is only written out when it is needed.
        if let ExprKind::String(text) = &argument.value.kind {
            let length = text.len();

            // A borrowed string, or else the literal, which stays put too.
            if let Type::Borrowed(bound) = item {
                let ty = Type::Borrowed((*bound).max(length as u32));
                let temp = self.temp(&ty);

                self.line(format!(
                    "{temp} = {present} ? {value} : croft_string_view_from({}, {length});",
                    self.gen.c_text(text)
                ));

                return temp;
            }

            let literal = self.gen.exact_text_type(length as i64);
            let ty = self.gen.keep_bound(&self.gen.wider(item, &literal), ty);
            let temp = self.temp(&ty);

            self.open(format!("if ({present})"));
            self.copy_into(&temp, value, item, &ty);
            self.close();

            self.open("else");
            self.assign(&temp, &argument.value, &ty);
            self.close();

            return temp;
        }

        // The fallback is only worked out when there's no value, unless that
        // could show something: a port it calls, `debug`, or a check that
        // stops the program still happens whether there's a value or not.
        let lazy = self.can_skip(&argument.value);

        // A large value's fallback is written straight into the result.
        let same_type = self.gen.c_type(item) == self.gen.c_type(ty);
        let worked_out = !matches!(argument.value.kind, ExprKind::Name(_));

        if same_type && worked_out && self.gen.copied_in_parts(ty) {
            let temp = self.temp(ty);

            if !lazy {
                self.value_into(&temp, &argument.value, ty);
                self.open(format!("if ({present})"));
                self.copy_whole(&temp, value, ty);
                self.close();

                return temp;
            }

            self.open(format!("if ({present})"));
            self.copy_whole(&temp, value, ty);
            self.close();

            self.open("else");
            self.value_into(&temp, &argument.value, ty);
            self.close();

            return temp;
        }

        let start = self.mark();
        let (fallback, fallback_type) = self.eval(&argument.value, Some(ty));
        let ty = self
            .gen
            .keep_bound(&self.gen.wider(item, &fallback_type), ty);

        // The fallback as a value of the result's type, but for its bounds.
        let given = self.gen.keep_bound(&fallback_type, &ty);
        let fallback = self.convert(fallback, &fallback_type, &given);
        let temp = self.temp(&ty);

        // The steps that work the fallback out, moved to where there's no
        // value. One that's a plain C expression is already only worked out
        // there.
        let steps = (lazy && self.mark() > start).then(|| self.take_since(start));

        // A number or a borrowed string is picked with `?:`; anything else
        // is copied in an `if`, as cc65 stops with an internal error on a
        // `?:` between structs that aren't 1, 2 or 4 bytes.
        if self.gen.c_type(item) == self.gen.c_type(&ty)
            && self.gen.c_type(&given) == self.gen.c_type(&ty)
            && (self.gen.is_scalar(&ty) || matches!(ty, Type::Borrowed(_)))
            && steps.is_none()
        {
            self.line(format!("{temp} = {present} ? {value} : {fallback};"));

            return temp;
        }

        self.open(format!("if ({present})"));
        self.copy_into(&temp, value, item, &ty);
        self.close();

        self.open("else");

        if let Some(steps) = steps {
            self.put_back(steps);
        }

        self.copy_into(&temp, &fallback, &given, &ty);
        self.close();

        temp
    }
}

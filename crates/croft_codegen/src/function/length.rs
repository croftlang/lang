//! The `Length` of the place a value is being written to: a `let`, a
//! result or a field. A list, set or map that runs out of room while it's
//! written breaks that `Length`, so the program stops with the message
//! the place's own check gives rather than only that a list is full.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::ConstraintUse;

use super::{Returns, Writer};
use crate::types::bounds::{is_bytes, is_string, unbounded};
use crate::types::constant::evaluate;
use crate::Generator;

/// The `Length` of the place whose value is being written: a list, set or
/// map of its type that is full when it grows has more items than it allows.
#[derive(Clone)]
pub struct TargetLength {
    /// The type of the place.
    pub ty: Type,
    /// The most items its `Length` allows.
    pub most: i64,
    /// The C string of the message breaking it stops the program with.
    pub message: String,
}

/// Where a `Length` was written, so its names and constants are looked up
/// there, and how a message names the place it's on.
struct LengthPlace<'p> {
    /// The context the constraint was written in.
    context: &'p str,
    /// How a message names the place, such as `Kit: items`.
    what: String,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// The `Length` among the constraints a `let` name of type `ty` wrote.
    pub(super) fn let_length(
        &self,
        name: &str,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<TargetLength> {
        let place = LengthPlace {
            context: &self.context,
            what: self.let_label(name),
        };

        self.target_length(&place, constraints, ty)
    }

    /// The room the function's own result keeps for a `let` of type `ty`
    /// whose `Length` names the parameter that result's `Length` names, as
    /// `let data: Bytes & Length(0, most)` does in an adapter giving back
    /// `Result<Bytes, FileError> & Length(0, most)`: the most any call asks
    /// for. Any other `let` has none.
    pub(super) fn result_room(&self, constraints: &[ConstraintUse], ty: &Type) -> Option<Type> {
        let named = Generator::length_names(constraints)?;

        if self.result_length.as_deref() != Some(named) {
            return None;
        }

        let Returns::Value(result) = &self.returns else {
            return None;
        };

        let room = match result {
            Type::Result(value, _) => value.as_ref(),
            Type::Option(value) => value.as_ref(),
            other => other,
        };

        (unbounded(room) == unbounded(ty) && (is_bytes(ty) || is_string(ty))).then(|| room.clone())
    }

    /// The `Length` of what `name = ...` changes: a `let mut` name.
    pub(super) fn set_length(&self, name: &str) -> Option<TargetLength> {
        let (_, ty) = self.lookup(name)?;
        let constraints = self.let_constraints.get(name)?;

        self.let_length(name, constraints, &ty)
    }

    /// The `Length` of the field `field` of `owner`, a value, named as its
    /// field check names it: `Kit: items`.
    pub(super) fn field_length(&self, owner: &Resolved, field: &str) -> Option<TargetLength> {
        let fields = self.gen.model.fields(owner);
        let (_, ty, decl) = fields.iter().find(|(name, _, _)| name == field)?;

        let place = LengthPlace {
            context: &owner.context,
            what: format!("{}: {field}", owner.name),
        };

        self.target_length(&place, &decl.constraints, ty)
    }

    /// The `Length` on the messages of `channel`, of type `ty`, named as
    /// its send names it: `lines.send: message`.
    pub(super) fn channel_length(&self, channel: &Resolved, ty: &Type) -> Option<TargetLength> {
        let context = self.gen.program.contexts.get(&channel.context)?;
        let decl = (context.channels.iter()).find(|c| c.name.name == channel.name)?;

        let place = LengthPlace {
            context: &channel.context,
            what: format!("{}.send: message", channel.name),
        };

        self.target_length(&place, &decl.item.constraints, ty)
    }

    /// The `Length` among `constraints` on a place of type `ty` written in
    /// this writer's context, such as a module's `let mut`. `what` names the
    /// place as its check does: `list_shelf.items`.
    pub fn place_length(
        &self,
        what: &str,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<TargetLength> {
        let place = LengthPlace {
            context: &self.context,
            what: what.to_string(),
        };

        self.target_length(&place, constraints, ty)
    }

    /// The `Length` among the constraints of a result of type `ty`, written
    /// in `context`, named as its result check names it: `grow: the result`.
    /// A `Result` has no result check, so it has none.
    pub fn result_length(
        &self,
        context: &str,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<TargetLength> {
        if matches!(ty, Type::Result(..)) {
            return None;
        }

        let place = LengthPlace {
            context,
            what: format!("{}: the result", self.result_label()),
        };

        self.target_length(&place, constraints, ty)
    }

    /// The built-in `Length` among `constraints` on a place of type `ty`,
    /// when it's on the place itself rather than each item and its most is
    /// known now.
    fn target_length(
        &self,
        place: &LengthPlace,
        constraints: &[ConstraintUse],
        ty: &Type,
    ) -> Option<TargetLength> {
        let length = constraints.iter().find(|constraint| {
            let declared = (self.gen.model)
                .resolve(place.context, None, &constraint.name)
                .is_some_and(|found| found.kind == SymbolKind::Constraint);

            !constraint.each && !declared && constraint.name.text() == "Length"
        })?;

        let (program, model) = (self.gen.program, &self.gen.model);
        let most = evaluate(program, model, place.context, length.arguments.last()?)?;

        let message = format!("{} must satisfy {}", place.what, length.text());

        Some(TargetLength {
            ty: ty.clone(),
            most,
            message: self.gen.c_text(&message),
        })
    }

    /// Writes with `length` as the `Length` of the place being written,
    /// then goes back to the one before.
    pub fn growing_into<T>(
        &mut self,
        length: Option<TargetLength>,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.growing, length);
        let written = write(self);

        self.growing = previous;
        written
    }

    /// The C string a list, set or map of type `ty` with room for
    /// `capacity` items stops the program with when it runs out of
    /// room: the `Length` of the place being given it as its value, when
    /// one item more than `capacity` breaks it, or `plain`.
    pub fn full_message(&self, ty: &Type, capacity: i64, plain: &str) -> String {
        let broken = (self.growing.as_ref())
            .filter(|length| unbounded(&length.ty) == unbounded(ty) && length.most <= capacity);

        match broken {
            Some(length) => length.message.clone(),
            None => self.gen.c_text(plain),
        }
    }

    /// The C string the program stops with when a string or `Bytes` of
    /// type `from` doesn't fit `target`, of type `to`: `plain`, unless the
    /// `let` or field being written has a `Length` that much room can't
    /// hold, which it names, or `target` is the result. A result with a
    /// `Length` of its own names it,
    /// and one with none names what gives it back and says how to give it a
    /// `Length` long enough for `from`, since a caller sizes what it keeps
    /// from the result's type. It never suggests a size that's no longer
    /// than the room that ran out.
    pub fn too_long_message(&self, target: &str, from: &Type, to: &Type, plain: &str) -> String {
        let room = self.gen.bound(to);

        // A `let` or field kept in the size its `Length` gives it is too
        // short for a value that breaks that `Length`, so the message names it.
        let broken = (self.growing.as_ref())
            .filter(|length| unbounded(&length.ty) == unbounded(to) && length.most <= room);

        if let (Some(length), false) = (broken, target.starts_with("(*out)")) {
            return length.message.clone();
        }

        let Returns::Value(result) = &self.returns else {
            return self.gen.c_text(plain);
        };

        if self.result_label().is_empty() || !target.starts_with("(*out)") {
            return self.gen.c_text(plain);
        }

        if let Some(length) = broken {
            return length.message.clone();
        }

        let (unit, written) = if is_bytes(to) {
            ("bytes", "Bytes")
        } else {
            ("characters", "String")
        };

        let longer = format!(
            "{}: the result is longer than {room} {unit}",
            self.result_label()
        );

        // Only a result that is the string or `Bytes` itself takes the
        // `Length` shown.
        if target != "(*out)" || unbounded(result) != unbounded(to) {
            return self.gen.c_text(&longer);
        }

        let most = self.gen.bound(from);

        // No more than the room that just ran out would fail as well, so
        // with no longer size known, the message suggests none.
        if most <= room {
            return self.gen.c_text(&longer);
        }

        self.gen.c_text(&format!(
            "{longer}: give the result a Length, such as `: {written} & Length(0, {most})`"
        ))
    }
}

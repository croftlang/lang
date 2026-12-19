//! The prototypes of the native C functions adapters call. A native is
//! declared nowhere in Croft, so its prototype is written from the calls to
//! it: each parameter takes the C type of what a call gives it.
//!
//! A whole number whose `Range` fits 8 or 16 bits is given in the
//! `croft_ranged_*` type that holds it, which is narrow only where `int` has
//! 16 bits, and any other whole number in a `croft_int`. A native called in
//! more than one place takes, for each whole number, the type that holds
//! what every call gives it, and a `croft_int` when any call gives one with
//! no `Range`.
//!
//! A `Range` can read a constant that a target sets, so the type of a
//! whole number can change from target to target while the native's C
//! stays the same. So each whole number a native takes also gets a type
//! name of its own in program.h, made of the native's name and the
//! argument's, such as `air_draw_sprite_x`, and the native's C uses it.
//!
//! Every native any adapter operation calls is declared, but a package's
//! native C is built whole, whatever the program uses. So program.h also
//! defines `CROFT_USES_` and the native's name for each native the program
//! still calls once the functions nothing can call are left out, and native
//! C can wrap a native in `#ifdef CROFT_USES_air_draw_map` to leave it out
//! of programs that never call it.

use std::collections::{BTreeMap, BTreeSet};

use crate::function::mentions;
use crate::function::range::Span;
use crate::types::width::{ranged_width, width_for};

/// A parameter of a native, as one call gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeParameter {
    /// A whole number, with the values its `Range` allows when it has one
    /// whose ends are constants, and the name the call gives it when the
    /// argument is a name, such as `x` or `position.x`.
    Whole {
        range: Option<Span>,
        name: Option<String>,
    },
    /// Anything else, in this C type.
    Other(String),
}

/// One call to a native: its name, and its parameters as the call gives
/// them, with the pointer for its result last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCall {
    pub name: String,
    pub parameters: Vec<NativeParameter>,
}

/// The prototype of each native `calls` call, once each, in order of name,
/// with a `typedef` before it for each whole number it takes.
pub fn native_prototypes(calls: &[NativeCall]) -> Vec<String> {
    let mut natives: BTreeMap<&str, Vec<NativeParameter>> = BTreeMap::new();

    for call in calls {
        let Some(kept) = natives.get_mut(call.name.as_str()) else {
            natives.insert(&call.name, call.parameters.clone());
            continue;
        };

        // Calls that give a different number of arguments can't share a
        // prototype, so the first one's is kept, and C reports the rest.
        if kept.len() != call.parameters.len() {
            continue;
        }

        for (kept, given) in kept.iter_mut().zip(&call.parameters) {
            *kept = holding_both(kept, given);
        }
    }

    natives
        .into_iter()
        .map(|(name, parameters)| prototype(name, &parameters))
        .collect()
}

/// A `#define CROFT_USES_<native>` line for each native in `calls` that
/// `source` still calls, once each, in order of name. `source` is the
/// program's C after the functions nothing can call are left out, so a
/// native that only an unused adapter operation calls gets none, and native
/// C can leave out what the program never calls with `#ifdef`.
pub fn native_uses(calls: &[NativeCall], source: &str) -> Vec<String> {
    let names: BTreeSet<&str> = (calls.iter())
        .map(|call| call.name.as_str())
        .filter(|name| mentions(source, name))
        .collect();

    names
        .into_iter()
        .map(|name| format!("#define CROFT_USES_{name}"))
        .collect()
}

/// The prototype of the native `name`, after a `typedef` for each whole
/// number it takes, which the prototype then uses.
fn prototype(name: &str, parameters: &[NativeParameter]) -> String {
    let names = whole_number_names(parameters);
    let mut typedefs = String::new();
    let mut types = Vec::new();

    for (parameter, own_name) in parameters.iter().zip(&names) {
        let Some(own_name) = own_name else {
            types.push(c_type(parameter));
            continue;
        };

        let type_name = format!("{name}_{own_name}");

        typedefs.push_str(&format!("typedef {} {type_name};\n", c_type(parameter)));
        types.push(type_name);
    }

    format!("{typedefs}void {name}({});", types.join(", "))
}

/// The name that follows the native's own in each whole number's type:
/// the name every call gives the argument, or `argument_` and its place,
/// counted from 1, when the argument has no name, when calls give it
/// different names, or when two arguments have the same one. A parameter
/// that isn't a whole number gets none.
fn whole_number_names(parameters: &[NativeParameter]) -> Vec<Option<String>> {
    let given: Vec<Option<&str>> = (parameters.iter())
        .map(|parameter| match parameter {
            NativeParameter::Whole { name, .. } => name.as_deref(),
            NativeParameter::Other(_) => None,
        })
        .collect();

    (parameters.iter().enumerate())
        .map(|(index, parameter)| {
            if !matches!(parameter, NativeParameter::Whole { .. }) {
                return None;
            }

            let place = format!("argument_{}", index + 1);

            let Some(name) = given[index] else {
                return Some(place);
            };

            let shared = given.iter().filter(|other| **other == Some(name)).count() > 1;

            match shared {
                true => Some(place),
                false => Some(name.to_string()),
            }
        })
        .collect()
}

/// The parameter that takes what both `kept` and `given` give: a whole
/// number in a type that holds both ranges, with the name both give it, or
/// the first C type otherwise.
fn holding_both(kept: &NativeParameter, given: &NativeParameter) -> NativeParameter {
    let (
        NativeParameter::Whole {
            range: kept_range,
            name: kept_name,
        },
        NativeParameter::Whole {
            range: given_range,
            name: given_name,
        },
    ) = (kept, given)
    else {
        return kept.clone();
    };

    let range = match (kept_range, given_range) {
        (Some(kept), Some(given)) => Some(Span::new(
            kept.low.min(given.low),
            kept.high.max(given.high),
        )),
        _ => None,
    };

    let name = match kept_name == given_name {
        true => kept_name.clone(),
        false => None,
    };

    NativeParameter::Whole { range, name }
}

/// The C type of a native's parameter: a whole number with a `Range` that
/// fits 8 or 16 bits in its `croft_ranged_*` type, and any other in a
/// `croft_int`.
fn c_type(parameter: &NativeParameter) -> String {
    match parameter {
        NativeParameter::Whole {
            range: Some(span), ..
        } => ranged_width(width_for(span.low, span.high)),
        NativeParameter::Whole { range: None, .. } => "croft_int".to_string(),
        NativeParameter::Other(c_type) => c_type.clone(),
    }
}

/// The prototypes written for ranges and for calls that differ, and the
/// names of the types their whole numbers take.
#[cfg(test)]
mod tests {
    use super::*;

    /// A call to `name` giving `parameters`.
    fn call(name: &str, parameters: &[NativeParameter]) -> NativeCall {
        NativeCall {
            name: name.to_string(),
            parameters: parameters.to_vec(),
        }
    }

    /// A whole number from `low` to `high`, given with no name.
    fn whole(low: i64, high: i64) -> NativeParameter {
        NativeParameter::Whole {
            range: Some(Span::new(low, high)),
            name: None,
        }
    }

    /// A whole number from `low` to `high`, given by the name `name`.
    fn named(name: &str, low: i64, high: i64) -> NativeParameter {
        NativeParameter::Whole {
            range: Some(Span::new(low, high)),
            name: Some(name.to_string()),
        }
    }

    /// A whole number with no `Range`, given with no name.
    fn any_whole() -> NativeParameter {
        NativeParameter::Whole {
            range: None,
            name: None,
        }
    }

    /// A pointer for a whole-number result.
    fn result() -> NativeParameter {
        NativeParameter::Other("croft_int *".to_string())
    }

    /// Each `Range` takes the narrowest type that holds it, a signed one
    /// before `croft_u16`, as a Croft function's parameter does.
    #[test]
    fn gives_each_range_the_narrowest_type_that_holds_it() {
        let calls = [call(
            "put",
            &[
                whole(0, 255),
                whole(-128, 127),
                whole(-1, 255),
                whole(0, 65535),
                whole(0, 65536),
                any_whole(),
                result(),
            ],
        )];

        assert_eq!(
            native_prototypes(&calls),
            ["typedef croft_ranged_u8 put_argument_1;\n\
              typedef croft_ranged_i8 put_argument_2;\n\
              typedef croft_ranged_i16 put_argument_3;\n\
              typedef croft_ranged_u16 put_argument_4;\n\
              typedef croft_int put_argument_5;\n\
              typedef croft_int put_argument_6;\n\
              void put(put_argument_1, put_argument_2, put_argument_3, put_argument_4, put_argument_5, put_argument_6, croft_int *);"]
        );
    }

    /// A native called in two places holds what both give, and takes a
    /// `croft_int` where either gives a number with no `Range`.
    #[test]
    fn holds_what_every_call_gives() {
        let calls = [
            call("mark", &[whole(0, 200), whole(0, 9), result()]),
            call("mark", &[whole(-4, 4), any_whole(), result()]),
            call("count", &[whole(0, 9), result()]),
            call("count", &[whole(3, 39), result()]),
        ];

        assert_eq!(
            native_prototypes(&calls),
            [
                "typedef croft_ranged_u8 count_argument_1;\n\
                 void count(count_argument_1, croft_int *);",
                "typedef croft_ranged_i16 mark_argument_1;\n\
                 typedef croft_int mark_argument_2;\n\
                 void mark(mark_argument_1, mark_argument_2, croft_int *);",
            ]
        );
    }

    /// A whole number's type is named after the name every call gives the
    /// argument, and after its place when calls give it different names
    /// or two arguments share one. Other parameters get no type of their
    /// own.
    #[test]
    fn names_each_whole_number_after_its_argument() {
        let view = NativeParameter::Other("croft_string_view".to_string());

        let calls = [
            call(
                "draw",
                &[
                    named("x", 0, 240),
                    view.clone(),
                    named("y", 0, 191),
                    result(),
                ],
            ),
            call(
                "draw",
                &[named("x", 0, 304), view, named("top", 0, 191), result()],
            ),
            call("pair", &[named("n", 0, 9), named("n", 0, 9), result()]),
        ];

        assert_eq!(
            native_prototypes(&calls),
            [
                "typedef croft_ranged_i16 draw_x;\n\
                 typedef croft_ranged_u8 draw_argument_3;\n\
                 void draw(draw_x, croft_string_view, draw_argument_3, croft_int *);",
                "typedef croft_ranged_u8 pair_argument_1;\n\
                 typedef croft_ranged_u8 pair_argument_2;\n\
                 void pair(pair_argument_1, pair_argument_2, croft_int *);",
            ]
        );
    }

    /// A native the C still calls is defined once, however many calls it
    /// has, and one it no longer calls, or names only inside a longer
    /// name, isn't.
    #[test]
    fn defines_the_natives_the_c_still_calls() {
        let calls = [
            call("lamp_light", &[result()]),
            call("lamp_dim", &[result()]),
            call("lamp_light", &[result()]),
        ];

        let source = "    lamp_light(&out);\n    lamp_dimmer = 1;\n";

        assert_eq!(
            native_uses(&calls, source),
            ["#define CROFT_USES_lamp_light"]
        );
    }
}

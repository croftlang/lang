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

use std::collections::BTreeMap;

use crate::function::range::Span;
use crate::types::width::{ranged_width, width_for};

/// A parameter of a native, as one call gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeParameter {
    /// A whole number, with the values its `Range` allows when it has one
    /// whose ends are constants.
    Whole(Option<Span>),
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

/// The prototype of each native `calls` call, once each, in order of name.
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
        .map(|(name, parameters)| {
            let types: Vec<String> = parameters.iter().map(c_type).collect();
            format!("void {name}({});", types.join(", "))
        })
        .collect()
}

/// The parameter that takes what both `kept` and `given` give: a whole
/// number in a type that holds both ranges, or the first C type otherwise.
fn holding_both(kept: &NativeParameter, given: &NativeParameter) -> NativeParameter {
    match (kept, given) {
        (NativeParameter::Whole(Some(kept)), NativeParameter::Whole(Some(given))) => {
            NativeParameter::Whole(Some(Span::new(
                kept.low.min(given.low),
                kept.high.max(given.high),
            )))
        }
        (NativeParameter::Whole(_), NativeParameter::Whole(_)) => NativeParameter::Whole(None),
        (kept, _) => kept.clone(),
    }
}

/// The C type of a native's parameter: a whole number with a `Range` that
/// fits 8 or 16 bits in its `croft_ranged_*` type, and any other in a
/// `croft_int`.
fn c_type(parameter: &NativeParameter) -> String {
    match parameter {
        NativeParameter::Whole(Some(span)) => ranged_width(width_for(span.low, span.high)),
        NativeParameter::Whole(None) => "croft_int".to_string(),
        NativeParameter::Other(c_type) => c_type.clone(),
    }
}

/// The prototypes written for ranges and for calls that differ.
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

    /// A whole number from `low` to `high`.
    fn whole(low: i64, high: i64) -> NativeParameter {
        NativeParameter::Whole(Some(Span::new(low, high)))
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
                NativeParameter::Whole(None),
                result(),
            ],
        )];

        assert_eq!(
            native_prototypes(&calls),
            ["void put(croft_ranged_u8, croft_ranged_i8, croft_ranged_i16, croft_ranged_u16, croft_int, croft_int, croft_int *);"]
        );
    }

    /// A native called in two places holds what both give, and takes a
    /// `croft_int` where either gives a number with no `Range`.
    #[test]
    fn holds_what_every_call_gives() {
        let calls = [
            call("mark", &[whole(0, 200), whole(0, 9), result()]),
            call(
                "mark",
                &[whole(-4, 4), NativeParameter::Whole(None), result()],
            ),
            call("count", &[whole(0, 9), result()]),
            call("count", &[whole(3, 39), result()]),
        ];

        assert_eq!(
            native_prototypes(&calls),
            [
                "void count(croft_ranged_u8, croft_int *);",
                "void mark(croft_ranged_i16, croft_int, croft_int *);",
            ]
        );
    }
}

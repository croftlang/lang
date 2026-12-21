//! C entry points for exported functions. C outside the program, such as a
//! host's shim around a WebAssembly build, calls a function the program's
//! own modules export by its C name, with any number, so that function has
//! to check every argument and take each whole number as a `croft_int`.
//! Calls inside the program don't need either: they can prove a parameter's
//! `Range` and pass a narrower type (see `proven_ranges.rs`).
//!
//! So an exported function whose calls could prove some of its checks is
//! written twice. The version Croft calls is named `croft_inside_` and its
//! C name, and is written like any other function. The entry point keeps
//! the exported name and the whole-number signature, checks every
//! argument, and calls the inside version, which counts as a call that
//! proves and knows everything.
//!
//! A call in Croft that can't prove those checks calls the entry point,
//! which makes them. When the inside version still checks its arguments
//! once every call is written, or nothing but the entry point calls it,
//! the entry point gains nothing. Then `settle_proven_ranges` takes it out and gives the inside
//! version back its exported name, so the C is what it would be without
//! one.

use croft_analysis::types::Resolved;
use croft_analysis::Type;

use super::proven_ranges::KNOWN;
use crate::names::{c_name, c_parameter};
use crate::Generator;

/// What the version of an exported function that Croft calls is named,
/// before its C name. No Croft name gives a C name starting this way.
pub const INSIDE: &str = "croft_inside_";

/// An exported function's C entry point.
#[derive(Clone, Debug)]
pub struct EntryPoint {
    /// The C name of the version Croft calls.
    pub inside: String,
    /// The exported C name, which the entry point has.
    pub exported: String,
    /// The entry point, as C.
    pub text: String,
    /// Its prototype.
    pub prototype: String,
}

impl<'a> Generator<'a> {
    /// The C name calls in Croft call `found` by: the inside version's when
    /// it has an entry point, and its own otherwise.
    pub fn inside_name(&self, found: &Resolved) -> String {
        let name = c_name(found);

        match self.has_entry_point(found) {
            true => format!("{INSIDE}{name}"),
            false => name,
        }
    }

    /// Whether `found` is exported from the program's own modules and has
    /// checks a call could prove, so calls in Croft may skip them.
    pub(crate) fn has_entry_point(&self, found: &Resolved) -> bool {
        if !self.is_own_export(found) {
            return false;
        }

        !self.provable_ranges(found).is_empty() || !self.provable_known(found).is_empty()
    }

    /// The entry point of `found`, which takes `parameters` and gives back
    /// `result`: it makes `check`, the whole check of its arguments, then
    /// calls `inside` with them. Noted for `settle_proven_ranges`, with
    /// its prototype added to `prototypes`.
    pub fn entry_point(
        &self,
        found: &Resolved,
        inside: &str,
        (parameters, result): (&[(String, Type)], &Type),
        check: Option<String>,
        prototypes: &mut Vec<String>,
    ) -> String {
        let exported = c_name(found);
        let signature = self.signature(&exported, &[], parameters, Some(result));

        let mut passed: Vec<String> = (parameters.iter())
            .map(|(name, _)| c_parameter(name))
            .collect();
        passed.push("out".to_string());

        // The entry point has checked every argument, so its call proves
        // and knows all an inside call could.
        let call = format!("{KNOWN}{inside}({});", passed.join(", "));

        let lines: String = (check.iter().chain([&call]))
            .map(|line| format!("    {line}\n"))
            .collect();

        let text = format!("{signature}\n{{\n{lines}}}\n\n");
        let prototype = format!("{signature};");

        prototypes.push(prototype.clone());

        self.entry_points.borrow_mut().push(EntryPoint {
            inside: inside.to_string(),
            exported,
            text: text.clone(),
            prototype,
        });

        text
    }
}

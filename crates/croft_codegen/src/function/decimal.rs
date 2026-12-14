//! Arithmetic on `Decimal`s. Adding and subtracting work on the whole numbers
//! underneath; multiplying and dividing rescale and round half to even. Each
//! is checked for going past the 32 bits those whole numbers have, and says
//! a decimal is what doesn't fit. Where a `Decimal` is expected, whole
//! numbers are made `Decimal`s before the arithmetic, so `10 / 4` is 2.50.

use croft_analysis::Type;
use croft_syntax::ast::{BinaryOp, Expr};

use super::Writer;
use crate::types::constant::scale;

impl<'g, 'a> Writer<'g, 'a> {
    /// `left op right` on two `Decimal`s.
    pub(super) fn decimal_arithmetic(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        places: u32,
    ) -> String {
        let decimal = Type::Decimal(places);
        let unit = scale(places);
        let left_type = self.type_of(left, None);
        let right_type = self.type_of(right, None);
        let both = left_type == decimal && right_type == decimal;

        // Where a `Decimal` is expected, two whole numbers are multiplied as
        // `Decimal`s, so the left one is made one first.
        let left_type = match (&left_type, &right_type) {
            (Type::Int, Type::Int) => decimal.clone(),
            _ => left_type,
        };

        match op {
            BinaryOp::Multiply if !both => {
                let left = self.value(left, &left_type);
                let right = self.value(right, &right_type);
                format!("croft_decimal_scale({left}, {right})")
            }
            BinaryOp::Multiply => {
                let left = self.value(left, &decimal);
                let right = self.value(right, &decimal);
                format!("croft_decimal_multiply({left}, {right}, {unit}L)")
            }
            BinaryOp::Divide if right_type == Type::Int => {
                let left = self.value(left, &decimal);
                let right = self.value(right, &Type::Int);
                format!("croft_divide_even({left}, {right})")
            }
            BinaryOp::Divide => {
                let left = self.value(left, &decimal);
                let right = self.value(right, &decimal);
                format!("croft_decimal_divide({left}, {right}, {unit}L)")
            }
            BinaryOp::Subtract => {
                let left = self.value(left, &decimal);
                let right = self.value(right, &decimal);
                format!("croft_decimal_subtract({left}, {right})")
            }
            _ => {
                let left = self.value(left, &decimal);
                let right = self.value(right, &decimal);
                format!("croft_decimal_add({left}, {right})")
            }
        }
    }
}

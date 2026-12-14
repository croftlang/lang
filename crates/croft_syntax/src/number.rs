//! `Float` literals written with an exponent, such as `1.5e-3`.

/// The furthest an exponent may move the point when a literal is written
/// out in full. A `Float` holds nothing past about 1.8e308 or closer to 0
/// than about 4.9e-324, so a literal moved further is checked as a `Float`
/// and never worked out as exact digits.
const LONGEST_EXPONENT: i64 = 400;

/// A `Float` literal written out without an exponent, with its point moved
/// as the exponent says: `1.5e-3` is `0.0015`, `2.5e+00` is `2.5` and `1e9`
/// is `1000000000`. A literal with no exponent comes back as it is, without
/// its `_`s. `None` when the exponent moves the point too far to write out.
pub fn written_out(text: &str) -> Option<String> {
    let text: String = text.chars().filter(|c| *c != '_').collect();

    let Some(at) = text.find(['e', 'E']) else {
        return Some(text);
    };

    let exponent: i64 = text[at + 1..].parse().ok()?;

    if exponent.abs() > LONGEST_EXPONENT {
        return None;
    }

    let (whole, part) = text[..at].split_once('.').unwrap_or((&text[..at], ""));
    let digits = format!("{whole}{part}");

    // Where the point goes, counted in digits from the left.
    let point = whole.len() as i64 + exponent;

    if point <= 0 {
        let zeros = "0".repeat(point.unsigned_abs() as usize);
        return Some(format!("0.{zeros}{digits}"));
    }

    let point = point as usize;

    if point >= digits.len() {
        let zeros = "0".repeat(point - digits.len());
        return Some(format!("{digits}{zeros}"));
    }

    Some(format!("{}.{}", &digits[..point], &digits[point..]))
}

#[cfg(test)]
mod tests {
    use super::written_out;

    #[test]
    fn moves_the_point_as_the_exponent_says() {
        let cases = [
            ("1.5e-3", "0.0015"),
            ("6.02E23", "602000000000000000000000"),
            ("1e9", "1000000000"),
            ("2.5e+00", "2.5"),
            ("1.66007664274403694e-03", "0.00166007664274403694"),
            ("12.5e1", "125"),
            ("12.5e-1", "1.25"),
            ("1.50e1", "15.0"),
            ("1_000.5e-2", "10.005"),
            ("0e0", "0"),
            ("2.5", "2.5"),
        ];

        for (written, expected) in cases {
            assert_eq!(written_out(written).as_deref(), Some(expected), "{written}");
        }
    }

    #[test]
    fn gives_nothing_for_an_exponent_too_far_to_write_out() {
        assert_eq!(written_out("1e401"), None);
        assert_eq!(written_out("1e-99999999999999999999"), None);
    }
}

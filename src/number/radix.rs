use crate::error::{BcError, Result};
use crate::number::{BcNum, pow10};
use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};

fn digit_value(ch: char) -> Option<u32> {
    match ch {
        '0'..='9' => Some(ch as u32 - '0' as u32),
        'A'..='F' => Some(10 + (ch as u32 - 'A' as u32)),
        _ => None,
    }
}

/// Parse a raw numeric literal (from lexer) under the current `ibase` (2..=16),
/// following POSIX `bc` semantics:
/// - A single-character integer digit (`0`-`9` or `A`-`F`) always evaluates to its
///   numeric value (0..15), regardless of `ibase` (e.g., `ibase=16; ibase=A`).
/// - In multi-digit or fractional numbers, digits `>= ibase` are clamped to `ibase - 1`.
pub fn parse_with_ibase(raw: &str, ibase: u32) -> Result<BcNum> {
    if !(2..=16).contains(&ibase) {
        return Err(BcError::Runtime(format!(
            "ibase must be between 2 and 16 (got {ibase})"
        )));
    }

    let (neg, body) = if let Some(rest) = raw.strip_prefix('-') {
        (true, rest)
    } else {
        (false, raw)
    };

    if body.is_empty() || body == "." {
        return Err(BcError::Runtime(format!("invalid number literal '{raw}'")));
    }

    // POSIX single-digit rule: single digit without decimal point is never clamped by ibase.
    if !body.contains('.') && body.len() == 1 {
        let ch = body.chars().next().unwrap();
        let v = digit_value(ch)
            .ok_or_else(|| BcError::Runtime(format!("invalid digit '{ch}' in '{raw}'")))?;
        let mut bi = BigInt::from(v);
        if neg {
            bi = -bi;
        }
        return Ok(BcNum::from_bigint(bi));
    }

    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };

    let base_bi = BigInt::from(ibase);
    let mut int_val = BigInt::zero();
    for ch in int_part.chars() {
        let raw_v = digit_value(ch)
            .ok_or_else(|| BcError::Runtime(format!("invalid digit '{ch}' in '{raw}'")))?;
        let v = raw_v.min(ibase - 1);
        int_val = int_val * &base_bi + v;
    }

    let mut result = if let Some(frac) = frac_part {
        let k = frac.len();
        if k == 0 {
            BcNum::from_parts(int_val, 0)
        } else if ibase == 10 {
            let mut frac_val = BigInt::zero();
            for ch in frac.chars() {
                let raw_v = digit_value(ch)
                    .ok_or_else(|| BcError::Runtime(format!("invalid digit '{ch}' in '{raw}'")))?;
                let v = raw_v.min(9);
                frac_val = frac_val * 10u8 + v;
            }
            let unscaled = int_val * pow10(k) + frac_val;
            BcNum::from_parts(unscaled, k)
        } else {
            let mut frac_val = BigInt::zero();
            let mut denom = BigInt::from(1u8);
            for ch in frac.chars() {
                let raw_v = digit_value(ch)
                    .ok_or_else(|| BcError::Runtime(format!("invalid digit '{ch}' in '{raw}'")))?;
                let v = raw_v.min(ibase - 1);
                frac_val = frac_val * &base_bi + v;
                denom *= &base_bi;
            }
            // POSIX bc computes non-decimal fractional part to k decimal digits:
            // dec_frac = floor(frac_val * 10^k / ibase^k)
            let dec_frac = (frac_val * pow10(k)) / denom;
            if int_val.is_zero() && dec_frac.is_zero() {
                BcNum::zero()
            } else {
                let unscaled = int_val * pow10(k) + dec_frac;
                BcNum::from_parts(unscaled, k)
            }
        }
    } else {
        BcNum::from_parts(int_val, 0)
    };

    if neg {
        result = result.neg();
    }
    Ok(result)
}

/// Format a `BcNum` in the requested `obase` (>= 2), following POSIX `bc` rules:
/// - `obase == 10`: standard decimal, omitting leading zero for `0 < |x| < 1` (e.g. `.33333`).
/// - `2 <= obase <= 16`: single-character uppercase digits `0-9A-F`.
/// - `obase > 16`: space-separated fixed-width decimal digit groups (width = digits of `obase - 1`).
pub fn format_with_obase(num: &BcNum, obase: u32) -> String {
    if obase == 10 {
        return format_base10(num);
    }

    let is_neg = num.is_negative();
    let abs = num.abs();
    let sign_prefix = if is_neg { "-" } else { "" };

    let int_part = abs.to_bigint_trunc();
    let base_bi = BigInt::from(obase);
    let mut int_digits: Vec<u32> = Vec::new();
    if int_part.is_zero() {
        int_digits.push(0);
    } else {
        let mut q = int_part.clone();
        while !q.is_zero() {
            let r = (&q % &base_bi).to_u32().unwrap_or(0);
            int_digits.push(r);
            q /= &base_bi;
        }
        int_digits.reverse();
    }

    // Fractional part in base `obase`
    let mut frac_digits: Vec<u32> = Vec::new();
    if abs.scale > 0 {
        let denom = pow10(abs.scale);
        let mut rem = &abs.unscaled % &denom;
        // POSIX bc: generate enough base-`obase` digits d such that obase^d >= 10^scale
        // (i.e., stop when max_val >= denom).
        let mut max_val = BigInt::from(1u8);
        while max_val < denom {
            rem *= &base_bi;
            let d = (&rem / &denom).to_u32().unwrap_or(0);
            rem %= &denom;
            frac_digits.push(d);
            max_val *= &base_bi;
        }
    }

    if obase <= 16 {
        let to_ch = |d: u32| -> char {
            if d < 10 {
                (b'0' + d as u8) as char
            } else {
                (b'A' + (d - 10) as u8) as char
            }
        };
        let mut out = String::from(sign_prefix);
        if int_part.is_zero() && !frac_digits.is_empty() {
            // POSIX omits leading 0 when there is a fractional part
        } else {
            for d in &int_digits {
                out.push(to_ch(*d));
            }
        }
        if !frac_digits.is_empty() {
            out.push('.');
            for d in &frac_digits {
                out.push(to_ch(*d));
            }
        }
        out
    } else {
        // obase > 16: space-separated fixed-width decimal digits (width = len(obase - 1))
        let width = (obase - 1).to_string().len();
        let mut out = String::from(sign_prefix);
        if int_part.is_zero() && !frac_digits.is_empty() {
            // No integer digits before '.'
        } else {
            for d in &int_digits {
                out.push(' ');
                out.push_str(&format!("{d:0>width$}"));
            }
        }
        if !frac_digits.is_empty() {
            out.push('.');
            for d in &frac_digits {
                out.push(' ');
                out.push_str(&format!("{d:0>width$}"));
            }
        }
        out
    }
}

fn format_base10(num: &BcNum) -> String {
    if num.unscaled.is_zero() {
        if num.scale == 0 {
            return "0".to_string();
        }
        // In POSIX bc: 0.00 prints as "0" unless scaled? Wait: let's check POSIX bc!
        // Actually in POSIX bc: `0.00` prints as `0`! Wait: `scale=2; 0/1` prints `0`.
        // Let's handle `0` cleanly: POSIX bc prints zero as `0`.
        return "0".to_string();
    }

    let sign = if num.is_negative() { "-" } else { "" };
    let digits = num.unscaled.magnitude().to_str_radix(10);

    if num.scale == 0 {
        return format!("{sign}{digits}");
    }

    if digits.len() <= num.scale {
        let zeros = "0".repeat(num.scale - digits.len());
        format!("{sign}.{zeros}{digits}")
    } else {
        let split = digits.len() - num.scale;
        let (int_part, frac_part) = digits.split_at(split);
        format!("{sign}{int_part}.{frac_part}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn test_basic_decimal_ops() {
        let a = BcNum::from_decimal_str("1").unwrap();
        let b = BcNum::from_decimal_str("3").unwrap();
        assert_eq!(a.div(&b, 5).unwrap().format_decimal(), ".33333");
        assert_eq!(a.div(&b, 0).unwrap().format_decimal(), "0");

        let x = BcNum::from_decimal_str("1.50").unwrap();
        assert_eq!(x.scale(), 2);
        assert_eq!(x.length(), 3);

        let z = BcNum::from_decimal_str("0.00").unwrap();
        assert_eq!(z.scale(), 2);
        assert_eq!(z.length(), 2);
        assert_eq!(z.format_decimal(), "0");

        let small = BcNum::from_decimal_str("0.05").unwrap();
        assert_eq!(small.scale(), 2);
        assert_eq!(small.length(), 1);
    }

    #[test]
    fn test_ibase_and_obase() {
        assert_eq!(parse_with_ibase("FF", 16).unwrap().format_decimal(), "255");
        assert_eq!(parse_with_ibase("A", 10).unwrap().format_decimal(), "10");
        assert_eq!(parse_with_ibase("A", 16).unwrap().format_decimal(), "10");
        assert_eq!(parse_with_ibase("1011", 2).unwrap().format_decimal(), "11");
        assert_eq!(parse_with_ibase(".11", 2).unwrap().format_decimal(), ".75");

        let n = BcNum::from_i64(255);
        assert_eq!(format_with_obase(&n, 16), "FF");
        assert_eq!(format_with_obase(&n, 2), "11111111");
        assert_eq!(format_with_obase(&n, 100), " 02 55");
    }

    #[test]
    fn test_sqrt_and_pow() {
        let cancel = AtomicBool::new(false);
        let two = BcNum::from_i64(2);
        assert_eq!(two.sqrt(5, &cancel).unwrap().format_decimal(), "1.41421");
        let neg_two = BcNum::from_i64(-2);
        assert_eq!(two.pow(&neg_two, 5, &cancel).unwrap().format_decimal(), ".25000");
    }
}

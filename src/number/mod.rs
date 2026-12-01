pub mod ops;
pub mod radix;

use num_bigint::{BigInt, Sign};
use num_traits::{Signed, ToPrimitive, Zero};
use std::cmp::Ordering;
use std::fmt;

/// Arbitrary-precision decimal number with explicit trailing-zero scale tracking,
/// matching POSIX `bc` semantics.
///
/// Mathematical value = `unscaled * 10^(-scale)`.
#[derive(Debug, Clone)]
pub struct BcNum {
    pub(crate) unscaled: BigInt,
    pub(crate) scale: usize,
}

impl BcNum {
    pub fn zero() -> Self {
        Self {
            unscaled: BigInt::zero(),
            scale: 0,
        }
    }

    pub fn zero_with_scale(scale: usize) -> Self {
        Self {
            unscaled: BigInt::zero(),
            scale,
        }
    }

    pub fn one() -> Self {
        Self {
            unscaled: BigInt::from(1u8),
            scale: 0,
        }
    }

    pub fn from_i64(v: i64) -> Self {
        Self {
            unscaled: BigInt::from(v),
            scale: 0,
        }
    }

    pub fn from_u64(v: u64) -> Self {
        Self {
            unscaled: BigInt::from(v),
            scale: 0,
        }
    }

    pub fn from_usize(v: usize) -> Self {
        Self {
            unscaled: BigInt::from(v),
            scale: 0,
        }
    }

    pub fn from_bigint(unscaled: BigInt) -> Self {
        Self { unscaled, scale: 0 }
    }

    pub fn from_parts(unscaled: BigInt, scale: usize) -> Self {
        Self { unscaled, scale }
    }

    pub fn from_decimal_str(s: &str) -> crate::error::Result<Self> {
        radix::parse_with_ibase(s, 10)
    }

    #[inline]
    pub fn unscaled(&self) -> &BigInt {
        &self.unscaled
    }

    #[inline]
    pub fn scale(&self) -> usize {
        self.scale
    }

    #[inline]
    pub fn is_zero(&self) -> bool {
        self.unscaled.is_zero()
    }

    #[inline]
    pub fn is_negative(&self) -> bool {
        self.unscaled.sign() == Sign::Minus
    }

    #[inline]
    pub fn is_positive(&self) -> bool {
        self.unscaled.sign() == Sign::Plus
    }

    pub fn neg(&self) -> Self {
        Self {
            unscaled: -&self.unscaled,
            scale: self.scale,
        }
    }

    pub fn abs(&self) -> Self {
        Self {
            unscaled: self.unscaled.abs(),
            scale: self.scale,
        }
    }

    /// POSIX `bc` `length(x)`: total number of significant decimal digits.
    /// Special case: `length(0)` is `1`; `length(0.00)` is `2` (`max(1, scale)`).
    pub fn length(&self) -> usize {
        if self.unscaled.is_zero() {
            return self.scale.max(1);
        }
        self.unscaled.magnitude().to_str_radix(10).len()
    }

    /// Rescale to `target_scale`, truncating toward zero if `target_scale < self.scale`
    /// or padding trailing zeros if `target_scale > self.scale`.
    pub fn rescale_trunc(&self, target_scale: usize) -> Self {
        if target_scale == self.scale {
            return self.clone();
        }
        if target_scale > self.scale {
            let factor = pow10(target_scale - self.scale);
            Self {
                unscaled: &self.unscaled * factor,
                scale: target_scale,
            }
        } else {
            let divisor = pow10(self.scale - target_scale);
            Self {
                unscaled: &self.unscaled / divisor,
                scale: target_scale,
            }
        }
    }

    /// Remove trailing fractional zeros while keeping the value intact.
    pub fn strip_trailing_zeros(&self) -> Self {
        if self.scale == 0 {
            return self.clone();
        }
        if self.unscaled.is_zero() {
            return Self::zero();
        }
        let s = self.unscaled.magnitude().to_str_radix(10);
        let trailing = s.bytes().rev().take_while(|&b| b == b'0').count();
        let trim = trailing.min(self.scale);
        if trim == 0 {
            return self.clone();
        }
        self.rescale_trunc(self.scale - trim)
    }

    /// Round half away from zero to `target_scale` decimal places.
    pub fn round_half_away(&self, target_scale: usize) -> Self {
        if target_scale >= self.scale {
            return self.rescale_trunc(target_scale);
        }
        let drop = self.scale - target_scale;
        let divisor = pow10(drop);
        let half = &divisor / 2u8;
        let abs_u = self.unscaled.abs();
        let q = &abs_u / &divisor;
        let r = &abs_u % &divisor;
        let rounded_abs = if r >= half { q + 1u8 } else { q };
        let signed = if self.is_negative() {
            -rounded_abs
        } else {
            rounded_abs
        };
        Self {
            unscaled: signed,
            scale: target_scale,
        }
    }

    /// Truncate fractional digits toward zero and return integer part.
    pub fn to_bigint_trunc(&self) -> BigInt {
        if self.scale == 0 {
            self.unscaled.clone()
        } else {
            &self.unscaled / pow10(self.scale)
        }
    }

    pub fn to_i64_trunc(&self) -> Option<i64> {
        self.to_bigint_trunc().to_i64()
    }

    pub fn to_usize_trunc(&self) -> Option<usize> {
        self.to_bigint_trunc().to_usize()
    }

    pub fn to_u32_trunc(&self) -> Option<u32> {
        self.to_bigint_trunc().to_u32()
    }

    pub fn to_f64_approx(&self) -> Option<f64> {
        self.format_decimal().parse::<f64>().ok()
    }

    /// Floor: largest integer <= self.
    pub fn floor(&self) -> Self {
        if self.scale == 0 {
            return self.clone();
        }
        let d = pow10(self.scale);
        let q = &self.unscaled / &d;
        let r = &self.unscaled % &d;
        let res = if r.sign() == Sign::Minus { q - 1u8 } else { q };
        Self::from_bigint(res)
    }

    /// Ceil: smallest integer >= self.
    pub fn ceil(&self) -> Self {
        if self.scale == 0 {
            return self.clone();
        }
        let d = pow10(self.scale);
        let q = &self.unscaled / &d;
        let r = &self.unscaled % &d;
        let res = if r.sign() == Sign::Plus { q + 1u8 } else { q };
        Self::from_bigint(res)
    }

    /// Format in base 10 following POSIX `bc` style (no leading 0 for `|x| < 1` when non-zero).
    pub fn format_decimal(&self) -> String {
        radix::format_with_obase(self, 10)
    }

    /// Format in base 10 with human-friendly leading zero (`0.33333`) for TUI inspection panels.
    pub fn format_pretty(&self) -> String {
        let s = self.format_decimal();
        if let Some(rest) = s.strip_prefix("-.") {
            format!("-0.{rest}")
        } else if let Some(rest) = s.strip_prefix('.') {
            format!("0.{rest}")
        } else {
            s
        }
    }
}

/// Compute `10^exp` as a `BigInt`.
pub fn pow10(exp: usize) -> BigInt {
    if exp == 0 {
        return BigInt::from(1u8);
    }
    if exp <= 18 {
        return BigInt::from(10u64.pow(exp as u32));
    }
    // Fast binary exponentiation
    let mut base = BigInt::from(10u8);
    let mut result = BigInt::from(1u8);
    let mut e = exp;
    while e > 0 {
        if e & 1 == 1 {
            result *= &base;
        }
        e >>= 1;
        if e > 0 {
            base = &base * &base;
        }
    }
    result
}

impl PartialEq for BcNum {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for BcNum {}

impl PartialOrd for BcNum {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BcNum {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.scale == other.scale {
            return self.unscaled.cmp(&other.unscaled);
        }
        if self.scale < other.scale {
            let lhs = &self.unscaled * pow10(other.scale - self.scale);
            lhs.cmp(&other.unscaled)
        } else {
            let rhs = &other.unscaled * pow10(self.scale - other.scale);
            self.unscaled.cmp(&rhs)
        }
    }
}

impl fmt::Display for BcNum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_decimal())
    }
}

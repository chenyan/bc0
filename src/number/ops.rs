use crate::error::{BcError, Result};
use crate::number::{BcNum, pow10};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use std::sync::atomic::{AtomicBool, Ordering};

impl BcNum {
    /// `a + b` with POSIX scale `max(scale(a), scale(b))`.
    pub fn add(&self, rhs: &Self) -> Self {
        let target_scale = self.scale.max(rhs.scale);
        let lhs_u = if self.scale < target_scale {
            &self.unscaled * pow10(target_scale - self.scale)
        } else {
            self.unscaled.clone()
        };
        let rhs_u = if rhs.scale < target_scale {
            &rhs.unscaled * pow10(target_scale - rhs.scale)
        } else {
            rhs.unscaled.clone()
        };
        Self::from_parts(lhs_u + rhs_u, target_scale)
    }

    /// `a - b` with POSIX scale `max(scale(a), scale(b))`.
    pub fn sub(&self, rhs: &Self) -> Self {
        let target_scale = self.scale.max(rhs.scale);
        let lhs_u = if self.scale < target_scale {
            &self.unscaled * pow10(target_scale - self.scale)
        } else {
            self.unscaled.clone()
        };
        let rhs_u = if rhs.scale < target_scale {
            &rhs.unscaled * pow10(target_scale - rhs.scale)
        } else {
            rhs.unscaled.clone()
        };
        Self::from_parts(lhs_u - rhs_u, target_scale)
    }

    /// `a * b` with POSIX scale `min(s_a + s_b, max(global_scale, s_a, s_b))`.
    pub fn mul(&self, rhs: &Self, global_scale: usize) -> Self {
        let full_scale = self.scale + rhs.scale;
        let max_allowed = global_scale.max(self.scale).max(rhs.scale);
        let target_scale = full_scale.min(max_allowed);
        let prod = &self.unscaled * &rhs.unscaled;
        let full = Self::from_parts(prod, full_scale);
        full.rescale_trunc(target_scale)
    }

    /// `a / b` with POSIX scale `global_scale`, truncated toward zero.
    pub fn div(&self, rhs: &Self, global_scale: usize) -> Result<Self> {
        if rhs.is_zero() {
            return Err(BcError::DivisionByZero);
        }
        // Value = (a_u / 10^s_a) / (b_u / 10^s_b)
        // We want floor/trunc(Value * 10^global_scale)
        // = (a_u * 10^(global_scale + s_b)) / (b_u * 10^s_a)
        let num_shift = global_scale + rhs.scale;
        let den_shift = self.scale;
        let (num, den) = if num_shift >= den_shift {
            (&self.unscaled * pow10(num_shift - den_shift), rhs.unscaled.clone())
        } else {
            (self.unscaled.clone(), &rhs.unscaled * pow10(den_shift - num_shift))
        };
        Ok(Self::from_parts(num / den, global_scale))
    }

    /// `a % b` defined per POSIX `bc` as `a - (a / b) * b` at current `global_scale`.
    /// Result scale is `max(global_scale + scale(b), scale(a))`.
    pub fn rem(&self, rhs: &Self, global_scale: usize) -> Result<Self> {
        if rhs.is_zero() {
            return Err(BcError::DivisionByZero);
        }
        let q = self.div(rhs, global_scale)?;
        // Multiply q * rhs keeping full precision (scale = global_scale + rhs.scale)
        let prod_scale = global_scale + rhs.scale;
        let prod = Self::from_parts(&q.unscaled * &rhs.unscaled, prod_scale);
        Ok(self.sub(&prod))
    }

    /// `a ^ b` where `b` is truncated to an integer per POSIX `bc`.
    pub fn pow(&self, exp: &Self, global_scale: usize, cancel: &AtomicBool) -> Result<Self> {
        let exp_int = exp.to_bigint_trunc();
        if exp_int.is_zero() {
            return Ok(Self::one());
        }

        let is_neg = exp_int.is_negative();
        let abs_exp_big = exp_int.abs();
        let abs_exp: usize = abs_exp_big
            .try_into()
            .map_err(|_| BcError::Math("exponent too large".to_string()))?;

        if self.is_zero() {
            if is_neg {
                return Err(BcError::DivisionByZero);
            }
            let target_scale = if is_neg {
                global_scale
            } else {
                let prod = self.scale.saturating_mul(abs_exp);
                prod.min(global_scale.max(self.scale))
            };
            return Ok(Self::zero_with_scale(target_scale));
        }

        // POSIX scale rules for a^b:
        // If b >= 0: target_scale = min(scale(a) * b, max(global_scale, scale(a)))
        // If b < 0:  target_scale = global_scale
        let work_scale = if is_neg {
            global_scale
        } else {
            let max_s = global_scale.max(self.scale);
            self.scale.saturating_mul(abs_exp).min(max_s)
        };

        // For negative exponents, compute positive power with sufficient precision then invert.
        let inner_scale = if is_neg {
            // Compute a^|b| accurately enough for 1 / a^|b| at global_scale.
            // POSIX specifies: compute a^|b| with scale = max(global_scale, scale(a))?
            // Actually POSIX says: for b < 0, scale of result is global_scale,
            // and intermediate multiplication uses scale = max(global_scale, scale(a)) or full scale.
            let full_s = self.scale.saturating_mul(abs_exp);
            // Keep enough digits for inversion
            full_s.min(global_scale.max(self.scale) + 4)
        } else {
            work_scale
        };

        // Binary exponentiation
        let mut base = self.clone();
        let mut acc = Self::one();
        let mut e = abs_exp;
        while e > 0 {
            if cancel.load(Ordering::Relaxed) {
                return Err(BcError::Interrupted);
            }
            if e & 1 == 1 {
                acc = acc.mul(&base, inner_scale);
            }
            e >>= 1;
            if e > 0 {
                base = base.mul(&base, inner_scale);
            }
        }

        if is_neg {
            Self::one().div(&acc, global_scale)
        } else {
            Ok(acc.rescale_trunc(work_scale))
        }
    }

    /// `sqrt(x)` with POSIX scale `max(global_scale, scale(x))`, truncated toward zero.
    pub fn sqrt(&self, global_scale: usize, cancel: &AtomicBool) -> Result<Self> {
        if self.is_negative() {
            return Err(BcError::Math("square root of negative number".to_string()));
        }
        let target_scale = global_scale.max(self.scale);
        if self.is_zero() {
            return Ok(Self::zero_with_scale(target_scale));
        }

        // We want floor(sqrt(self) * 10^target_scale)
        // = floor(sqrt(unscaled * 10^(2*target_scale - self.scale)))
        let shift = 2 * target_scale - self.scale;
        let radicand = &self.unscaled * pow10(shift);
        let root = bigint_isqrt(&radicand, cancel)?;
        Ok(Self::from_parts(root, target_scale))
    }
}

/// Exact integer square root `floor(sqrt(n))` via Newton's method with cancellation support.
fn bigint_isqrt(n: &BigInt, cancel: &AtomicBool) -> Result<BigInt> {
    if n.is_zero() {
        return Ok(BigInt::zero());
    }
    let bits = n.bits();
    let mut x = BigInt::from(1u8) << bits.div_ceil(2);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        let y: BigInt = (&x + n / &x) >> 1;
        if y >= x {
            return Ok(x);
        }
        x = y;
    }
}

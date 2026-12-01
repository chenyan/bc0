use crate::error::{BcError, Result};
use crate::number::{BcNum, pow10};
use num_bigint::BigInt;
use num_traits::Zero;
use std::sync::atomic::{AtomicBool, Ordering};

const GUARD: usize = 12;

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(BcError::Interrupted)
    } else {
        Ok(())
    }
}

/// Compute `atan(1/m)` scaled by `10^digits` as an exact `BigInt` via Taylor series.
fn atan_inv_scaled(m: u64, digits: usize, cancel: &AtomicBool) -> Result<BigInt> {
    let one = pow10(digits);
    let m_bi = BigInt::from(m);
    let m2 = BigInt::from(m * m);
    let mut term = &one / &m_bi;
    let mut sum = term.clone();
    let mut k: u64 = 1;
    while !term.is_zero() {
        check_cancel(cancel)?;
        term /= &m2;
        if term.is_zero() {
            break;
        }
        let contrib = &term / BigInt::from(2 * k + 1);
        if contrib.is_zero() {
            break;
        }
        if k % 2 == 1 {
            sum -= contrib;
        } else {
            sum += contrib;
        }
        k += 1;
    }
    Ok(sum)
}

/// High-precision `pi` at `scale` decimal digits using Machin's formula:
/// `pi = 16 * atan(1/5) - 4 * atan(1/239)`.
pub fn pi_at_scale(scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let a = atan_inv_scaled(5, work, cancel)?;
    let b = atan_inv_scaled(239, work, cancel)?;
    let pi_unscaled = a * 16u8 - b * 4u8;
    Ok(BcNum::from_parts(pi_unscaled, work).rescale_trunc(scale))
}

/// High-precision `e = exp(1)` at `scale` decimal digits.
pub fn euler_at_scale(scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    exp_at_scale(&BcNum::one(), scale, cancel)
}

/// High-precision `atan(x)` (POSIX `a(x)`).
pub fn atan_at_scale(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if x.is_zero() {
        return Ok(BcNum::zero_with_scale(scale));
    }
    if x.is_negative() {
        let pos = atan_at_scale(&x.neg(), scale, cancel)?;
        return Ok(pos.neg());
    }

    let work = scale + GUARD;
    let one = BcNum::one();

    // If x > 1: atan(x) = pi/2 - atan(1/x)
    let (mut t, invert) = if *x > one {
        (one.div(x, work)?, true)
    } else {
        (x.clone(), false)
    };

    // Argument reduction: atan(t) = 2 * atan(t / (1 + sqrt(1 + t^2))) until t < 0.2
    let threshold = BcNum::from_decimal_str("0.2")?;
    let mut reductions: u32 = 0;
    while t > threshold {
        check_cancel(cancel)?;
        let t2 = t.mul(&t, work);
        let denom = one.add(&one.add(&t2).sqrt(work, cancel)?);
        t = t.div(&denom, work)?;
        reductions += 1;
    }

    // Taylor series: sum_{k=0} (-1)^k * t^(2k+1) / (2k+1)
    let t2 = t.mul(&t, work);
    let mut power = t.rescale_trunc(work);
    let mut sum = power.clone();
    let mut k: u64 = 1;
    loop {
        check_cancel(cancel)?;
        power = power.mul(&t2, work);
        if power.is_zero() {
            break;
        }
        let term = power.div(&BcNum::from_u64(2 * k + 1), work)?;
        if term.is_zero() {
            break;
        }
        if k % 2 == 1 {
            sum = sum.sub(&term);
        } else {
            sum = sum.add(&term);
        }
        k += 1;
    }

    // Undo halving reductions: multiply by 2^reductions
    if reductions > 0 {
        let factor = BcNum::from_bigint(BigInt::from(1u8) << reductions);
        sum = sum.mul(&factor, work);
    }

    if invert {
        let half_pi = pi_at_scale(work, cancel)?.div(&BcNum::from_i64(2), work)?;
        sum = half_pi.sub(&sum);
    }

    Ok(sum.rescale_trunc(scale))
}

/// High-precision `exp(x)` (POSIX `e(x)`).
pub fn exp_at_scale(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if x.is_zero() {
        return Ok(BcNum::one().rescale_trunc(scale));
    }

    let neg = x.is_negative();
    let abs_x = x.abs();

    // Estimate extra guard digits for large positive exponents
    let int_part = abs_x.to_bigint_trunc();
    let extra = if int_part > BigInt::from(1_000_000u64) {
        return Err(BcError::Math("exp argument overflow".to_string()));
    } else {
        let approx = abs_x.to_f64_approx().unwrap_or(0.0);
        // exp(x) has roughly x / ln(10) integer digits
        ((approx / std::f64::consts::LN_10).ceil().max(0.0) as usize).min(2000)
    };

    // Choose halving count k so that |x| / 2^k <= 0.25
    let mut k: u32 = 0;
    let threshold = BcNum::from_decimal_str("0.25")?;
    let mut work = scale + GUARD + extra;
    let mut reduced = abs_x.clone();
    let two = BcNum::from_i64(2);
    while reduced > threshold {
        check_cancel(cancel)?;
        k += 1;
        work += 1;
        reduced = reduced.div(&two, work)?;
    }

    // Taylor series: sum_{n=0} reduced^n / n!
    let mut sum = BcNum::one().rescale_trunc(work);
    let mut term = BcNum::one().rescale_trunc(work);
    let mut n: u64 = 1;
    loop {
        check_cancel(cancel)?;
        term = term.mul(&reduced, work).div(&BcNum::from_u64(n), work)?;
        if term.is_zero() {
            break;
        }
        sum = sum.add(&term);
        n += 1;
    }

    // Square k times
    for _ in 0..k {
        check_cancel(cancel)?;
        sum = sum.mul(&sum, work);
    }

    let res = if neg {
        BcNum::one().div(&sum, scale + 4)?
    } else {
        sum
    };
    Ok(res.rescale_trunc(scale))
}

/// High-precision `ln(x)` (POSIX `l(x)`).
pub fn ln_at_scale(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if !x.is_positive() {
        return Err(BcError::Math(
            "logarithm of non-positive number".to_string(),
        ));
    }
    if *x == BcNum::one() {
        return Ok(BcNum::zero_with_scale(scale));
    }

    let work = scale + GUARD + 4;
    let two = BcNum::from_i64(2);
    let half = BcNum::from_decimal_str("0.5")?;

    // First scale x by powers of 2 into [0.5, 2]
    let mut v = x.clone();
    let mut pow2_exp: i64 = 0;
    while v > two {
        check_cancel(cancel)?;
        v = v.div(&two, work)?;
        pow2_exp += 1;
    }
    while v < half {
        check_cancel(cancel)?;
        v = v.mul(&two, work);
        pow2_exp -= 1;
    }

    // Now take square roots until |v - 1| <= 0.15 for fast artanh convergence
    let ln_v = ln_near_one(&v, work, cancel)?;
    let total = if pow2_exp != 0 {
        let ln2 = ln_near_one(&two, work, cancel)?;
        ln_v.add(&ln2.mul(&BcNum::from_i64(pow2_exp), work))
    } else {
        ln_v
    };

    Ok(total.rescale_trunc(scale))
}

fn ln_near_one(x: &BcNum, work: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let one = BcNum::one();
    let threshold = BcNum::from_decimal_str("0.15")?;
    let mut v = x.clone();
    let mut sqrts: u32 = 0;
    while v.sub(&one).abs() > threshold {
        check_cancel(cancel)?;
        v = v.sqrt(work + 4, cancel)?;
        sqrts += 1;
    }

    // y = (v - 1) / (v + 1); ln(v) = 2 * (y + y^3/3 + y^5/5 + ...)
    let y = v.sub(&one).div(&v.add(&one), work)?;
    let y2 = y.mul(&y, work);
    let mut power = y.clone();
    let mut sum = power.clone();
    let mut k: u64 = 1;
    loop {
        check_cancel(cancel)?;
        power = power.mul(&y2, work);
        if power.is_zero() {
            break;
        }
        let term = power.div(&BcNum::from_u64(2 * k + 1), work)?;
        if term.is_zero() {
            break;
        }
        sum = sum.add(&term);
        k += 1;
    }

    // Multiply by 2^(sqrts + 1)
    let factor = BcNum::from_bigint(BigInt::from(1u8) << (sqrts + 1));
    Ok(sum.mul(&factor, work))
}

/// Real power `x^y` for arbitrary real `y` (handles integer `y` directly for negative bases).
pub fn pow_real(x: &BcNum, y: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    // If y is an exact integer, use exact integer pow
    let y_trunc = y.to_bigint_trunc();
    if *y == BcNum::from_bigint(y_trunc) {
        return x.pow(y, scale, cancel);
    }
    if x.is_zero() {
        if y.is_positive() {
            return Ok(BcNum::zero_with_scale(scale));
        }
        return Err(BcError::Math("0 raised to non-positive power".to_string()));
    }
    if x.is_negative() {
        return Err(BcError::Math(
            "negative base raised to non-integer power".to_string(),
        ));
    }
    let work = scale + GUARD;
    let lnx = ln_at_scale(x, work, cancel)?;
    let prod = y.mul(&lnx, work);
    exp_at_scale(&prod, scale, cancel)
}

/// Reduce angle `x` into `[-pi, pi]` with high precision.
fn reduce_angle(x: &BcNum, work: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let int_digits = x
        .to_bigint_trunc()
        .magnitude()
        .to_str_radix(10)
        .len();
    let pi_work = work + int_digits + 4;
    let pi = pi_at_scale(pi_work, cancel)?;
    let two_pi = pi.mul(&BcNum::from_i64(2), pi_work);

    // k = trunc(x / (2*pi))
    let k = x.div(&two_pi, 0)?;
    let mut r = x.sub(&k.mul(&two_pi, pi_work));
    if r > pi {
        r = r.sub(&two_pi);
    } else if r < pi.neg() {
        r = r.add(&two_pi);
    }
    Ok(r.rescale_trunc(work))
}

/// High-precision `sin(x)` (POSIX `s(x)`).
pub fn sin_at_scale(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if x.is_zero() {
        return Ok(BcNum::zero_with_scale(scale));
    }
    let work = scale + GUARD;
    let mut r = reduce_angle(x, work, cancel)?;
    let pi = pi_at_scale(work, cancel)?;
    let half_pi = pi.div(&BcNum::from_i64(2), work)?;

    // Fold into [-pi/2, pi/2] using sin(pi - r) = sin(r)
    if r > half_pi {
        r = pi.sub(&r);
    } else if r < half_pi.neg() {
        r = pi.neg().sub(&r);
    }

    // Taylor series: sum_{k=0} (-1)^k * r^(2k+1) / (2k+1)!
    let r2 = r.mul(&r, work);
    let mut term = r.clone();
    let mut sum = term.clone();
    let mut k: u64 = 1;
    loop {
        check_cancel(cancel)?;
        let denom = BcNum::from_u64((2 * k) * (2 * k + 1));
        term = term.mul(&r2, work).div(&denom, work)?;
        if term.is_zero() {
            break;
        }
        if k % 2 == 1 {
            sum = sum.sub(&term);
        } else {
            sum = sum.add(&term);
        }
        k += 1;
    }

    Ok(sum.rescale_trunc(scale))
}

/// High-precision `cos(x)` (POSIX `c(x)`).
pub fn cos_at_scale(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if x.is_zero() {
        return Ok(BcNum::one().rescale_trunc(scale));
    }
    let work = scale + GUARD;
    let mut r = reduce_angle(x, work, cancel)?;
    let pi = pi_at_scale(work, cancel)?;
    let half_pi = pi.div(&BcNum::from_i64(2), work)?;

    let mut negate = false;
    if r > half_pi {
        r = pi.sub(&r);
        negate = true;
    } else if r < half_pi.neg() {
        r = pi.neg().sub(&r);
        negate = true;
    }

    // Taylor series: sum_{k=0} (-1)^k * r^(2k) / (2k)!
    let r2 = r.mul(&r, work);
    let mut term = BcNum::one().rescale_trunc(work);
    let mut sum = term.clone();
    let mut k: u64 = 1;
    loop {
        check_cancel(cancel)?;
        let denom = BcNum::from_u64((2 * k - 1) * (2 * k));
        term = term.mul(&r2, work).div(&denom, work)?;
        if term.is_zero() {
            break;
        }
        if k % 2 == 1 {
            sum = sum.sub(&term);
        } else {
            sum = sum.add(&term);
        }
        k += 1;
    }

    if negate {
        sum = sum.neg();
    }
    Ok(sum.rescale_trunc(scale))
}

/// High-precision Bessel function of the first kind `J_n(x)` (POSIX `j(n, x)`).
pub fn bessel_j_at_scale(n_num: &BcNum, x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let n_signed = n_num
        .to_i64_trunc()
        .ok_or_else(|| BcError::Math("Bessel order n out of range".to_string()))?;
    let neg_order = n_signed < 0;
    let n = n_signed.unsigned_abs();

    if x.is_zero() {
        return Ok(if n == 0 {
            BcNum::one().rescale_trunc(scale)
        } else {
            BcNum::zero_with_scale(scale)
        });
    }

    // Add extra guard digits to absorb alternating series cancellation for moderate/large |x|
    let approx_x = x.abs().to_f64_approx().unwrap_or(0.0);
    let extra = (approx_x * 0.9).ceil() as usize;
    let work = scale + GUARD + extra.min(500);

    let half_x = x.div(&BcNum::from_i64(2), work)?;
    let half_x_sq = half_x.mul(&half_x, work);

    // Initial term: (x/2)^n / n!
    let mut term = BcNum::one().rescale_trunc(work);
    for i in 1..=n {
        check_cancel(cancel)?;
        term = term.mul(&half_x, work).div(&BcNum::from_u64(i), work)?;
    }

    let mut sum = term.clone();
    let mut k: u64 = 1;
    loop {
        check_cancel(cancel)?;
        let denom = BcNum::from_u64(k).mul(&BcNum::from_u64(n + k), 0);
        term = term.mul(&half_x_sq, work).div(&denom, work)?;
        if term.is_zero() {
            break;
        }
        if k % 2 == 1 {
            sum = sum.sub(&term);
        } else {
            sum = sum.add(&term);
        }
        k += 1;
    }

    if neg_order && n % 2 == 1 {
        sum = sum.neg();
    }
    Ok(sum.rescale_trunc(scale))
}

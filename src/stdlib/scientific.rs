use crate::error::{BcError, Result};
use crate::number::BcNum;
use crate::stdlib::posix::{
    atan_at_scale, cos_at_scale, exp_at_scale, ln_at_scale, pi_at_scale, pow_real, sin_at_scale,
};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::Signed;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

const GUARD: usize = 10;

pub fn tan(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let s = sin_at_scale(x, work, cancel)?;
    let c = cos_at_scale(x, work, cancel)?;
    if c.is_zero() {
        return Err(BcError::Math("tan undefined (cos(x) == 0)".to_string()));
    }
    s.div(&c, scale)
}

pub fn asin(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let one = BcNum::one();
    if x.abs() > one {
        return Err(BcError::Math("asin domain error: |x| > 1".to_string()));
    }
    let work = scale + GUARD;
    if *x == one {
        return Ok(pi_at_scale(work, cancel)?
            .div(&BcNum::from_i64(2), work)?
            .rescale_trunc(scale));
    }
    if *x == one.neg() {
        return Ok(pi_at_scale(work, cancel)?
            .div(&BcNum::from_i64(2), work)?
            .neg()
            .rescale_trunc(scale));
    }
    // asin(x) = atan(x / sqrt(1 - x^2))
    let denom = one.sub(&x.mul(x, work)).sqrt(work, cancel)?;
    let ratio = x.div(&denom, work)?;
    atan_at_scale(&ratio, scale, cancel)
}

pub fn acos(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let one = BcNum::one();
    if x.abs() > one {
        return Err(BcError::Math("acos domain error: |x| > 1".to_string()));
    }
    let work = scale + GUARD;
    let half_pi = pi_at_scale(work, cancel)?.div(&BcNum::from_i64(2), work)?;
    let a = asin(x, work, cancel)?;
    Ok(half_pi.sub(&a).rescale_trunc(scale))
}

pub fn atan2(y: &BcNum, x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let pi = pi_at_scale(work, cancel)?;
    let half_pi = pi.div(&BcNum::from_i64(2), work)?;
    if x.is_positive() {
        let ratio = y.div(x, work)?;
        return atan_at_scale(&ratio, scale, cancel);
    }
    if x.is_negative() {
        let ratio = y.div(x, work)?;
        let a = atan_at_scale(&ratio, work, cancel)?;
        let res = if !y.is_negative() {
            a.add(&pi)
        } else {
            a.sub(&pi)
        };
        return Ok(res.rescale_trunc(scale));
    }
    // x == 0
    if y.is_positive() {
        Ok(half_pi.rescale_trunc(scale))
    } else if y.is_negative() {
        Ok(half_pi.neg().rescale_trunc(scale))
    } else {
        Ok(BcNum::zero_with_scale(scale))
    }
}

pub fn deg(rad: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let pi = pi_at_scale(work, cancel)?;
    rad.mul(&BcNum::from_i64(180), work).div(&pi, scale)
}

pub fn rad(deg: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let pi = pi_at_scale(work, cancel)?;
    deg.mul(&pi, work).div(&BcNum::from_i64(180), scale)
}

pub fn sinh(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let ex = exp_at_scale(x, work, cancel)?;
    let emx = BcNum::one().div(&ex, work)?;
    ex.sub(&emx).div(&BcNum::from_i64(2), scale)
}

pub fn cosh(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let ex = exp_at_scale(x, work, cancel)?;
    let emx = BcNum::one().div(&ex, work)?;
    ex.add(&emx).div(&BcNum::from_i64(2), scale)
}

pub fn tanh(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let e2x = exp_at_scale(&x.mul(&BcNum::from_i64(2), work), work, cancel)?;
    let one = BcNum::one();
    e2x.sub(&one).div(&e2x.add(&one), scale)
}

pub fn log10(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let lnx = ln_at_scale(x, work, cancel)?;
    let ln10 = ln_at_scale(&BcNum::from_i64(10), work, cancel)?;
    lnx.div(&ln10, scale)
}

pub fn log2(x: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    let work = scale + GUARD;
    let lnx = ln_at_scale(x, work, cancel)?;
    let ln2 = ln_at_scale(&BcNum::from_i64(2), work, cancel)?;
    lnx.div(&ln2, scale)
}

pub fn log_base(x: &BcNum, base: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if !base.is_positive() || *base == BcNum::one() {
        return Err(BcError::Math(
            "log base must be positive and not equal to 1".to_string(),
        ));
    }
    let work = scale + GUARD;
    let lnx = ln_at_scale(x, work, cancel)?;
    let lnb = ln_at_scale(base, work, cancel)?;
    lnx.div(&lnb, scale)
}

pub fn pow(x: &BcNum, y: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    pow_real(x, y, scale, cancel)
}

pub fn round(x: &BcNum, digits: Option<&BcNum>) -> Result<BcNum> {
    let d = match digits {
        Some(n) => {
            if n.is_negative() {
                return Err(BcError::Math("round digits must be non-negative".to_string()));
            }
            n.to_usize_trunc()
                .ok_or_else(|| BcError::Math("round digits out of range".to_string()))?
        }
        None => 0,
    };
    Ok(x.round_half_away(d))
}

pub fn sign(x: &BcNum) -> BcNum {
    if x.is_positive() {
        BcNum::one()
    } else if x.is_negative() {
        BcNum::from_i64(-1)
    } else {
        BcNum::zero()
    }
}

pub fn gcd(a: &BcNum, b: &BcNum) -> BcNum {
    let ia = a.to_bigint_trunc().abs();
    let ib = b.to_bigint_trunc().abs();
    BcNum::from_bigint(ia.gcd(&ib))
}

pub fn lcm(a: &BcNum, b: &BcNum) -> BcNum {
    let ia = a.to_bigint_trunc().abs();
    let ib = b.to_bigint_trunc().abs();
    BcNum::from_bigint(ia.lcm(&ib))
}

pub fn fact(n: &BcNum, cancel: &AtomicBool) -> Result<BcNum> {
    if n.is_negative() {
        return Err(BcError::Math(
            "factorial of negative number is undefined".to_string(),
        ));
    }
    let k = n
        .to_u32_trunc()
        .ok_or_else(|| BcError::Math("factorial argument too large".to_string()))?;
    let mut acc = BigInt::from(1u8);
    for i in 2..=k {
        if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        acc *= i;
    }
    Ok(BcNum::from_bigint(acc))
}

pub fn comb(n: &BcNum, k: &BcNum, cancel: &AtomicBool) -> Result<BcNum> {
    if n.is_negative() || k.is_negative() {
        return Err(BcError::Math(
            "comb arguments must be non-negative integers".to_string(),
        ));
    }
    let nv = n
        .to_u32_trunc()
        .ok_or_else(|| BcError::Math("comb argument n too large".to_string()))?;
    let kv = k
        .to_u32_trunc()
        .ok_or_else(|| BcError::Math("comb argument k too large".to_string()))?;
    if kv > nv {
        return Ok(BcNum::zero());
    }
    let r = kv.min(nv - kv);
    let mut acc = BigInt::from(1u8);
    for i in 1..=r {
        if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        acc = (acc * (nv - r + i)) / i;
    }
    Ok(BcNum::from_bigint(acc))
}

pub fn perm(n: &BcNum, k: &BcNum, cancel: &AtomicBool) -> Result<BcNum> {
    if n.is_negative() || k.is_negative() {
        return Err(BcError::Math(
            "perm arguments must be non-negative integers".to_string(),
        ));
    }
    let nv = n
        .to_u32_trunc()
        .ok_or_else(|| BcError::Math("perm argument n too large".to_string()))?;
    let kv = k
        .to_u32_trunc()
        .ok_or_else(|| BcError::Math("perm argument k too large".to_string()))?;
    if kv > nv {
        return Ok(BcNum::zero());
    }
    let mut acc = BigInt::from(1u8);
    for i in 0..kv {
        if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        acc *= nv - i;
    }
    Ok(BcNum::from_bigint(acc))
}

// ---- Array Statistics ----

fn collect_array_slice(arr: &BTreeMap<usize, BcNum>, n_num: &BcNum) -> Result<Vec<BcNum>> {
    if n_num.is_negative() {
        return Err(BcError::Math("array length must be non-negative".to_string()));
    }
    let n = n_num
        .to_usize_trunc()
        .ok_or_else(|| BcError::Math("array length out of range".to_string()))?;
    if n == 0 {
        return Err(BcError::Math("array length must be > 0".to_string()));
    }
    let mut vals = Vec::with_capacity(n);
    for i in 0..n {
        vals.push(arr.get(&i).cloned().unwrap_or_else(BcNum::zero));
    }
    Ok(vals)
}

pub fn stat_sum(arr: &BTreeMap<usize, BcNum>, n: &BcNum) -> Result<BcNum> {
    let vals = collect_array_slice(arr, n)?;
    let mut total = BcNum::zero();
    for v in &vals {
        total = total.add(v);
    }
    Ok(total)
}

pub fn stat_mean(arr: &BTreeMap<usize, BcNum>, n: &BcNum, scale: usize) -> Result<BcNum> {
    let vals = collect_array_slice(arr, n)?;
    let count = vals.len();
    let mut total = BcNum::zero();
    for v in &vals {
        total = total.add(v);
    }
    total.div(&BcNum::from_usize(count), scale)
}

pub fn stat_median(arr: &BTreeMap<usize, BcNum>, n: &BcNum, scale: usize) -> Result<BcNum> {
    let mut vals = collect_array_slice(arr, n)?;
    vals.sort();
    let len = vals.len();
    if len % 2 == 1 {
        Ok(vals[len / 2].clone())
    } else {
        vals[len / 2 - 1]
            .add(&vals[len / 2])
            .div(&BcNum::from_i64(2), scale)
    }
}

pub fn stat_variance(
    arr: &BTreeMap<usize, BcNum>,
    n: &BcNum,
    sample: bool,
    scale: usize,
) -> Result<BcNum> {
    let vals = collect_array_slice(arr, n)?;
    let count = vals.len();
    if sample && count < 2 {
        return Err(BcError::Math(
            "sample variance requires at least 2 elements".to_string(),
        ));
    }
    let work = scale + GUARD;
    let mut total = BcNum::zero();
    for v in &vals {
        total = total.add(v);
    }
    let mean = total.div(&BcNum::from_usize(count), work)?;
    let mut sq_sum = BcNum::zero();
    for v in &vals {
        let diff = v.sub(&mean);
        sq_sum = sq_sum.add(&diff.mul(&diff, work));
    }
    let denom = if sample { count - 1 } else { count };
    sq_sum.div(&BcNum::from_usize(denom), scale)
}

pub fn stat_stdev(
    arr: &BTreeMap<usize, BcNum>,
    n: &BcNum,
    sample: bool,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let v = stat_variance(arr, n, sample, work)?;
    Ok(v.sqrt(work, cancel)?.rescale_trunc(scale))
}

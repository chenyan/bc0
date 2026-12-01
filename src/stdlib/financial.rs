use crate::error::{BcError, Result};
use crate::number::BcNum;
use crate::stdlib::posix::{ln_at_scale, pow_real};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

const GUARD: usize = 12;

fn pay_type_factor(rate: &BcNum, pay_type: Option<&BcNum>, work: usize) -> BcNum {
    let is_begin = pay_type.is_some_and(|t| !t.is_zero());
    if is_begin {
        BcNum::one().add(rate).rescale_trunc(work)
    } else {
        BcNum::one()
    }
}

/// Future Value: `fv(rate, nper, pmt [, pv, type])`
/// Solves `pv*(1+r)^n + pmt*(1+r*t)*((1+r)^n - 1)/r + fv = 0`.
pub fn fv(
    rate: &BcNum,
    nper: &BcNum,
    pmt: &BcNum,
    pv: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let pv_v = pv.cloned().unwrap_or_else(BcNum::zero);

    if rate.is_zero() {
        let res = pv_v.add(&pmt.mul(nper, work)).neg();
        return Ok(res.rescale_trunc(scale));
    }

    let one = BcNum::one();
    let compound = pow_real(&one.add(rate), nper, work, cancel)?;
    let tf = pay_type_factor(rate, pay_type, work);
    let annuity = pmt
        .mul(&tf, work)
        .mul(&compound.sub(&one), work)
        .div(rate, work)?;
    let res = pv_v.mul(&compound, work).add(&annuity).neg();
    Ok(res.rescale_trunc(scale))
}

/// Present Value: `pv(rate, nper, pmt [, fv, type])`
pub fn pv(
    rate: &BcNum,
    nper: &BcNum,
    pmt: &BcNum,
    fv: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let fv_v = fv.cloned().unwrap_or_else(BcNum::zero);

    if rate.is_zero() {
        let res = fv_v.add(&pmt.mul(nper, work)).neg();
        return Ok(res.rescale_trunc(scale));
    }

    let one = BcNum::one();
    let compound = pow_real(&one.add(rate), nper, work, cancel)?;
    let tf = pay_type_factor(rate, pay_type, work);
    let annuity = pmt
        .mul(&tf, work)
        .mul(&compound.sub(&one), work)
        .div(rate, work)?;
    let res = fv_v.add(&annuity).div(&compound, work)?.neg();
    Ok(res.rescale_trunc(scale))
}

/// Periodic Payment: `pmt(rate, nper, pv [, fv, type])`
pub fn pmt(
    rate: &BcNum,
    nper: &BcNum,
    pv: &BcNum,
    fv: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    if nper.is_zero() {
        return Err(BcError::Math("pmt: nper cannot be zero".to_string()));
    }
    let work = scale + GUARD;
    let fv_v = fv.cloned().unwrap_or_else(BcNum::zero);

    if rate.is_zero() {
        let res = pv.add(&fv_v).div(nper, work)?.neg();
        return Ok(res.rescale_trunc(scale));
    }

    let one = BcNum::one();
    let compound = pow_real(&one.add(rate), nper, work, cancel)?;
    let tf = pay_type_factor(rate, pay_type, work);
    let numer = pv.mul(&compound, work).add(&fv_v).mul(rate, work);
    let denom = tf.mul(&compound.sub(&one), work);
    let res = numer.div(&denom, work)?.neg();
    Ok(res.rescale_trunc(scale))
}

/// Number of Periods: `nper(rate, pmt, pv [, fv, type])`
pub fn nper(
    rate: &BcNum,
    pmt: &BcNum,
    pv: &BcNum,
    fv: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let fv_v = fv.cloned().unwrap_or_else(BcNum::zero);

    if rate.is_zero() {
        if pmt.is_zero() {
            return Err(BcError::Math(
                "nper: rate and pmt cannot both be zero".to_string(),
            ));
        }
        return Ok(pv.add(&fv_v).div(pmt, work)?.neg().rescale_trunc(scale));
    }

    let one = BcNum::one();
    let tf = pay_type_factor(rate, pay_type, work);
    let z = pmt.mul(&tf, work).div(rate, work)?;
    let num = z.sub(&fv_v);
    let den = pv.add(&z);
    let ratio = num.div(&den, work)?;
    if !ratio.is_positive() {
        return Err(BcError::Math(
            "nper: no real solution for given cash flows".to_string(),
        ));
    }
    let ln_num = ln_at_scale(&ratio, work, cancel)?;
    let ln_den = ln_at_scale(&one.add(rate), work, cancel)?;
    Ok(ln_num.div(&ln_den, work)?.rescale_trunc(scale))
}

/// Interest Rate per Period: `rate(nper, pmt, pv [, fv, type, guess])`
/// Uses Newton-Raphson iteration on the TVM equation.
#[allow(clippy::too_many_arguments)]
pub fn rate(
    nper: &BcNum,
    pmt: &BcNum,
    pv: &BcNum,
    fv: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    guess: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let fv_v = fv.cloned().unwrap_or_else(BcNum::zero);
    let one = BcNum::one();
    let t_val = if pay_type.is_some_and(|t| !t.is_zero()) {
        BcNum::one()
    } else {
        BcNum::zero()
    };

    let mut r = guess
        .cloned()
        .unwrap_or_else(|| BcNum::from_decimal_str("0.1").unwrap());
    let tol = BcNum::from_parts(1.into(), scale + 4);
    let min_r = BcNum::from_decimal_str("-0.999999").unwrap();

    for _ in 0..200 {
        if cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        let (f, df) = if r.abs() < BcNum::from_decimal_str("0.000000001").unwrap() {
            // Limit as r -> 0
            let f0 = pv.add(&pmt.mul(nper, work)).add(&fv_v);
            let n_minus_1 = nper.sub(&one);
            let half = BcNum::from_decimal_str("0.5").unwrap();
            let df0 = pv.mul(nper, work).add(
                &pmt.mul(nper, work)
                    .mul(&n_minus_1.mul(&half, work).add(&t_val), work),
            );
            (f0, df0)
        } else {
            let one_p_r = one.add(&r);
            let y = pow_real(&one_p_r, nper, work, cancel)?;
            let y_m1 = y.sub(&one);
            let tf = one.add(&r.mul(&t_val, work));
            let f = pv
                .mul(&y, work)
                .add(&pmt.mul(&tf, work).mul(&y_m1, work).div(&r, work)?)
                .add(&fv_v);

            // Analytic derivative df/dr
            let dy = nper.mul(&y, work).div(&one_p_r, work)?;
            let d_pv = pv.mul(&dy, work);
            // d/dr [ pmt * (1 + r*t) * (y - 1) / r ]
            // = pmt * [ (t*(y - 1) + (1 + r*t)*dy) * r - (1 + r*t)*(y - 1) ] / r^2
            let term1 = t_val.mul(&y_m1, work).add(&tf.mul(&dy, work)).mul(&r, work);
            let term2 = tf.mul(&y_m1, work);
            let d_pmt = pmt
                .mul(&term1.sub(&term2), work)
                .div(&r.mul(&r, work), work)?;
            (f, d_pv.add(&d_pmt))
        };

        if df.is_zero() {
            return Err(BcError::Math("rate: derivative vanished".to_string()));
        }
        let step = f.div(&df, work)?;
        let next_r = r.sub(&step);
        let next_r = if next_r <= min_r {
            min_r.clone()
        } else {
            next_r
        };
        if step.abs() <= tol {
            return Ok(next_r.rescale_trunc(scale));
        }
        r = next_r;
    }

    Err(BcError::Math(
        "rate: failed to converge within 200 iterations".to_string(),
    ))
}

/// Interest portion of payment for period `per` (1-based): `ipmt(rate, per, nper, pv [, fv, type])`
#[allow(clippy::too_many_arguments)]
pub fn ipmt(
    rate: &BcNum,
    per: &BcNum,
    nper: &BcNum,
    pv: &BcNum,
    fv_opt: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let one = BcNum::one();
    if *per < one || per > nper {
        return Err(BcError::Math(
            "ipmt: per must be between 1 and nper".to_string(),
        ));
    }
    let work = scale + GUARD;
    let is_begin = pay_type.is_some_and(|t| !t.is_zero());
    if is_begin && *per == one {
        return Ok(BcNum::zero_with_scale(scale));
    }
    let payment = pmt(rate, nper, pv, fv_opt, pay_type, work, cancel)?;
    let prev_per = if is_begin {
        per.sub(&BcNum::from_i64(2))
    } else {
        per.sub(&one)
    };
    let bal = fv(rate, &prev_per, &payment, Some(pv), pay_type, work, cancel)?;
    let interest = if is_begin {
        // Beginning of period payment reduces principal before interest accrues
        bal.add(&payment).mul(rate, work)
    } else {
        bal.mul(rate, work)
    };
    Ok(interest.rescale_trunc(scale))
}

/// Principal portion of payment for period `per` (1-based): `ppmt(rate, per, nper, pv [, fv, type])`
#[allow(clippy::too_many_arguments)]
pub fn ppmt(
    rate: &BcNum,
    per: &BcNum,
    nper: &BcNum,
    pv: &BcNum,
    fv_opt: Option<&BcNum>,
    pay_type: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let work = scale + GUARD;
    let total = pmt(rate, nper, pv, fv_opt, pay_type, work, cancel)?;
    let interest = ipmt(rate, per, nper, pv, fv_opt, pay_type, work, cancel)?;
    Ok(total.sub(&interest).rescale_trunc(scale))
}

/// Net Present Value: `npv(rate, cf[], n)` = sum_{t=0}^{n-1} cf[t] / (1 + rate)^t.
pub fn npv(
    rate: &BcNum,
    cf: &BTreeMap<usize, BcNum>,
    n_num: &BcNum,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    if n_num.is_negative() {
        return Err(BcError::Math("npv: n must be non-negative".to_string()));
    }
    let n = n_num
        .to_usize_trunc()
        .ok_or_else(|| BcError::Math("npv: n out of range".to_string()))?;
    let work = scale + GUARD;
    let one_p_r = BcNum::one().add(rate);
    if one_p_r.is_zero() {
        return Err(BcError::DivisionByZero);
    }

    let mut total = BcNum::zero();
    let mut discount = BcNum::one().rescale_trunc(work);
    for t in 0..n {
        if cancel.load(Ordering::Relaxed) {
            return Err(BcError::Interrupted);
        }
        let c = cf.get(&t).cloned().unwrap_or_else(BcNum::zero);
        total = total.add(&c.div(&discount, work)?);
        discount = discount.mul(&one_p_r, work);
    }
    Ok(total.rescale_trunc(scale))
}

/// Internal Rate of Return: `irr(cf[], n [, guess])`
/// Solves `sum_{t=0}^{n-1} cf[t] / (1 + r)^t = 0`.
pub fn irr(
    cf: &BTreeMap<usize, BcNum>,
    n_num: &BcNum,
    guess: Option<&BcNum>,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let n = n_num
        .to_usize_trunc()
        .ok_or_else(|| BcError::Math("irr: n out of range".to_string()))?;
    if n < 2 {
        return Err(BcError::Math(
            "irr: requires at least 2 cash flows".to_string(),
        ));
    }
    let flows: Vec<BcNum> = (0..n)
        .map(|i| cf.get(&i).cloned().unwrap_or_else(BcNum::zero))
        .collect();
    let has_pos = flows.iter().any(|x| x.is_positive());
    let has_neg = flows.iter().any(|x| x.is_negative());
    if !has_pos || !has_neg {
        return Err(BcError::Math(
            "irr: cash flows must contain at least one positive and one negative value".to_string(),
        ));
    }

    let work = scale + GUARD;
    let one = BcNum::one();
    let tol = BcNum::from_parts(1.into(), scale + 4);
    let min_r = BcNum::from_decimal_str("-0.999999").unwrap();

    let eval_f_df = |r: &BcNum| -> Result<(BcNum, BcNum)> {
        let base = one.add(r);
        let mut f = BcNum::zero();
        let mut df = BcNum::zero();
        let mut pow_b = one.rescale_trunc(work);
        for (t, c) in flows.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(BcError::Interrupted);
            }
            let term = c.div(&pow_b, work)?;
            f = f.add(&term);
            if t > 0 {
                let dterm = term.mul(&BcNum::from_usize(t), work).div(&base, work)?;
                df = df.sub(&dterm);
            }
            pow_b = pow_b.mul(&base, work);
        }
        Ok((f, df))
    };

    let mut r = guess
        .cloned()
        .unwrap_or_else(|| BcNum::from_decimal_str("0.1").unwrap());

    for _ in 0..200 {
        let (f, df) = eval_f_df(&r)?;
        if f.abs() <= tol {
            return Ok(r.rescale_trunc(scale));
        }
        if df.is_zero() {
            break;
        }
        let step = f.div(&df, work)?;
        let next = r.sub(&step);
        if next <= min_r {
            break;
        }
        if step.abs() <= tol {
            return Ok(next.rescale_trunc(scale));
        }
        r = next;
    }

    // Bisection fallback across [-0.99, 10.0]
    let mut lo = BcNum::from_decimal_str("-0.99").unwrap();
    let mut hi = BcNum::from_i64(10);
    let (mut f_lo, _) = eval_f_df(&lo)?;
    let (f_hi, _) = eval_f_df(&hi)?;
    if f_lo.is_positive() == f_hi.is_positive() {
        return Err(BcError::Math("irr: failed to converge".to_string()));
    }
    let two = BcNum::from_i64(2);
    for _ in 0..300 {
        let mid = lo.add(&hi).div(&two, work)?;
        let (f_mid, _) = eval_f_df(&mid)?;
        if f_mid.abs() <= tol || hi.sub(&lo).abs() <= tol {
            return Ok(mid.rescale_trunc(scale));
        }
        if f_mid.is_positive() == f_lo.is_positive() {
            lo = mid;
            f_lo = f_mid;
        } else {
            hi = mid;
        }
    }
    Err(BcError::Math("irr: failed to converge".to_string()))
}

/// Compound Annual Growth Rate: `cagr(begin, end, periods) = (end / begin)^(1 / periods) - 1`
pub fn cagr(
    begin: &BcNum,
    end: &BcNum,
    periods: &BcNum,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    if !begin.is_positive() || !end.is_positive() || !periods.is_positive() {
        return Err(BcError::Math(
            "cagr: begin, end, and periods must be positive".to_string(),
        ));
    }
    let work = scale + GUARD;
    let ratio = end.div(begin, work)?;
    let exp = BcNum::one().div(periods, work)?;
    let res = pow_real(&ratio, &exp, work, cancel)?.sub(&BcNum::one());
    Ok(res.rescale_trunc(scale))
}

/// Return on Investment: `roi(gain, cost) = (gain - cost) / cost`
pub fn roi(gain: &BcNum, cost: &BcNum, scale: usize) -> Result<BcNum> {
    if cost.is_zero() {
        return Err(BcError::DivisionByZero);
    }
    gain.sub(cost).div(cost, scale)
}

/// Compound interest final amount: `compound(principal, rate, n, t) = P * (1 + r/n)^(n*t)`
pub fn compound(
    principal: &BcNum,
    rate: &BcNum,
    n: &BcNum,
    t: &BcNum,
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    if !n.is_positive() {
        return Err(BcError::Math(
            "compound: compounding frequency n must be positive".to_string(),
        ));
    }
    let work = scale + GUARD;
    let base = BcNum::one().add(&rate.div(n, work)?);
    let exp = n.mul(t, work);
    let factor = pow_real(&base, &exp, work, cancel)?;
    Ok(principal.mul(&factor, work).rescale_trunc(scale))
}

/// Effective Annual Rate: `ear(nominal_rate, n) = (1 + r/n)^n - 1`
pub fn ear(nominal_rate: &BcNum, n: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if !n.is_positive() {
        return Err(BcError::Math("ear: compounding periods n must be positive".to_string()));
    }
    let work = scale + GUARD;
    let base = BcNum::one().add(&nominal_rate.div(n, work)?);
    let res = pow_real(&base, n, work, cancel)?.sub(&BcNum::one());
    Ok(res.rescale_trunc(scale))
}

/// Nominal Annual Percentage Rate from EAR: `apr(ear_rate, n) = n * ((1 + ear)^(1/n) - 1)`
pub fn apr(ear_rate: &BcNum, n: &BcNum, scale: usize, cancel: &AtomicBool) -> Result<BcNum> {
    if !n.is_positive() {
        return Err(BcError::Math("apr: compounding periods n must be positive".to_string()));
    }
    let work = scale + GUARD;
    let base = BcNum::one().add(ear_rate);
    let inv_n = BcNum::one().div(n, work)?;
    let res = n.mul(&pow_real(&base, &inv_n, work, cancel)?.sub(&BcNum::one()), work);
    Ok(res.rescale_trunc(scale))
}

/// Straight-Line Depreciation: `sln(cost, salvage, life)`
pub fn sln(cost: &BcNum, salvage: &BcNum, life: &BcNum, scale: usize) -> Result<BcNum> {
    if !life.is_positive() {
        return Err(BcError::Math("sln: life must be positive".to_string()));
    }
    cost.sub(salvage).div(life, scale)
}

/// Double-Declining Balance Depreciation: `ddb(cost, salvage, life, period [, factor])`
pub fn ddb(
    cost: &BcNum,
    salvage: &BcNum,
    life: &BcNum,
    period: &BcNum,
    factor: Option<&BcNum>,
    scale: usize,
) -> Result<BcNum> {
    if !life.is_positive() {
        return Err(BcError::Math("ddb: life must be positive".to_string()));
    }
    let per = period
        .to_usize_trunc()
        .filter(|&p| p >= 1)
        .ok_or_else(|| BcError::Math("ddb: period must be an integer >= 1".to_string()))?;
    let work = scale + GUARD;
    let fac = factor.cloned().unwrap_or_else(|| BcNum::from_i64(2));
    let rate = fac.div(life, work)?;

    let mut book = cost.clone();
    let mut dep = BcNum::zero();
    for _ in 1..=per {
        if book <= *salvage {
            dep = BcNum::zero();
            break;
        }
        let raw_dep = book.mul(&rate, work);
        let max_dep = book.sub(salvage);
        dep = if raw_dep > max_dep { max_dep } else { raw_dep };
        book = book.sub(&dep);
    }
    Ok(dep.rescale_trunc(scale))
}

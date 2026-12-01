pub mod financial;
pub mod posix;
pub mod scientific;

use crate::error::{BcError, Result};
use crate::number::BcNum;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnCategory {
    Posix,
    Math,
    Stats,
    Financial,
}

impl FnCategory {
    pub fn tag(self) -> &'static str {
        match self {
            FnCategory::Posix => "posix",
            FnCategory::Math => "math",
            FnCategory::Stats => "stats",
            FnCategory::Financial => "fin",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltinMeta {
    pub name: &'static str,
    pub category: FnCategory,
    pub signature: &'static str,
    pub min_args: usize,
    pub max_args: usize,
    pub summary: &'static str,
}

pub enum EvalArg {
    Scalar(BcNum),
    Array(BTreeMap<usize, BcNum>),
}

/// Complete registry of all built-in functions (POSIX `-l`, Scientific, Statistics, Financial).
pub const BUILTINS: &[BuiltinMeta] = &[
    // POSIX -l standard mathlib
    BuiltinMeta {
        name: "s",
        category: FnCategory::Posix,
        signature: "s(x)",
        min_args: 1,
        max_args: 1,
        summary: "正弦函数 sin(x) (POSIX -l 弧度)",
    },
    BuiltinMeta {
        name: "c",
        category: FnCategory::Posix,
        signature: "c(x)",
        min_args: 1,
        max_args: 1,
        summary: "余弦函数 cos(x) (POSIX -l 弧度)",
    },
    BuiltinMeta {
        name: "a",
        category: FnCategory::Posix,
        signature: "a(x)",
        min_args: 1,
        max_args: 1,
        summary: "反正切函数 atan(x) (POSIX -l)",
    },
    BuiltinMeta {
        name: "l",
        category: FnCategory::Posix,
        signature: "l(x)",
        min_args: 1,
        max_args: 1,
        summary: "自然对数 ln(x) (POSIX -l)",
    },
    BuiltinMeta {
        name: "e",
        category: FnCategory::Posix,
        signature: "e(x)",
        min_args: 1,
        max_args: 1,
        summary: "自然指数 exp(x) (POSIX -l)",
    },
    BuiltinMeta {
        name: "j",
        category: FnCategory::Posix,
        signature: "j(n, x)",
        min_args: 2,
        max_args: 2,
        summary: "第一类 Bessel 函数 J_n(x) (POSIX -l)",
    },
    // Scientific / Math
    BuiltinMeta {
        name: "pi",
        category: FnCategory::Math,
        signature: "pi()",
        min_args: 0,
        max_args: 0,
        summary: "高精度圆周率 π (按当前 scale 计算)",
    },
    BuiltinMeta {
        name: "euler",
        category: FnCategory::Math,
        signature: "euler()",
        min_args: 0,
        max_args: 0,
        summary: "高精度自然常数 e (按当前 scale 计算)",
    },
    BuiltinMeta {
        name: "sin",
        category: FnCategory::Math,
        signature: "sin(x)",
        min_args: 1,
        max_args: 1,
        summary: "正弦函数 (弧度)",
    },
    BuiltinMeta {
        name: "cos",
        category: FnCategory::Math,
        signature: "cos(x)",
        min_args: 1,
        max_args: 1,
        summary: "余弦函数 (弧度)",
    },
    BuiltinMeta {
        name: "tan",
        category: FnCategory::Math,
        signature: "tan(x)",
        min_args: 1,
        max_args: 1,
        summary: "正切函数 (弧度)",
    },
    BuiltinMeta {
        name: "asin",
        category: FnCategory::Math,
        signature: "asin(x)",
        min_args: 1,
        max_args: 1,
        summary: "反正弦函数 (弧度)",
    },
    BuiltinMeta {
        name: "acos",
        category: FnCategory::Math,
        signature: "acos(x)",
        min_args: 1,
        max_args: 1,
        summary: "反余弦函数 (弧度)",
    },
    BuiltinMeta {
        name: "atan",
        category: FnCategory::Math,
        signature: "atan(x)",
        min_args: 1,
        max_args: 1,
        summary: "反正切函数 (弧度)",
    },
    BuiltinMeta {
        name: "atan2",
        category: FnCategory::Math,
        signature: "atan2(y, x)",
        min_args: 2,
        max_args: 2,
        summary: "二元反正切函数 (弧度)",
    },
    BuiltinMeta {
        name: "deg",
        category: FnCategory::Math,
        signature: "deg(rad)",
        min_args: 1,
        max_args: 1,
        summary: "弧度转角度",
    },
    BuiltinMeta {
        name: "rad",
        category: FnCategory::Math,
        signature: "rad(deg)",
        min_args: 1,
        max_args: 1,
        summary: "角度转弧度",
    },
    BuiltinMeta {
        name: "sinh",
        category: FnCategory::Math,
        signature: "sinh(x)",
        min_args: 1,
        max_args: 1,
        summary: "双曲正弦",
    },
    BuiltinMeta {
        name: "cosh",
        category: FnCategory::Math,
        signature: "cosh(x)",
        min_args: 1,
        max_args: 1,
        summary: "双曲余弦",
    },
    BuiltinMeta {
        name: "tanh",
        category: FnCategory::Math,
        signature: "tanh(x)",
        min_args: 1,
        max_args: 1,
        summary: "双曲正切",
    },
    BuiltinMeta {
        name: "exp",
        category: FnCategory::Math,
        signature: "exp(x)",
        min_args: 1,
        max_args: 1,
        summary: "自然指数 e^x",
    },
    BuiltinMeta {
        name: "ln",
        category: FnCategory::Math,
        signature: "ln(x)",
        min_args: 1,
        max_args: 1,
        summary: "自然对数 ln(x)",
    },
    BuiltinMeta {
        name: "log10",
        category: FnCategory::Math,
        signature: "log10(x)",
        min_args: 1,
        max_args: 1,
        summary: "常用对数 log₁₀(x)",
    },
    BuiltinMeta {
        name: "log2",
        category: FnCategory::Math,
        signature: "log2(x)",
        min_args: 1,
        max_args: 1,
        summary: "二进制对数 log₂(x)",
    },
    BuiltinMeta {
        name: "log",
        category: FnCategory::Math,
        signature: "log(x, base)",
        min_args: 2,
        max_args: 2,
        summary: "任意底数对数 log_base(x)",
    },
    BuiltinMeta {
        name: "pow",
        category: FnCategory::Math,
        signature: "pow(x, y)",
        min_args: 2,
        max_args: 2,
        summary: "实数幂运算 x^y (支持小数指数)",
    },
    BuiltinMeta {
        name: "abs",
        category: FnCategory::Math,
        signature: "abs(x)",
        min_args: 1,
        max_args: 1,
        summary: "绝对值 |x|",
    },
    BuiltinMeta {
        name: "floor",
        category: FnCategory::Math,
        signature: "floor(x)",
        min_args: 1,
        max_args: 1,
        summary: "向下取整",
    },
    BuiltinMeta {
        name: "ceil",
        category: FnCategory::Math,
        signature: "ceil(x)",
        min_args: 1,
        max_args: 1,
        summary: "向上取整",
    },
    BuiltinMeta {
        name: "trunc",
        category: FnCategory::Math,
        signature: "trunc(x)",
        min_args: 1,
        max_args: 1,
        summary: "向零截断取整",
    },
    BuiltinMeta {
        name: "round",
        category: FnCategory::Math,
        signature: "round(x [, digits])",
        min_args: 1,
        max_args: 2,
        summary: "精确十进制四舍五入 (默认 0 位小数)",
    },
    BuiltinMeta {
        name: "sign",
        category: FnCategory::Math,
        signature: "sign(x)",
        min_args: 1,
        max_args: 1,
        summary: "符号函数 (-1 / 0 / 1)",
    },
    BuiltinMeta {
        name: "min",
        category: FnCategory::Math,
        signature: "min(a, b)",
        min_args: 2,
        max_args: 2,
        summary: "返回两数较小值",
    },
    BuiltinMeta {
        name: "max",
        category: FnCategory::Math,
        signature: "max(a, b)",
        min_args: 2,
        max_args: 2,
        summary: "返回两数较大值",
    },
    BuiltinMeta {
        name: "gcd",
        category: FnCategory::Math,
        signature: "gcd(a, b)",
        min_args: 2,
        max_args: 2,
        summary: "最大公约数",
    },
    BuiltinMeta {
        name: "lcm",
        category: FnCategory::Math,
        signature: "lcm(a, b)",
        min_args: 2,
        max_args: 2,
        summary: "最小公倍数",
    },
    BuiltinMeta {
        name: "fact",
        category: FnCategory::Math,
        signature: "fact(n)",
        min_args: 1,
        max_args: 1,
        summary: "大整数阶乘 n!",
    },
    BuiltinMeta {
        name: "comb",
        category: FnCategory::Math,
        signature: "comb(n, k)",
        min_args: 2,
        max_args: 2,
        summary: "组合数 C(n, k)",
    },
    BuiltinMeta {
        name: "perm",
        category: FnCategory::Math,
        signature: "perm(n, k)",
        min_args: 2,
        max_args: 2,
        summary: "排列数 P(n, k)",
    },
    // Statistics
    BuiltinMeta {
        name: "sum",
        category: FnCategory::Stats,
        signature: "sum(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "数组前 n 项求和",
    },
    BuiltinMeta {
        name: "mean",
        category: FnCategory::Stats,
        signature: "mean(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "数组前 n 项算术平均数",
    },
    BuiltinMeta {
        name: "median",
        category: FnCategory::Stats,
        signature: "median(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "数组前 n 项中位数",
    },
    BuiltinMeta {
        name: "var",
        category: FnCategory::Stats,
        signature: "var(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "样本方差 (n-1)",
    },
    BuiltinMeta {
        name: "stdev",
        category: FnCategory::Stats,
        signature: "stdev(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "样本标准差",
    },
    BuiltinMeta {
        name: "pvar",
        category: FnCategory::Stats,
        signature: "pvar(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "总体方差 (n)",
    },
    BuiltinMeta {
        name: "pstdev",
        category: FnCategory::Stats,
        signature: "pstdev(arr[], n)",
        min_args: 2,
        max_args: 2,
        summary: "总体标准差",
    },
    // Financial
    BuiltinMeta {
        name: "fv",
        category: FnCategory::Financial,
        signature: "fv(rate, nper, pmt [, pv, type])",
        min_args: 3,
        max_args: 5,
        summary: "终值 Future Value (type: 0期末/1期初)",
    },
    BuiltinMeta {
        name: "pv",
        category: FnCategory::Financial,
        signature: "pv(rate, nper, pmt [, fv, type])",
        min_args: 3,
        max_args: 5,
        summary: "现值 Present Value",
    },
    BuiltinMeta {
        name: "pmt",
        category: FnCategory::Financial,
        signature: "pmt(rate, nper, pv [, fv, type])",
        min_args: 3,
        max_args: 5,
        summary: "等额本息每期还款额 Payment",
    },
    BuiltinMeta {
        name: "nper",
        category: FnCategory::Financial,
        signature: "nper(rate, pmt, pv [, fv, type])",
        min_args: 3,
        max_args: 5,
        summary: "达到目标所需期数",
    },
    BuiltinMeta {
        name: "rate",
        category: FnCategory::Financial,
        signature: "rate(nper, pmt, pv [, fv, type, guess])",
        min_args: 3,
        max_args: 6,
        summary: "求解每期隐含利率 (牛顿迭代)",
    },
    BuiltinMeta {
        name: "ipmt",
        category: FnCategory::Financial,
        signature: "ipmt(rate, per, nper, pv [, fv, type])",
        min_args: 4,
        max_args: 6,
        summary: "指定期数的利息部分",
    },
    BuiltinMeta {
        name: "ppmt",
        category: FnCategory::Financial,
        signature: "ppmt(rate, per, nper, pv [, fv, type])",
        min_args: 4,
        max_args: 6,
        summary: "指定期数的本金部分",
    },
    BuiltinMeta {
        name: "npv",
        category: FnCategory::Financial,
        signature: "npv(rate, cf[], n)",
        min_args: 3,
        max_args: 3,
        summary: "净现值 Net Present Value (cf[0..n-1])",
    },
    BuiltinMeta {
        name: "irr",
        category: FnCategory::Financial,
        signature: "irr(cf[], n [, guess])",
        min_args: 2,
        max_args: 3,
        summary: "内部收益率 Internal Rate of Return",
    },
    BuiltinMeta {
        name: "cagr",
        category: FnCategory::Financial,
        signature: "cagr(begin, end, periods)",
        min_args: 3,
        max_args: 3,
        summary: "复合年均增长率 CAGR",
    },
    BuiltinMeta {
        name: "roi",
        category: FnCategory::Financial,
        signature: "roi(gain, cost)",
        min_args: 2,
        max_args: 2,
        summary: "投资回报率 (gain - cost) / cost",
    },
    BuiltinMeta {
        name: "compound",
        category: FnCategory::Financial,
        signature: "compound(principal, rate, n, t)",
        min_args: 4,
        max_args: 4,
        summary: "复利终值 P*(1 + r/n)^(n*t)",
    },
    BuiltinMeta {
        name: "ear",
        category: FnCategory::Financial,
        signature: "ear(nominal_rate, n)",
        min_args: 2,
        max_args: 2,
        summary: "名义利率转有效年利率 EAR",
    },
    BuiltinMeta {
        name: "apr",
        category: FnCategory::Financial,
        signature: "apr(ear_rate, n)",
        min_args: 2,
        max_args: 2,
        summary: "有效年利率转名义年利率 APR",
    },
    BuiltinMeta {
        name: "sln",
        category: FnCategory::Financial,
        signature: "sln(cost, salvage, life)",
        min_args: 3,
        max_args: 3,
        summary: "直线法每期折旧额",
    },
    BuiltinMeta {
        name: "ddb",
        category: FnCategory::Financial,
        signature: "ddb(cost, salvage, life, period [, factor])",
        min_args: 4,
        max_args: 5,
        summary: "双倍余额递减法折旧",
    },
];

pub fn lookup_builtin(name: &str) -> Option<&'static BuiltinMeta> {
    BUILTINS.iter().find(|b| b.name == name)
}

pub fn is_builtin(name: &str) -> bool {
    lookup_builtin(name).is_some()
}

fn expect_scalar<'a>(args: &'a [EvalArg], idx: usize, fn_name: &str) -> Result<&'a BcNum> {
    match args.get(idx) {
        Some(EvalArg::Scalar(n)) => Ok(n),
        Some(EvalArg::Array(_)) => Err(BcError::Runtime(format!(
            "'{fn_name}': argument {} must be a scalar number",
            idx + 1
        ))),
        None => Err(BcError::Runtime(format!(
            "'{fn_name}': missing argument {}",
            idx + 1
        ))),
    }
}

fn opt_scalar<'a>(args: &'a [EvalArg], idx: usize, fn_name: &str) -> Result<Option<&'a BcNum>> {
    match args.get(idx) {
        None => Ok(None),
        Some(EvalArg::Scalar(n)) => Ok(Some(n)),
        Some(EvalArg::Array(_)) => Err(BcError::Runtime(format!(
            "'{fn_name}': argument {} must be a scalar number",
            idx + 1
        ))),
    }
}

fn expect_array<'a>(
    args: &'a [EvalArg],
    idx: usize,
    fn_name: &str,
) -> Result<&'a BTreeMap<usize, BcNum>> {
    match args.get(idx) {
        Some(EvalArg::Array(m)) => Ok(m),
        Some(EvalArg::Scalar(_)) => Err(BcError::Runtime(format!(
            "'{fn_name}': argument {} must be an array (e.g. arr[])",
            idx + 1
        ))),
        None => Err(BcError::Runtime(format!(
            "'{fn_name}': missing array argument {}",
            idx + 1
        ))),
    }
}

pub fn call_builtin(
    name: &str,
    args: &[EvalArg],
    scale: usize,
    cancel: &AtomicBool,
) -> Result<BcNum> {
    let meta = lookup_builtin(name)
        .ok_or_else(|| BcError::Runtime(format!("unknown builtin function '{name}'")))?;

    if args.len() < meta.min_args || args.len() > meta.max_args {
        let expected = if meta.min_args == meta.max_args {
            format!("{}", meta.min_args)
        } else {
            format!("{}..={}", meta.min_args, meta.max_args)
        };
        return Err(BcError::Runtime(format!(
            "function '{}' expects {expected} argument(s), got {}",
            meta.signature,
            args.len()
        )));
    }

    match name {
        // POSIX -l
        "s" | "sin" => posix::sin_at_scale(expect_scalar(args, 0, name)?, scale, cancel),
        "c" | "cos" => posix::cos_at_scale(expect_scalar(args, 0, name)?, scale, cancel),
        "a" | "atan" => posix::atan_at_scale(expect_scalar(args, 0, name)?, scale, cancel),
        "l" | "ln" => posix::ln_at_scale(expect_scalar(args, 0, name)?, scale, cancel),
        "e" | "exp" => posix::exp_at_scale(expect_scalar(args, 0, name)?, scale, cancel),
        "j" => posix::bessel_j_at_scale(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),

        // Scientific
        "pi" => posix::pi_at_scale(scale, cancel),
        "euler" => posix::euler_at_scale(scale, cancel),
        "tan" => scientific::tan(expect_scalar(args, 0, name)?, scale, cancel),
        "asin" => scientific::asin(expect_scalar(args, 0, name)?, scale, cancel),
        "acos" => scientific::acos(expect_scalar(args, 0, name)?, scale, cancel),
        "atan2" => scientific::atan2(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),
        "deg" => scientific::deg(expect_scalar(args, 0, name)?, scale, cancel),
        "rad" => scientific::rad(expect_scalar(args, 0, name)?, scale, cancel),
        "sinh" => scientific::sinh(expect_scalar(args, 0, name)?, scale, cancel),
        "cosh" => scientific::cosh(expect_scalar(args, 0, name)?, scale, cancel),
        "tanh" => scientific::tanh(expect_scalar(args, 0, name)?, scale, cancel),
        "log10" => scientific::log10(expect_scalar(args, 0, name)?, scale, cancel),
        "log2" => scientific::log2(expect_scalar(args, 0, name)?, scale, cancel),
        "log" => scientific::log_base(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),
        "pow" => scientific::pow(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),
        "abs" => Ok(expect_scalar(args, 0, name)?.abs()),
        "floor" => Ok(expect_scalar(args, 0, name)?.floor()),
        "ceil" => Ok(expect_scalar(args, 0, name)?.ceil()),
        "trunc" => Ok(BcNum::from_bigint(
            expect_scalar(args, 0, name)?.to_bigint_trunc(),
        )),
        "round" => scientific::round(
            expect_scalar(args, 0, name)?,
            opt_scalar(args, 1, name)?,
        ),
        "sign" => Ok(scientific::sign(expect_scalar(args, 0, name)?)),
        "min" => {
            let a = expect_scalar(args, 0, name)?;
            let b = expect_scalar(args, 1, name)?;
            Ok(if a <= b { a.clone() } else { b.clone() })
        }
        "max" => {
            let a = expect_scalar(args, 0, name)?;
            let b = expect_scalar(args, 1, name)?;
            Ok(if a >= b { a.clone() } else { b.clone() })
        }
        "gcd" => Ok(scientific::gcd(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
        )),
        "lcm" => Ok(scientific::lcm(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
        )),
        "fact" => scientific::fact(expect_scalar(args, 0, name)?, cancel),
        "comb" => scientific::comb(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            cancel,
        ),
        "perm" => scientific::perm(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            cancel,
        ),

        // Statistics
        "sum" => scientific::stat_sum(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
        ),
        "mean" => scientific::stat_mean(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
        ),
        "median" => scientific::stat_median(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
        ),
        "var" => scientific::stat_variance(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            true,
            scale,
        ),
        "stdev" => scientific::stat_stdev(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            true,
            scale,
            cancel,
        ),
        "pvar" => scientific::stat_variance(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            false,
            scale,
        ),
        "pstdev" => scientific::stat_stdev(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            false,
            scale,
            cancel,
        ),

        // Financial
        "fv" => financial::fv(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            opt_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            scale,
            cancel,
        ),
        "pv" => financial::pv(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            opt_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            scale,
            cancel,
        ),
        "pmt" => financial::pmt(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            opt_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            scale,
            cancel,
        ),
        "nper" => financial::nper(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            opt_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            scale,
            cancel,
        ),
        "rate" => financial::rate(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            opt_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            opt_scalar(args, 5, name)?,
            scale,
            cancel,
        ),
        "ipmt" => financial::ipmt(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            expect_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            opt_scalar(args, 5, name)?,
            scale,
            cancel,
        ),
        "ppmt" => financial::ppmt(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            expect_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            opt_scalar(args, 5, name)?,
            scale,
            cancel,
        ),
        "npv" => financial::npv(
            expect_scalar(args, 0, name)?,
            expect_array(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            scale,
            cancel,
        ),
        "irr" => financial::irr(
            expect_array(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            opt_scalar(args, 2, name)?,
            scale,
            cancel,
        ),
        "cagr" => financial::cagr(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            scale,
            cancel,
        ),
        "roi" => financial::roi(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
        ),
        "compound" => financial::compound(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            expect_scalar(args, 3, name)?,
            scale,
            cancel,
        ),
        "ear" => financial::ear(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),
        "apr" => financial::apr(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            scale,
            cancel,
        ),
        "sln" => financial::sln(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            scale,
        ),
        "ddb" => financial::ddb(
            expect_scalar(args, 0, name)?,
            expect_scalar(args, 1, name)?,
            expect_scalar(args, 2, name)?,
            expect_scalar(args, 3, name)?,
            opt_scalar(args, 4, name)?,
            scale,
        ),
        _ => unreachable!(),
    }
}

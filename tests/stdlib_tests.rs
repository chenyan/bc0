use bc0::runtime::Engine;

fn eval_last(code: &str, scale: usize) -> String {
    let mut engine = Engine::new(scale, false);
    let out = engine.eval_str(code).expect("eval failed");
    out.last_result.expect("expected a result")
}

fn eval_f64(code: &str, scale: usize) -> f64 {
    eval_last(code, scale).parse::<f64>().unwrap()
}

#[test]
fn test_scientific_functions() {
    assert_eq!(eval_last("pi()", 10), "3.1415926535");
    assert_eq!(eval_last("euler()", 10), "2.7182818284");
    assert!((eval_f64("sin(pi()/2)", 10) - 1.0).abs() < 1e-9);
    assert!((eval_f64("cos(pi())", 10) + 1.0).abs() < 1e-9);
    assert!((eval_f64("tan(pi()/4)", 10) - 1.0).abs() < 1e-9);
    assert!((eval_f64("asin(0.5) - pi()/6", 10)).abs() < 1e-9);
    assert!((eval_f64("acos(0.5) - pi()/3", 10)).abs() < 1e-9);
    assert!((eval_f64("deg(pi())", 8) - 180.0).abs() < 1e-6);
    assert!((eval_f64("rad(180) - pi()", 8)).abs() < 1e-7);
    assert!((eval_f64("log10(1000)", 5) - 3.0).abs() < 1e-4);
    assert!((eval_f64("log2(1024)", 5) - 10.0).abs() < 1e-4);
    assert!((eval_f64("log(81, 3)", 5) - 4.0).abs() < 1e-4);
    assert!((eval_f64("pow(2, 0.5) - sqrt(2)", 10)).abs() < 1e-9);
    assert!((eval_f64("sinh(1)^2 - cosh(1)^2 + 1", 10)).abs() < 1e-9);

    // Rounding, integer & combinatorics
    assert_eq!(eval_last("abs(-3.5)", 5), "3.5");
    assert_eq!(eval_last("floor(-2.1)", 5), "-3");
    assert_eq!(eval_last("ceil(2.1)", 5), "3");
    assert_eq!(eval_last("trunc(-2.9)", 5), "-2");
    assert_eq!(eval_last("round(3.14159, 2)", 5), "3.14");
    assert_eq!(eval_last("round(2.5)", 5), "3");
    assert_eq!(eval_last("gcd(48, 18)", 5), "6");
    assert_eq!(eval_last("lcm(12, 18)", 5), "36");
    assert_eq!(eval_last("fact(20)", 5), "2432902008176640000");
    assert_eq!(eval_last("comb(10, 3)", 5), "120");
    assert_eq!(eval_last("perm(10, 3)", 5), "720");
}

#[test]
fn test_array_statistics() {
    let setup = "a[0]=2; a[1]=4; a[2]=4; a[3]=4; a[4]=5; a[5]=5; a[6]=7; a[7]=9;";
    assert_eq!(eval_last(&format!("{setup} sum(a[], 8)"), 5), "40");
    assert_eq!(eval_last(&format!("{setup} mean(a[], 8)"), 5), "5.00000");
    assert_eq!(eval_last(&format!("{setup} median(a[], 8)"), 5), "4.50000");
    assert_eq!(eval_last(&format!("{setup} pvar(a[], 8)"), 5), "4.00000");
    assert_eq!(eval_last(&format!("{setup} pstdev(a[], 8)"), 5), "2.00000");
    assert!((eval_f64(&format!("{setup} stdev(a[], 8)"), 6) - 2.138089).abs() < 1e-5);
}

#[test]
fn test_financial_functions() {
    // 1. Monthly mortgage payment for 1,000,000 over 30 years at 3.5% annual rate
    // (Using scale=10 so the argument `0.035/12` retains full monthly-rate precision)
    let payment = eval_f64("-pmt(0.035/12, 360, 1000000)", 10);
    assert!((payment - 4490.44688).abs() < 1e-4, "got {payment}");

    // 2. ipmt + ppmt == pmt for any period
    let diff = eval_f64(
        "r=0.05/12; pmt(r, 120, 200000) - (ipmt(r, 15, 120, 200000) + ppmt(r, 15, 120, 200000))",
        8,
    );
    assert!(diff.abs() < 1e-6, "ipmt + ppmt != pmt, diff={diff}");

    // 3. fv / pv / nper / rate consistency
    let fv_val = eval_f64("fv(0.05, 10, -1000, -5000)", 5);
    // 5000*(1.05)^10 + 1000*((1.05^10 - 1)/0.05) = 8144.47313 + 12577.89254 = 20722.36567
    assert!((fv_val - 20722.36567).abs() < 1e-3, "got {fv_val}");

    let pv_check = eval_f64("pv(0.05, 10, -1000, 20722.36567)", 5);
    assert!((pv_check + 5000.0).abs() < 1e-2, "got {pv_check}");

    let nper_check = eval_f64("nper(0.05, -1000, -5000, 20722.36567)", 5);
    assert!((nper_check - 10.0).abs() < 1e-3, "got {nper_check}");

    let rate_check = eval_f64("rate(10, -1000, -5000, 20722.36567)", 6);
    assert!((rate_check - 0.05).abs() < 1e-5, "got {rate_check}");

    // 4. NPV & IRR
    let irr_val = eval_f64(
        "cf[0]=-1000; cf[1]=300; cf[2]=400; cf[3]=500; irr(cf[], 4)",
        6,
    );
    // At IRR, NPV(IRR, cf) must be ~0
    let npv_at_irr = eval_f64(
        "cf[0]=-1000; cf[1]=300; cf[2]=400; cf[3]=500; r=irr(cf[], 4); npv(r, cf[], 4)",
        6,
    );
    assert!((irr_val - 0.088963).abs() < 1e-4, "got irr={irr_val}");
    assert!(npv_at_irr.abs() < 1e-3, "npv at irr={npv_at_irr}");

    // 5. CAGR, ROI, Compound, EAR/APR, Depreciation
    assert!((eval_f64("cagr(100, 200, 5)", 6) - 0.148698).abs() < 1e-5);
    assert_eq!(eval_last("roi(150, 100)", 5), ".50000");
    assert!((eval_f64("compound(1000, 0.06, 12, 5)", 5) - 1348.85015).abs() < 1e-4);
    assert!((eval_f64("apr(ear(0.12, 12), 12)", 6) - 0.12).abs() < 1e-5);
    assert_eq!(eval_last("sln(10000, 1000, 9)", 5), "1000.00000");
    assert_eq!(eval_last("ddb(10000, 1000, 5, 1)", 5), "4000.00000");
    assert_eq!(eval_last("ddb(10000, 1000, 5, 2)", 5), "2400.00000");
}

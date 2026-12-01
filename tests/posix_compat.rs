use bc0::runtime::Engine;
use std::io::Write;
use std::process::{Command, Stdio};

fn eval(code: &str, scale: usize, posix: bool) -> String {
    let mut engine = Engine::new(scale, posix);
    engine.eval_str(code).expect("eval failed").raw_stdout
}

fn run_system_bc(code: &str, mathlib: bool) -> Option<String> {
    let mut cmd = Command::new("/usr/bin/bc");
    if mathlib {
        cmd.arg("-l");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    child.stdin.as_mut()?.write_all(code.as_bytes()).ok()?;
    let output = child.wait_with_output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        None
    }
}

#[test]
fn test_default_scale_is_5() {
    assert_eq!(eval("1/3", 5, false), ".33333\n");
    assert_eq!(eval("scale", 5, false), "5\n");
    assert_eq!(eval("1/3", 0, false), "0\n");
}

#[test]
fn test_posix_precedence_and_assignment_printing() {
    assert_eq!(eval("-2^2", 0, true), "4\n");
    assert_eq!(eval("0 - 2^2", 0, true), "-4\n");
    assert_eq!(eval("2^3^2", 0, true), "512\n");
    assert_eq!(eval("2^-3", 5, true), ".12500\n");
    // Bare assignment does NOT print; grouped assignment DOES print
    assert_eq!(eval("a = 5", 0, true), "");
    assert_eq!(eval("(a = 5)", 0, true), "5\n");
    assert_eq!(eval("a = 1; a += 4; ++a; a++; a", 0, true), "6\n6\n7\n");
}

#[test]
fn test_three_independent_namespaces() {
    let code = r#"
        x = 10
        x[0] = 20
        x[1] = 30
        define x(n) {
            return n * 2
        }
        x + x[0] + x[1] + x(5)
    "#;
    assert_eq!(eval(code, 0, true), "70\n");
}

#[test]
fn test_dynamic_scoping_and_recursion() {
    // Classic POSIX dynamic scoping test: i() sees caller's auto `a`
    let dyn_scope = r#"
        a = 1
        define i() {
            return a
        }
        define o() {
            auto a
            a = 42
            return i()
        }
        o()
        a
    "#;
    assert_eq!(eval(dyn_scope, 0, true), "42\n1\n");

    // Recursive factorial
    let fact = r#"
        define f(n) {
            if (n <= 1) return (1)
            return (n * f(n - 1))
        }
        f(10)
    "#;
    assert_eq!(eval(fact, 0, true), "3628800\n");
}

#[test]
fn test_array_by_val_and_by_ref() {
    let by_val = r#"
        define mut(a[]) {
            a[0] = 999
            return a[0]
        }
        v[0] = 7
        mut(v[])
        v[0]
    "#;
    assert_eq!(eval(by_val, 0, false), "999\n7\n");

    let by_ref = r#"
        define mut(*a[]) {
            a[0] = 999
            return a[0]
        }
        v[0] = 7
        mut(v[])
        v[0]
    "#;
    assert_eq!(eval(by_ref, 0, false), "999\n999\n");
}

#[test]
fn test_deferred_ibase_inside_function() {
    let code = r#"
        define hexval() {
            return 10
        }
        hexval()
        ibase = 16
        hexval()
        ibase = A
        hexval()
    "#;
    assert_eq!(eval(code, 0, false), "10\n16\n10\n");
}

#[test]
fn test_differential_against_system_bc() {
    let cases = [
        "1 + 2 * 3 - 4 / 2\n",
        "scale = 6\n1 / 7\n10 % 3\n2.5 * 3.25\n",
        "scale = 0\n-2^2\n2^3^2\n2^10\n",
        "scale = 5\n2^-3\nsqrt(2)\nsqrt(0.0025)\n",
        "length(0)\nlength(0.00)\nscale(0.00)\nlength(0.05)\nlength(123.450)\nscale(123.450)\n",
        "ibase = 16\nFF\n10\n.8\n.10\nibase = A\n10\n",
        "obase = 16\n255\nobase = 2\n42\nobase = 10\n100\n",
        "s = 0\nfor (i = 1; i <= 10; i++) s += i\ns\n",
        "i = 0\nwhile (i < 5) {\n  i += 1\n  if (i == 3) break\n}\ni\n",
        "define g(x) {\n  auto y\n  y = x * x\n  return (y + 1)\n}\ng(7)\ny\n",
        "\"hello \"\n1 + 1\n",
    ];

    for script in cases {
        if let Some(expected) = run_system_bc(script, false) {
            let actual = eval(script, 0, true);
            assert_eq!(actual, expected, "Mismatch on POSIX script:\n{script}");
        }
    }
}

#[test]
fn test_differential_posix_mathlib() {
    // Compare bc0 against `/usr/bin/bc -l` (scale=20) on standard mathlib calls
    let script = "scale = 10\ns(1)\nc(1)\na(1)\nl(2)\ne(1)\nj(0, 1)\nj(1, 2)\n";
    if let Some(expected) = run_system_bc(script, true) {
        let actual = eval(script, 20, true);
        // Compare line by line allowing at most 1 ULP difference in the 10th decimal place
        let exp_lines: Vec<&str> = expected.lines().collect();
        let act_lines: Vec<&str> = actual.lines().collect();
        assert_eq!(act_lines.len(), exp_lines.len());
        for (idx, (a, e)) in act_lines.iter().zip(exp_lines.iter()).enumerate() {
            let af: f64 = a.parse().unwrap();
            let ef: f64 = e.parse().unwrap();
            assert!(
                (af - ef).abs() <= 2e-10,
                "Mathlib line {idx} mismatch: bc0={a}, bc={e}"
            );
        }
    }
}

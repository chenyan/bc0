use crate::error::{BcError, Result};
use crate::lang::ast::*;
use crate::number::radix::{format_with_obase, parse_with_ibase};
use crate::number::BcNum;
use crate::runtime::env::{Env, UserFunction};
use crate::stdlib::{self, EvalArg};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_CALL_DEPTH: usize = 512;

#[derive(Debug, Default, Clone)]
pub struct EvalOutput {
    /// Exact text emitted during evaluation (for batch / pipe stdout compatibility).
    pub raw_stdout: String,
    /// Structured lines produced (for inline TUI rendering).
    pub lines: Vec<String>,
    /// Last printed numeric value formatted in current `obase`, if any.
    pub last_result: Option<String>,
}

impl EvalOutput {
    pub fn push_line(&mut self, line: String, is_result: bool) {
        self.raw_stdout.push_str(&line);
        self.raw_stdout.push('\n');
        if is_result {
            self.last_result = Some(line.clone());
        }
        self.lines.push(line);
    }

    pub fn push_raw(&mut self, text: &str) {
        self.raw_stdout.push_str(text);
        if text.is_empty() {
            return;
        }
        // Merge into structured lines for TUI display
        for (i, part) in text.split('\n').enumerate() {
            if i == 0 {
                if let Some(last) = self.lines.last_mut() {
                    if !self.raw_stdout.ends_with('\n') || !part.is_empty() {
                        last.push_str(part);
                    }
                } else if !part.is_empty() {
                    self.lines.push(part.to_string());
                }
            } else if !part.is_empty() {
                self.lines.push(part.to_string());
            }
        }
    }
}

enum Flow {
    None,
    Break,
    Continue,
    Return(Option<BcNum>),
}

pub struct Evaluator<'a> {
    pub env: &'a mut Env,
    pub cancel: &'a AtomicBool,
    pub output: EvalOutput,
    call_depth: usize,
}

impl<'a> Evaluator<'a> {
    pub fn new(env: &'a mut Env, cancel: &'a AtomicBool) -> Self {
        Self {
            env,
            cancel,
            output: EvalOutput::default(),
            call_depth: 0,
        }
    }

    pub fn exec_program(&mut self, stmts: &[Stmt]) -> Result<()> {
        for stmt in stmts {
            match self.exec_stmt(stmt)? {
                Flow::None => {}
                Flow::Break => {
                    return Err(BcError::Runtime("'break' outside of loop".to_string()));
                }
                Flow::Continue => {
                    return Err(BcError::Runtime("'continue' outside of loop".to_string()));
                }
                Flow::Return(_) => {
                    return Err(BcError::Runtime("'return' outside of function".to_string()));
                }
            }
        }
        Ok(())
    }

    fn check_cancel(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(BcError::Interrupted)
        } else {
            Ok(())
        }
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> Result<Flow> {
        self.check_cancel()?;
        match stmt {
            Stmt::Empty => Ok(Flow::None),
            Stmt::Quit => Err(BcError::Quit),
            Stmt::Break => Ok(Flow::Break),
            Stmt::Continue => Ok(Flow::Continue),
            Stmt::Return(expr_opt) => {
                let val = match expr_opt {
                    Some(e) => Some(self.eval_expr(e)?),
                    None => None,
                };
                Ok(Flow::Return(val))
            }
            Stmt::StringLit(s) => {
                self.output.push_raw(s);
                Ok(Flow::None)
            }
            Stmt::Print(items) => {
                let mut buf = String::new();
                for item in items {
                    match item {
                        PrintItem::String(s) => buf.push_str(&unescape_print_string(s)),
                        PrintItem::Expr(e) => {
                            let val = self.eval_expr(e)?;
                            self.env.last = val.clone();
                            buf.push_str(&format_with_obase(&val, self.env.obase));
                        }
                    }
                }
                self.output.push_raw(&buf);
                Ok(Flow::None)
            }
            Stmt::Expr(expr) => {
                let is_void_call = self.is_void_user_call(expr);
                let val = self.eval_expr(expr)?;
                if !expr.is_bare_assignment() && !is_void_call {
                    self.env.last = val.clone();
                    let formatted = format_with_obase(&val, self.env.obase);
                    self.output.push_line(formatted, true);
                }
                Ok(Flow::None)
            }
            Stmt::Block(stmts) => {
                for s in stmts {
                    let flow = self.exec_stmt(s)?;
                    if !matches!(flow, Flow::None) {
                        return Ok(flow);
                    }
                }
                Ok(Flow::None)
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.eval_expr(cond)?;
                if !c.is_zero() {
                    self.exec_stmt(then_branch)
                } else if let Some(eb) = else_branch {
                    self.exec_stmt(eb)
                } else {
                    Ok(Flow::None)
                }
            }
            Stmt::While { cond, body } => {
                loop {
                    self.check_cancel()?;
                    let c = self.eval_expr(cond)?;
                    if c.is_zero() {
                        break;
                    }
                    match self.exec_stmt(body)? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        ret @ Flow::Return(_) => return Ok(ret),
                    }
                }
                Ok(Flow::None)
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(init_expr) = init {
                    self.eval_expr(init_expr)?;
                }
                loop {
                    self.check_cancel()?;
                    if let Some(cond_expr) = cond {
                        let c = self.eval_expr(cond_expr)?;
                        if c.is_zero() {
                            break;
                        }
                    }
                    match self.exec_stmt(body)? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        ret @ Flow::Return(_) => return Ok(ret),
                    }
                    if let Some(step_expr) = step {
                        self.eval_expr(step_expr)?;
                    }
                }
                Ok(Flow::None)
            }
            Stmt::FuncDef {
                name,
                is_void,
                params,
                autos,
                body,
                source_preview,
            } => {
                self.env.define_function(UserFunction {
                    name: name.clone(),
                    is_void: *is_void,
                    params: params.clone(),
                    autos: autos.clone(),
                    body: body.clone(),
                    source_preview: source_preview.clone(),
                });
                Ok(Flow::None)
            }
        }
    }

    fn is_void_user_call(&self, expr: &Expr) -> bool {
        if let Expr::Call { name, .. } = expr
            && let Some(f) = self.env.get_function(name)
        {
            return f.is_void;
        }
        false
    }

    pub fn eval_expr(&mut self, expr: &Expr) -> Result<BcNum> {
        self.check_cancel()?;
        match expr {
            Expr::Number(raw) => parse_with_ibase(raw, self.env.ibase),
            Expr::Var(name) => Ok(self.env.get_scalar(name)),
            Expr::ArrayElem { name, index } => {
                let idx = self.eval_array_index(index)?;
                Ok(self.env.get_array_elem(name, idx))
            }
            Expr::Special(sv) => Ok(match sv {
                SpecialVar::Scale => BcNum::from_usize(self.env.scale),
                SpecialVar::Ibase => BcNum::from_u64(self.env.ibase as u64),
                SpecialVar::Obase => BcNum::from_u64(self.env.obase as u64),
                SpecialVar::Last => self.env.last.clone(),
            }),
            Expr::Grouped(inner) => self.eval_expr(inner),
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr)?;
                match op {
                    UnaryOp::Neg => Ok(v.neg()),
                    UnaryOp::Not => Ok(if v.is_zero() {
                        BcNum::one()
                    } else {
                        BcNum::zero()
                    }),
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                // Short-circuit boolean operators
                match op {
                    BinaryOp::And => {
                        let l = self.eval_expr(lhs)?;
                        if l.is_zero() {
                            return Ok(BcNum::zero());
                        }
                        let r = self.eval_expr(rhs)?;
                        return Ok(if r.is_zero() {
                            BcNum::zero()
                        } else {
                            BcNum::one()
                        });
                    }
                    BinaryOp::Or => {
                        let l = self.eval_expr(lhs)?;
                        if !l.is_zero() {
                            return Ok(BcNum::one());
                        }
                        let r = self.eval_expr(rhs)?;
                        return Ok(if r.is_zero() {
                            BcNum::zero()
                        } else {
                            BcNum::one()
                        });
                    }
                    _ => {}
                }

                let l = self.eval_expr(lhs)?;
                let r = self.eval_expr(rhs)?;
                let s = self.env.scale;
                match op {
                    BinaryOp::Add => Ok(l.add(&r)),
                    BinaryOp::Sub => Ok(l.sub(&r)),
                    BinaryOp::Mul => Ok(l.mul(&r, s)),
                    BinaryOp::Div => l.div(&r, s),
                    BinaryOp::Rem => l.rem(&r, s),
                    BinaryOp::Pow => l.pow(&r, s, self.cancel),
                    BinaryOp::Eq => Ok(bool_num(l == r)),
                    BinaryOp::Ne => Ok(bool_num(l != r)),
                    BinaryOp::Lt => Ok(bool_num(l < r)),
                    BinaryOp::Le => Ok(bool_num(l <= r)),
                    BinaryOp::Gt => Ok(bool_num(l > r)),
                    BinaryOp::Ge => Ok(bool_num(l >= r)),
                    BinaryOp::And | BinaryOp::Or => unreachable!(),
                }
            }
            Expr::Assign { op, target, value } => {
                let rhs = self.eval_expr(value)?;
                let new_val = match op {
                    AssignOp::Assign => rhs,
                    _ => {
                        let cur = self.read_lvalue(target)?;
                        let s = self.env.scale;
                        match op {
                            AssignOp::AddAssign => cur.add(&rhs),
                            AssignOp::SubAssign => cur.sub(&rhs),
                            AssignOp::MulAssign => cur.mul(&rhs, s),
                            AssignOp::DivAssign => cur.div(&rhs, s)?,
                            AssignOp::RemAssign => cur.rem(&rhs, s)?,
                            AssignOp::PowAssign => cur.pow(&rhs, s, self.cancel)?,
                            AssignOp::Assign => unreachable!(),
                        }
                    }
                };
                self.write_lvalue(target, new_val.clone())?;
                Ok(new_val)
            }
            Expr::PreInc(target) => {
                let cur = self.read_lvalue(target)?;
                let next = cur.add(&BcNum::one());
                self.write_lvalue(target, next.clone())?;
                Ok(next)
            }
            Expr::PreDec(target) => {
                let cur = self.read_lvalue(target)?;
                let next = cur.sub(&BcNum::one());
                self.write_lvalue(target, next.clone())?;
                Ok(next)
            }
            Expr::PostInc(target) => {
                let cur = self.read_lvalue(target)?;
                let next = cur.add(&BcNum::one());
                self.write_lvalue(target, next)?;
                Ok(cur)
            }
            Expr::PostDec(target) => {
                let cur = self.read_lvalue(target)?;
                let next = cur.sub(&BcNum::one());
                self.write_lvalue(target, next)?;
                Ok(cur)
            }
            Expr::Length(arg) => {
                let v = self.eval_expr(arg)?;
                Ok(BcNum::from_usize(v.length()))
            }
            Expr::ScaleFn(arg) => {
                let v = self.eval_expr(arg)?;
                Ok(BcNum::from_usize(v.scale()))
            }
            Expr::Sqrt(arg) => {
                let v = self.eval_expr(arg)?;
                v.sqrt(self.env.scale, self.cancel)
            }
            Expr::Call { name, args } => self.eval_call(name, args),
        }
    }

    fn eval_array_index(&mut self, index: &Expr) -> Result<usize> {
        let v = self.eval_expr(index)?;
        if v.is_negative() {
            return Err(BcError::Runtime(
                "array index must be non-negative".to_string(),
            ));
        }
        v.to_usize_trunc()
            .ok_or_else(|| BcError::Runtime("array index out of range".to_string()))
    }

    fn read_lvalue(&mut self, lv: &LValue) -> Result<BcNum> {
        match lv {
            LValue::Var(name) => Ok(self.env.get_scalar(name)),
            LValue::ArrayElem { name, index } => {
                let idx = self.eval_array_index(index)?;
                Ok(self.env.get_array_elem(name, idx))
            }
            LValue::Special(sv) => Ok(match sv {
                SpecialVar::Scale => BcNum::from_usize(self.env.scale),
                SpecialVar::Ibase => BcNum::from_u64(self.env.ibase as u64),
                SpecialVar::Obase => BcNum::from_u64(self.env.obase as u64),
                SpecialVar::Last => self.env.last.clone(),
            }),
        }
    }

    fn write_lvalue(&mut self, lv: &LValue, val: BcNum) -> Result<()> {
        match lv {
            LValue::Var(name) => {
                self.env.set_scalar(name, val);
                Ok(())
            }
            LValue::ArrayElem { name, index } => {
                let idx = self.eval_array_index(index)?;
                self.env.set_array_elem(name, idx, val);
                Ok(())
            }
            LValue::Special(sv) => match sv {
                SpecialVar::Scale => self.env.set_scale(&val),
                SpecialVar::Ibase => self.env.set_ibase(&val),
                SpecialVar::Obase => self.env.set_obase(&val),
                SpecialVar::Last => {
                    self.env.last = val;
                    Ok(())
                }
            },
        }
    }

    fn eval_call(&mut self, name: &str, args: &[CallArg]) -> Result<BcNum> {
        // User-defined functions take precedence (allows POSIX override of e.g. s/c/l/e/a/j)
        if let Some(func) = self.env.get_function(name) {
            return self.call_user_function(func, args);
        }

        // Builtin scientific / financial / POSIX mathlib functions
        if stdlib::is_builtin(name) {
            let mut eval_args = Vec::with_capacity(args.len());
            for a in args {
                match a {
                    CallArg::Expr(e) => eval_args.push(EvalArg::Scalar(self.eval_expr(e)?)),
                    CallArg::Array(arr_name) => {
                        let map = self
                            .env
                            .get_array_handle(arr_name)
                            .map(|h| h.borrow().clone())
                            .unwrap_or_default();
                        eval_args.push(EvalArg::Array(map));
                    }
                }
            }
            return stdlib::call_builtin(name, &eval_args, self.env.scale, self.cancel);
        }

        Err(BcError::Runtime(format!("undefined function '{name}'")))
    }

    fn call_user_function(&mut self, func: UserFunction, args: &[CallArg]) -> Result<BcNum> {
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(BcError::Runtime(format!(
                "maximum recursion depth ({MAX_CALL_DEPTH}) exceeded in '{}'",
                func.name
            )));
        }
        if args.len() != func.params.len() {
            return Err(BcError::Runtime(format!(
                "function '{}' expects {} argument(s), got {}",
                func.name,
                func.params.len(),
                args.len()
            )));
        }

        // Evaluate all arguments in the caller's scope before pushing the new frame
        enum BoundArg {
            Scalar(String, BcNum),
            ArrayVal(String, BTreeMap<usize, BcNum>),
            ArrayRef(String, crate::runtime::env::ArrayHandle),
        }

        let mut bound = Vec::with_capacity(args.len());
        for (param, arg) in func.params.iter().zip(args.iter()) {
            match (param, arg) {
                (Param::Scalar(pname), CallArg::Expr(e)) => {
                    let v = self.eval_expr(e)?;
                    bound.push(BoundArg::Scalar(pname.clone(), v));
                }
                (Param::ArrayByVal(pname), CallArg::Array(aname)) => {
                    let map = self
                        .env
                        .get_array_handle(aname)
                        .map(|h| h.borrow().clone())
                        .unwrap_or_default();
                    bound.push(BoundArg::ArrayVal(pname.clone(), map));
                }
                (Param::ArrayByRef(pname), CallArg::Array(aname)) => {
                    let handle = self.env.get_or_create_array_handle(aname);
                    bound.push(BoundArg::ArrayRef(pname.clone(), handle));
                }
                (Param::Scalar(pname), CallArg::Array(_)) => {
                    return Err(BcError::Runtime(format!(
                        "function '{}': parameter '{pname}' expects a scalar, got an array",
                        func.name
                    )));
                }
                (Param::ArrayByVal(pname) | Param::ArrayByRef(pname), CallArg::Expr(_)) => {
                    return Err(BcError::Runtime(format!(
                        "function '{}': parameter '{pname}[]' expects an array",
                        func.name
                    )));
                }
            }
        }

        // Push dynamic scope bindings (params + autos)
        let mut pushed_scalars = Vec::new();
        let mut pushed_arrays = Vec::new();

        for b in bound {
            match b {
                BoundArg::Scalar(n, v) => {
                    self.env.push_scalar(&n, v);
                    pushed_scalars.push(n);
                }
                BoundArg::ArrayVal(n, m) => {
                    self.env.push_array_by_val(&n, m);
                    pushed_arrays.push(n);
                }
                BoundArg::ArrayRef(n, h) => {
                    self.env.push_array_by_ref(&n, h);
                    pushed_arrays.push(n);
                }
            }
        }
        for auto in &func.autos {
            match auto {
                AutoVar::Scalar(n) => {
                    self.env.push_scalar(n, BcNum::zero());
                    pushed_scalars.push(n.clone());
                }
                AutoVar::Array(n) => {
                    self.env.push_array_by_val(n, BTreeMap::new());
                    pushed_arrays.push(n.clone());
                }
            }
        }

        self.call_depth += 1;
        let mut result = Ok(BcNum::zero());
        for stmt in &func.body {
            match self.exec_stmt(stmt) {
                Ok(Flow::None) => {}
                Ok(Flow::Return(val_opt)) => {
                    result = Ok(val_opt.unwrap_or_else(BcNum::zero));
                    break;
                }
                Ok(Flow::Break) => {
                    result = Err(BcError::Runtime("'break' outside of loop".to_string()));
                    break;
                }
                Ok(Flow::Continue) => {
                    result = Err(BcError::Runtime("'continue' outside of loop".to_string()));
                    break;
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.call_depth -= 1;

        // Always unwind dynamic scope bindings in reverse order (even on error / Ctrl+C!)
        for n in pushed_scalars.into_iter().rev() {
            self.env.pop_scalar(&n);
        }
        for n in pushed_arrays.into_iter().rev() {
            self.env.pop_array(&n);
        }

        result
    }
}

fn bool_num(b: bool) -> BcNum {
    if b { BcNum::one() } else { BcNum::zero() }
}

fn unescape_print_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some('q') | Some('"') => out.push('"'),
                Some('a') => out.push('\x07'),
                Some('b') => out.push('\x08'),
                Some('f') => out.push('\x0c'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

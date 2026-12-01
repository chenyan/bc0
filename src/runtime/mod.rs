pub mod env;
pub mod eval;

use crate::error::Result;
use crate::lang::parser;
use crate::runtime::env::{Env, MemorySnapshot};
use crate::runtime::eval::{EvalOutput, Evaluator};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Top-level `bc0` execution engine holding persistent session state.
pub struct Engine {
    pub env: Env,
    cancel: Arc<AtomicBool>,
    initial_scale: usize,
}

impl Engine {
    pub fn new(initial_scale: usize, posix: bool) -> Self {
        Self {
            env: Env::new(initial_scale, posix),
            cancel: Arc::new(AtomicBool::new(false)),
            initial_scale,
        }
    }

    pub fn cancel_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    pub fn reset(&mut self) {
        self.env.reset(self.initial_scale);
    }

    pub fn eval_str(&mut self, input: &str) -> Result<EvalOutput> {
        self.cancel.store(false, Ordering::Relaxed);
        let stmts = parser::parse(input, self.env.posix)?;
        let mut evaluator = Evaluator::new(&mut self.env, &self.cancel);
        evaluator.exec_program(&stmts)?;
        Ok(evaluator.output)
    }

    pub fn inspect_memory(&self) -> MemorySnapshot {
        self.env.inspect_memory()
    }
}

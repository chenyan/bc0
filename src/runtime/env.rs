use crate::error::{BcError, Result};
use crate::lang::ast::{AutoVar, Param, Stmt};
use crate::number::BcNum;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub type ArrayHandle = Rc<RefCell<BTreeMap<usize, BcNum>>>;

#[derive(Debug, Clone)]
pub struct UserFunction {
    pub name: String,
    pub is_void: bool,
    pub params: Vec<Param>,
    pub autos: Vec<AutoVar>,
    pub body: Vec<Stmt>,
    pub source_preview: String,
}

#[derive(Debug, Clone)]
pub struct ScalarInfo {
    pub name: String,
    pub value: BcNum,
}

#[derive(Debug, Clone)]
pub struct ArrayInfo {
    pub name: String,
    pub elements: BTreeMap<usize, BcNum>,
}

#[derive(Debug, Clone)]
pub struct UserFnInfo {
    pub name: String,
    pub signature: String,
    pub is_void: bool,
    pub param_count: usize,
}

#[derive(Debug, Clone)]
pub struct MemorySnapshot {
    pub scalars: Vec<ScalarInfo>,
    pub arrays: Vec<ArrayInfo>,
    pub user_functions: Vec<UserFnInfo>,
    pub scale: usize,
    pub ibase: u32,
    pub obase: u32,
    pub last: BcNum,
}

/// Dynamic-scoping runtime environment for POSIX `bc`.
///
/// Each scalar and array name holds a stack of values so function parameters and
/// `auto` local variables shadow outer bindings dynamically and restore them on return.
#[derive(Debug)]
pub struct Env {
    scalars: BTreeMap<String, Vec<BcNum>>,
    arrays: BTreeMap<String, Vec<ArrayHandle>>,
    user_functions: BTreeMap<String, UserFunction>,
    pub scale: usize,
    pub ibase: u32,
    pub obase: u32,
    pub last: BcNum,
    pub posix: bool,
}

impl Env {
    pub fn new(initial_scale: usize, posix: bool) -> Self {
        Self {
            scalars: BTreeMap::new(),
            arrays: BTreeMap::new(),
            user_functions: BTreeMap::new(),
            scale: initial_scale,
            ibase: 10,
            obase: 10,
            last: BcNum::zero(),
            posix,
        }
    }

    pub fn reset(&mut self, initial_scale: usize) {
        self.scalars.clear();
        self.arrays.clear();
        self.user_functions.clear();
        self.scale = initial_scale;
        self.ibase = 10;
        self.obase = 10;
        self.last = BcNum::zero();
    }

    // ---- Scalars ----

    pub fn get_scalar(&self, name: &str) -> BcNum {
        self.scalars
            .get(name)
            .and_then(|stack| stack.last())
            .cloned()
            .unwrap_or_else(BcNum::zero)
    }

    pub fn set_scalar(&mut self, name: &str, value: BcNum) {
        if let Some(stack) = self.scalars.get_mut(name)
            && let Some(top) = stack.last_mut()
        {
            *top = value;
            return;
        }
        self.scalars.insert(name.to_string(), vec![value]);
    }

    pub fn push_scalar(&mut self, name: &str, value: BcNum) {
        self.scalars
            .entry(name.to_string())
            .or_default()
            .push(value);
    }

    pub fn pop_scalar(&mut self, name: &str) {
        if let Some(stack) = self.scalars.get_mut(name) {
            stack.pop();
            if stack.is_empty() {
                self.scalars.remove(name);
            }
        }
    }

    // ---- Arrays ----

    pub fn get_array_handle(&self, name: &str) -> Option<ArrayHandle> {
        self.arrays.get(name).and_then(|s| s.last()).cloned()
    }

    pub fn get_or_create_array_handle(&mut self, name: &str) -> ArrayHandle {
        if let Some(h) = self.get_array_handle(name) {
            return h;
        }
        let h = Rc::new(RefCell::new(BTreeMap::new()));
        self.arrays.insert(name.to_string(), vec![Rc::clone(&h)]);
        h
    }

    pub fn get_array_elem(&self, name: &str, idx: usize) -> BcNum {
        self.get_array_handle(name)
            .and_then(|h| h.borrow().get(&idx).cloned())
            .unwrap_or_else(BcNum::zero)
    }

    pub fn set_array_elem(&mut self, name: &str, idx: usize, value: BcNum) {
        let handle = self.get_or_create_array_handle(name);
        handle.borrow_mut().insert(idx, value);
    }

    pub fn push_array_by_val(&mut self, name: &str, map: BTreeMap<usize, BcNum>) {
        let h = Rc::new(RefCell::new(map));
        self.arrays.entry(name.to_string()).or_default().push(h);
    }

    pub fn push_array_by_ref(&mut self, name: &str, handle: ArrayHandle) {
        self.arrays
            .entry(name.to_string())
            .or_default()
            .push(handle);
    }

    pub fn pop_array(&mut self, name: &str) {
        if let Some(stack) = self.arrays.get_mut(name) {
            stack.pop();
            if stack.is_empty() {
                self.arrays.remove(name);
            }
        }
    }

    // ---- Special registers ----

    pub fn set_scale(&mut self, v: &BcNum) -> Result<()> {
        if v.is_negative() {
            return Err(BcError::Runtime("scale must be non-negative".to_string()));
        }
        let s = v
            .to_usize_trunc()
            .ok_or_else(|| BcError::Runtime("scale value out of range".to_string()))?;
        self.scale = s;
        Ok(())
    }

    pub fn set_ibase(&mut self, v: &BcNum) -> Result<()> {
        let b = v
            .to_u32_trunc()
            .ok_or_else(|| BcError::Runtime("ibase must be between 2 and 16".to_string()))?;
        if !(2..=16).contains(&b) {
            return Err(BcError::Runtime(format!(
                "ibase must be between 2 and 16 (got {b})"
            )));
        }
        self.ibase = b;
        Ok(())
    }

    pub fn set_obase(&mut self, v: &BcNum) -> Result<()> {
        let b = v
            .to_u32_trunc()
            .ok_or_else(|| BcError::Runtime("obase must be >= 2".to_string()))?;
        if b < 2 {
            return Err(BcError::Runtime(format!("obase must be >= 2 (got {b})")));
        }
        self.obase = b;
        Ok(())
    }

    // ---- User functions ----

    pub fn define_function(&mut self, func: UserFunction) {
        self.user_functions.insert(func.name.clone(), func);
    }

    pub fn get_function(&self, name: &str) -> Option<UserFunction> {
        self.user_functions.get(name).cloned()
    }

    // ---- Introspection ----

    pub fn inspect_memory(&self) -> MemorySnapshot {
        let scalars = self
            .scalars
            .iter()
            .filter_map(|(name, stack)| {
                stack.last().map(|v| ScalarInfo {
                    name: name.clone(),
                    value: v.clone(),
                })
            })
            .collect();

        let arrays = self
            .arrays
            .iter()
            .filter_map(|(name, stack)| {
                stack.last().map(|h| ArrayInfo {
                    name: name.clone(),
                    elements: h.borrow().clone(),
                })
            })
            .collect();

        let user_functions = self
            .user_functions
            .values()
            .map(|f| UserFnInfo {
                name: f.name.clone(),
                signature: f.source_preview.clone(),
                is_void: f.is_void,
                param_count: f.params.len(),
            })
            .collect();

        MemorySnapshot {
            scalars,
            arrays,
            user_functions,
            scale: self.scale,
            ibase: self.ibase,
            obase: self.obase,
            last: self.last.clone(),
        }
    }

    pub fn var_count(&self) -> usize {
        self.scalars.len() + self.arrays.len()
    }
}

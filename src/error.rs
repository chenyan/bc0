use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BcError {
    #[error("Lex error at {span}: {message}")]
    Lex { span: Span, message: String },

    #[error("Syntax error at {span}: {message}")]
    Parse { span: Span, message: String },

    #[error("Incomplete input")]
    Incomplete,

    #[error("Runtime error: {0}")]
    Runtime(String),

    #[error("Math error: {0}")]
    Math(String),

    #[error("Division by zero")]
    DivisionByZero,

    #[error("Interrupted")]
    Interrupted,

    #[error("Quit")]
    Quit,
}

pub type Result<T> = std::result::Result<T, BcError>;

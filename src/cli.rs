use clap::Parser;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "bc0",
    version,
    about = "Modern POSIX bc rewrite with default scale=5, scientific & financial functions, and inline TUI"
)]
pub struct Cli {
    /// bc script files to execute sequentially
    pub files: Vec<PathBuf>,

    /// Evaluate expression(s) directly and print results
    #[arg(short = 'e', long = "eval")]
    pub eval: Vec<String>,

    /// Initial decimal scale (default: 5; or 20 with -l if --scale not given)
    #[arg(short = 's', long = "scale")]
    pub scale: Option<usize>,

    /// Use standard POSIX bc default scale (0)
    #[arg(long = "standard")]
    pub standard: bool,

    /// POSIX mathlib compatibility flag (sets default scale to 20 unless --scale is specified)
    #[arg(short = 'l', long = "mathlib")]
    pub mathlib: bool,

    /// Strict POSIX mode (disallow GNU extensions such as long identifiers, else, &&, ||, !)
    #[arg(long = "posix")]
    pub posix: bool,

    /// Disable inline TUI even when attached to a TTY
    #[arg(long = "no-tui")]
    pub no_tui: bool,

    /// Path to history JSONL file
    #[arg(long = "history-file")]
    pub history_file: Option<PathBuf>,

    /// Disable reading and writing history file
    #[arg(long = "no-history")]
    pub no_history: bool,
}

impl Cli {
    pub fn initial_scale(&self) -> usize {
        if let Some(s) = self.scale {
            s
        } else if self.standard {
            0
        } else if self.mathlib {
            20
        } else {
            5
        }
    }
}

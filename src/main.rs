use bc0::cli::Cli;
use bc0::error::BcError;
use bc0::history::HistoryManager;
use bc0::runtime::Engine;
use bc0::tui;
use clap::Parser;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let initial_scale = cli.initial_scale();
    let mut engine = Engine::new(initial_scale, cli.posix);

    // 1. Execute `-e / --eval` expressions if provided
    if !cli.eval.is_empty() {
        for expr in &cli.eval {
            if let Err(code) = eval_and_print(&mut engine, expr) {
                return code;
            }
        }
        return ExitCode::SUCCESS;
    }

    // 2. Execute script file arguments sequentially
    if !cli.files.is_empty() {
        for path in &cli.files {
            match fs::read_to_string(path) {
                Ok(content) => {
                    if let Err(code) = eval_and_print(&mut engine, &content) {
                        return code;
                    }
                }
                Err(err) => {
                    eprintln!("bc0: {}: {err}", path.display());
                    return ExitCode::FAILURE;
                }
            }
        }
        // If stdin is also piped, keep reading it; otherwise finish after files.
        if io::stdin().is_terminal() {
            return ExitCode::SUCCESS;
        }
    }

    // 3. Interactive Inline TUI vs Non-interactive / Plain REPL mode
    let is_tty = io::stdin().is_terminal() && io::stdout().is_terminal();
    if is_tty && !cli.no_tui {
        let history_path = if cli.no_history {
            None
        } else {
            cli.history_file.clone().or_else(HistoryManager::default_path)
        };
        let history = HistoryManager::load(history_path);
        if let Err(err) = tui::run_inline_tui(engine, history) {
            eprintln!("bc0: terminal error: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    if !is_tty {
        // Pipe / batch execution: read all of stdin cleanly (supports multiline scripts)
        let mut buf = String::new();
        if let Err(err) = io::stdin().read_to_string(&mut buf) {
            eprintln!("bc0: read error: {err}");
            return ExitCode::FAILURE;
        }
        match eval_and_print(&mut engine, &buf) {
            Ok(()) => ExitCode::SUCCESS,
            Err(code) => code,
        }
    } else {
        // `--no-tui` plain line-by-line REPL
        run_plain_repl(engine)
    }
}

fn eval_and_print(engine: &mut Engine, input: &str) -> Result<(), ExitCode> {
    match engine.eval_str(input) {
        Ok(out) => {
            if !out.raw_stdout.is_empty() {
                print!("{}", out.raw_stdout);
                let _ = io::stdout().flush();
            }
            Ok(())
        }
        Err(BcError::Quit) => Err(ExitCode::SUCCESS),
        Err(err) => {
            eprintln!("bc0: {err}");
            Err(ExitCode::FAILURE)
        }
    }
}

fn run_plain_repl(mut engine: Engine) -> ExitCode {
    let stdin = io::stdin();
    let mut pending = String::new();
    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        if !pending.is_empty() {
            pending.push('\n');
        }
        pending.push_str(&line);
        match engine.eval_str(&pending) {
            Ok(out) => {
                if !out.raw_stdout.is_empty() {
                    print!("{}", out.raw_stdout);
                    let _ = io::stdout().flush();
                }
                pending.clear();
            }
            Err(BcError::Incomplete) => continue,
            Err(BcError::Quit) => return ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("bc0: {err}");
                pending.clear();
            }
        }
    }
    ExitCode::SUCCESS
}

pub mod app;
pub mod completion;
pub mod editor;
pub mod fuzzy;

use crate::history::HistoryManager;
use crate::runtime::Engine;
use crate::tui::app::{App, AppAction};
use crossterm::cursor::MoveTo;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{self, Clear, ClearType};
use ratatui::backend::CrosstermBackend;
use ratatui::widgets::Paragraph;
use ratatui::{Terminal, TerminalOptions, Viewport};
use std::io::{self, Write};
use std::time::Duration;

struct RawModeGuard;

impl RawModeGuard {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

/// Run the modern non-fullscreen Inline TUI REPL using Ratatui's `Viewport::Inline`.
pub fn run_inline_tui(engine: Engine, history: HistoryManager) -> io::Result<()> {
    let initial_scale = engine.env.scale;
    // Print a compact, unobtrusive banner into normal terminal scrollback
    println!(
        "bc0 {} — POSIX bc (scale={}, 内嵌科学/金融函数) | Tab:补全 Ctrl+R:历史 Ctrl+V/F2:变量 F1:帮助",
        env!("CARGO_PKG_VERSION"),
        initial_scale
    );

    let _raw_guard = RawModeGuard::enter()?;
    let mut app = App::new(engine, history);

    let (_, term_h) = terminal::size().unwrap_or((80, 24));
    let mut current_height = app.desired_height(term_h);
    let mut terminal = create_inline_terminal(current_height)?;
    let mut last_viewport_y: u16 = 0;

    loop {
        let (_, term_h) = terminal::size().unwrap_or((80, 24));
        let desired = app.desired_height(term_h);
        if desired != current_height {
            // Cleanly resize the inline viewport in place without entering alternate screen
            clear_from_row(last_viewport_y)?;
            current_height = desired;
            terminal = create_inline_terminal(current_height)?;
        }

        let completed = terminal.draw(|frame| {
            last_viewport_y = frame.area().y;
            app.render(frame);
        })?;
        last_viewport_y = completed.area.y;

        if event::poll(Duration::from_millis(50))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind == KeyEventKind::Release {
                continue;
            }
            match app.handle_key(key) {
                AppAction::Continue => {}
                AppAction::Commit(block) => {
                    let count = block.lines.len() as u16;
                    if count > 0 {
                        terminal.insert_before(count, |buf| {
                            let area = buf.area;
                            let widget = Paragraph::new(block.lines);
                            ratatui::widgets::Widget::render(widget, area, buf);
                        })?;
                    }
                }
                AppAction::Quit => break,
            }
        }
    }

    // Leave all committed history intact in scrollback and erase only the inline prompt area
    clear_from_row(last_viewport_y)?;
    Ok(())
}

fn create_inline_terminal(height: u16) -> io::Result<Terminal<CrosstermBackend<io::Stdout>>> {
    let backend = CrosstermBackend::new(io::stdout());
    Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(height),
        },
    )
}

fn clear_from_row(row: u16) -> io::Result<()> {
    let mut stdout = io::stdout();
    execute!(stdout, MoveTo(0, row), Clear(ClearType::FromCursorDown))?;
    stdout.flush()
}

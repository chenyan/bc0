use crate::error::BcError;
use crate::history::{HistoryEntry, HistoryManager};
use crate::runtime::Engine;
use crate::runtime::env::MemorySnapshot;
use crate::stdlib::{BUILTINS, FnCategory};
use crate::tui::completion::{CompletionItem, CompletionKind, compute_completions};
use crate::tui::editor::{Editor, highlight_bc_line};
use crate::tui::fuzzy::fuzzy_score;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Completion {
        start_char: usize,
        end_char: usize,
        items: Vec<CompletionItem>,
        selected: usize,
    },
    History {
        query: String,
        session_only: bool,
        selected: usize,
    },
    Vars {
        filter: String,
        tab: VarTab,
        selected: usize,
        expanded_array: Option<String>,
    },
    Funcs {
        filter: String,
        category: FuncFilter,
        selected: usize,
    },
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarTab {
    All,
    Scalars,
    Arrays,
    Functions,
}

impl VarTab {
    fn next(self) -> Self {
        match self {
            VarTab::All => VarTab::Scalars,
            VarTab::Scalars => VarTab::Arrays,
            VarTab::Arrays => VarTab::Functions,
            VarTab::Functions => VarTab::All,
        }
    }

    fn label(self) -> &'static str {
        match self {
            VarTab::All => "All",
            VarTab::Scalars => "Scalars",
            VarTab::Arrays => "Arrays",
            VarTab::Functions => "Functions",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncFilter {
    All,
    Posix,
    Math,
    Stats,
    Financial,
    User,
}

impl FuncFilter {
    fn next(self) -> Self {
        match self {
            FuncFilter::All => FuncFilter::Posix,
            FuncFilter::Posix => FuncFilter::Math,
            FuncFilter::Math => FuncFilter::Stats,
            FuncFilter::Stats => FuncFilter::Financial,
            FuncFilter::Financial => FuncFilter::User,
            FuncFilter::User => FuncFilter::All,
        }
    }

    fn label(self) -> &'static str {
        match self {
            FuncFilter::All => "All",
            FuncFilter::Posix => "POSIX",
            FuncFilter::Math => "Math",
            FuncFilter::Stats => "Stats",
            FuncFilter::Financial => "Financial",
            FuncFilter::User => "User",
        }
    }
}

/// Lines to commit into the terminal's normal scrollback buffer above the inline viewport.
#[derive(Debug, Clone)]
pub struct CommittedBlock {
    pub lines: Vec<Line<'static>>,
}

pub enum AppAction {
    Continue,
    Commit(CommittedBlock),
    Quit,
}

pub struct App {
    pub engine: Engine,
    pub history: HistoryManager,
    pub editor: Editor,
    pub mode: Mode,
    pub status_msg: Option<String>,
}

impl App {
    pub fn new(engine: Engine, history: HistoryManager) -> Self {
        Self {
            engine,
            history,
            editor: Editor::new(),
            mode: Mode::Normal,
            status_msg: None,
        }
    }

    /// Desired height of the inline Ratatui viewport for the current UI state.
    pub fn desired_height(&self, max_term_height: u16) -> u16 {
        let editor_rows = (self.editor.line_count() as u16).clamp(1, 5);
        let desired = match &self.mode {
            Mode::Normal => editor_rows + 2, // separator + editor + status bar
            Mode::Completion { items, .. } => {
                let rows = (items.len() as u16).clamp(1, 6);
                editor_rows + rows + 4 // separator + editor + popup(rows+2) + status bar
            }
            Mode::History { .. } | Mode::Vars { .. } | Mode::Funcs { .. } => 14,
            Mode::Help => 13,
        };
        let cap = (max_term_height.saturating_sub(2)).clamp(3, 18);
        desired.min(cap).max(3)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        self.status_msg = None;
        match self.mode.clone() {
            Mode::Normal => self.handle_key_normal(key),
            Mode::Completion { .. } => self.handle_key_completion(key),
            Mode::History { .. } => self.handle_key_history(key),
            Mode::Vars { .. } => self.handle_key_vars(key),
            Mode::Funcs { .. } => self.handle_key_funcs(key),
            Mode::Help => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q'))
                    || key.code == KeyCode::F(1)
                {
                    self.mode = Mode::Normal;
                }
                AppAction::Continue
            }
        }
    }

    fn handle_key_normal(&mut self, key: KeyEvent) -> AppAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            // Exit on Ctrl+D when buffer is empty
            KeyCode::Char('d') if ctrl => {
                if self.editor.is_empty() {
                    return AppAction::Quit;
                }
                self.editor.delete();
                AppAction::Continue
            }
            // Clear current input on Ctrl+C
            KeyCode::Char('c') if ctrl => {
                if !self.editor.is_empty() {
                    self.editor.clear();
                    self.status_msg = Some("已清空当前输入 (空行按 Ctrl+D 退出)".to_string());
                } else {
                    self.status_msg = Some("提示: 按 Ctrl+D 或输入 quit 退出 bc0".to_string());
                }
                AppAction::Continue
            }
            // Open History Explorer (Ctrl+R)
            KeyCode::Char('r') if ctrl => {
                self.mode = Mode::History {
                    query: String::new(),
                    session_only: false,
                    selected: 0,
                };
                AppAction::Continue
            }
            // Open Variables Inspector (Ctrl+V / Alt+V / F2)
            KeyCode::Char('v') if ctrl || alt => {
                self.open_vars(String::new());
                AppAction::Continue
            }
            KeyCode::F(2) => {
                self.open_vars(String::new());
                AppAction::Continue
            }
            // Open Functions Browser (Alt+F / F3)
            KeyCode::Char('f') if alt => {
                self.open_funcs(String::new(), FuncFilter::All);
                AppAction::Continue
            }
            KeyCode::F(3) => {
                self.open_funcs(String::new(), FuncFilter::All);
                AppAction::Continue
            }
            // Open Help (F1)
            KeyCode::F(1) => {
                self.mode = Mode::Help;
                AppAction::Continue
            }
            // Completion trigger (Tab)
            KeyCode::Tab => {
                self.trigger_completion();
                AppAction::Continue
            }
            // Shift+Enter or Alt+Enter inserts literal newline
            KeyCode::Enter if shift || alt => {
                self.editor.insert_char('\n');
                AppAction::Continue
            }
            // Enter: submit expression (or auto-continue multiline if incomplete)
            KeyCode::Enter => self.submit_editor(),
            // History navigation / multiline movement
            KeyCode::Up => {
                self.editor.move_up_or_history(self.history.entries());
                AppAction::Continue
            }
            KeyCode::Down => {
                self.editor.move_down_or_history(self.history.entries());
                AppAction::Continue
            }
            // Cursor & line editing
            KeyCode::Left => {
                self.editor.move_left();
                AppAction::Continue
            }
            KeyCode::Right => {
                self.editor.move_right();
                AppAction::Continue
            }
            KeyCode::Home => {
                self.editor.move_home();
                AppAction::Continue
            }
            KeyCode::End => {
                self.editor.move_end();
                AppAction::Continue
            }
            KeyCode::Char('a') if ctrl => {
                self.editor.move_home();
                AppAction::Continue
            }
            KeyCode::Char('e') if ctrl => {
                self.editor.move_end();
                AppAction::Continue
            }
            KeyCode::Char('u') if ctrl => {
                self.editor.delete_to_line_start();
                AppAction::Continue
            }
            KeyCode::Char('k') if ctrl => {
                self.editor.delete_to_line_end();
                AppAction::Continue
            }
            KeyCode::Char('w') if ctrl => {
                self.editor.delete_word_back();
                AppAction::Continue
            }
            KeyCode::Backspace => {
                self.editor.backspace();
                AppAction::Continue
            }
            KeyCode::Delete => {
                self.editor.delete();
                AppAction::Continue
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.editor.insert_char(c);
                AppAction::Continue
            }
            _ => AppAction::Continue,
        }
    }

    fn trigger_completion(&mut self) {
        let snap = self.engine.inspect_memory();
        let res = compute_completions(self.editor.text(), self.editor.cursor_char_idx(), &snap);
        if res.items.is_empty() {
            self.status_msg = Some("无匹配补全项".to_string());
            return;
        }
        if res.items.len() == 1 {
            self.apply_completion(res.start_char, res.end_char, &res.items[0]);
            return;
        }
        self.mode = Mode::Completion {
            start_char: res.start_char,
            end_char: res.end_char,
            items: res.items,
            selected: 0,
        };
    }

    fn refresh_completion(&mut self) {
        let snap = self.engine.inspect_memory();
        let res = compute_completions(self.editor.text(), self.editor.cursor_char_idx(), &snap);
        if res.items.is_empty() {
            self.mode = Mode::Normal;
        } else {
            self.mode = Mode::Completion {
                start_char: res.start_char,
                end_char: res.end_char,
                items: res.items,
                selected: 0,
            };
        }
    }

    fn apply_completion(&mut self, start: usize, end: usize, item: &CompletionItem) {
        self.editor.replace_range(start, end, &item.insert_text);
        for _ in 0..item.cursor_back {
            self.editor.move_left();
        }
        self.mode = Mode::Normal;
    }

    fn handle_key_completion(&mut self, key: KeyEvent) -> AppAction {
        let Mode::Completion {
            start_char,
            end_char,
            items,
            selected,
        } = self.mode.clone()
        else {
            return AppAction::Continue;
        };

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
            }
            KeyCode::Up | KeyCode::BackTab => {
                let next = if selected == 0 {
                    items.len().saturating_sub(1)
                } else {
                    selected - 1
                };
                self.mode = Mode::Completion {
                    start_char,
                    end_char,
                    items,
                    selected: next,
                };
            }
            KeyCode::Down | KeyCode::Tab => {
                let next = if selected + 1 >= items.len() {
                    0
                } else {
                    selected + 1
                };
                self.mode = Mode::Completion {
                    start_char,
                    end_char,
                    items,
                    selected: next,
                };
            }
            KeyCode::Enter => {
                if let Some(item) = items.get(selected) {
                    self.apply_completion(start_char, end_char, item);
                } else {
                    self.mode = Mode::Normal;
                }
            }
            KeyCode::Backspace => {
                self.editor.backspace();
                self.refresh_completion();
            }
            KeyCode::Char(c) if !ctrl => {
                self.editor.insert_char(c);
                if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == ':' {
                    self.refresh_completion();
                } else {
                    self.mode = Mode::Normal;
                }
            }
            _ => {
                self.mode = Mode::Normal;
                return self.handle_key_normal(key);
            }
        }
        AppAction::Continue
    }

    fn handle_key_history(&mut self, key: KeyEvent) -> AppAction {
        let Mode::History {
            mut query,
            mut session_only,
            mut selected,
        } = self.mode.clone()
        else {
            return AppAction::Continue;
        };

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let matches: Vec<HistoryEntry> = self
            .history
            .search(&query, session_only)
            .into_iter()
            .cloned()
            .collect();

        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
            }
            KeyCode::Char('c') if ctrl => {
                self.mode = Mode::Normal;
            }
            KeyCode::Tab => {
                session_only = !session_only;
                selected = 0;
                self.mode = Mode::History {
                    query,
                    session_only,
                    selected,
                };
            }
            KeyCode::Up => {
                if !matches.is_empty() {
                    selected = selected.saturating_sub(1);
                }
                self.mode = Mode::History {
                    query,
                    session_only,
                    selected,
                };
            }
            KeyCode::Down => {
                if !matches.is_empty() && selected + 1 < matches.len() {
                    selected += 1;
                }
                self.mode = Mode::History {
                    query,
                    session_only,
                    selected,
                };
            }
            KeyCode::Enter => {
                if let Some(entry) = matches.get(selected) {
                    self.editor.set_text(entry.expression.clone());
                }
                self.mode = Mode::Normal;
            }
            // Ctrl+Y: insert selected history result at editor cursor
            KeyCode::Char('y') if ctrl => {
                if let Some(entry) = matches.get(selected)
                    && let Some(ref res) = entry.result
                {
                    self.editor.insert_str(res);
                    self.status_msg = Some(format!("已插入历史结果: {res}"));
                } else {
                    self.status_msg = Some("该历史条目无计算结果".to_string());
                }
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                query.pop();
                selected = 0;
                self.mode = Mode::History {
                    query,
                    session_only,
                    selected,
                };
            }
            KeyCode::Char(c) if !ctrl => {
                query.push(c);
                selected = 0;
                self.mode = Mode::History {
                    query,
                    session_only,
                    selected,
                };
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn open_vars(&mut self, filter: String) {
        self.mode = Mode::Vars {
            filter,
            tab: VarTab::All,
            selected: 0,
            expanded_array: None,
        };
    }

    fn handle_key_vars(&mut self, key: KeyEvent) -> AppAction {
        let Mode::Vars {
            mut filter,
            mut tab,
            mut selected,
            mut expanded_array,
        } = self.mode.clone()
        else {
            return AppAction::Continue;
        };

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let snap = self.engine.inspect_memory();
        let rows = build_var_rows(&snap, &filter, tab);

        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
            }
            KeyCode::Char('c') if ctrl => {
                self.mode = Mode::Normal;
            }
            KeyCode::Tab => {
                tab = tab.next();
                selected = 0;
                expanded_array = None;
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            KeyCode::Up => {
                selected = selected.saturating_sub(1);
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            KeyCode::Down => {
                if !rows.is_empty() && selected + 1 < rows.len() {
                    selected += 1;
                }
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            // Space toggles array element expansion
            KeyCode::Char(' ') => {
                if let Some(row) = rows.get(selected)
                    && row.is_array
                {
                    if expanded_array.as_deref() == Some(row.raw_name.as_str()) {
                        expanded_array = None;
                    } else {
                        expanded_array = Some(row.raw_name.clone());
                    }
                }
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            // Enter inserts variable/function name into editor
            KeyCode::Enter => {
                if let Some(row) = rows.get(selected) {
                    self.editor.insert_str(&row.insert_text);
                    if row.insert_text.ends_with("[]") || row.insert_text.ends_with("()") {
                        self.editor.move_left();
                    }
                }
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            KeyCode::Char(c) if !ctrl => {
                filter.push(c);
                selected = 0;
                self.mode = Mode::Vars {
                    filter,
                    tab,
                    selected,
                    expanded_array,
                };
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn open_funcs(&mut self, filter: String, category: FuncFilter) {
        self.mode = Mode::Funcs {
            filter,
            category,
            selected: 0,
        };
    }

    fn handle_key_funcs(&mut self, key: KeyEvent) -> AppAction {
        let Mode::Funcs {
            mut filter,
            mut category,
            mut selected,
        } = self.mode.clone()
        else {
            return AppAction::Continue;
        };

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let snap = self.engine.inspect_memory();
        let rows = build_func_rows(&snap, &filter, category);

        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
            }
            KeyCode::Char('c') if ctrl => {
                self.mode = Mode::Normal;
            }
            KeyCode::Tab => {
                category = category.next();
                selected = 0;
                self.mode = Mode::Funcs {
                    filter,
                    category,
                    selected,
                };
            }
            KeyCode::Up => {
                selected = selected.saturating_sub(1);
                self.mode = Mode::Funcs {
                    filter,
                    category,
                    selected,
                };
            }
            KeyCode::Down => {
                if !rows.is_empty() && selected + 1 < rows.len() {
                    selected += 1;
                }
                self.mode = Mode::Funcs {
                    filter,
                    category,
                    selected,
                };
            }
            KeyCode::Enter => {
                if let Some(row) = rows.get(selected) {
                    self.editor.insert_str(&row.insert_text);
                    if row.cursor_back > 0 {
                        for _ in 0..row.cursor_back {
                            self.editor.move_left();
                        }
                    }
                }
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
                self.mode = Mode::Funcs {
                    filter,
                    category,
                    selected,
                };
            }
            KeyCode::Char(c) if !ctrl => {
                filter.push(c);
                selected = 0;
                self.mode = Mode::Funcs {
                    filter,
                    category,
                    selected,
                };
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn submit_editor(&mut self) -> AppAction {
        let raw = self.editor.text().to_string();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.editor.clear();
            return AppAction::Continue;
        }

        // Check REPL meta commands (`:vars`, `:history`, `:funcs`, `:scale`, `:reset`, `:help`, `:quit`)
        if trimmed.starts_with(':') {
            return self.exec_meta_command(trimmed);
        }

        let scale_before = self.engine.env.scale;
        let ibase_before = self.engine.env.ibase;
        let obase_before = self.engine.env.obase;

        match self.engine.eval_str(&raw) {
            Ok(out) => {
                self.history.record(
                    raw.clone(),
                    out.last_result.clone(),
                    None,
                    scale_before,
                    ibase_before,
                    obase_before,
                );
                self.editor.clear();
                let block = format_committed_eval(&raw, &out.lines, None);
                AppAction::Commit(block)
            }
            Err(BcError::Incomplete) => {
                // Multiline continuation!
                self.editor.insert_char('\n');
                AppAction::Continue
            }
            Err(BcError::Quit) => AppAction::Quit,
            Err(err) => {
                let err_str = err.to_string();
                self.history.record(
                    raw.clone(),
                    None,
                    Some(err_str.clone()),
                    scale_before,
                    ibase_before,
                    obase_before,
                );
                self.editor.clear();
                let block = format_committed_eval(&raw, &[], Some(&err_str));
                AppAction::Commit(block)
            }
        }
    }

    fn exec_meta_command(&mut self, cmdline: &str) -> AppAction {
        let mut parts = cmdline.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("");
        let arg = parts.next().unwrap_or("").trim();

        match cmd {
            ":q" | ":quit" | ":exit" => AppAction::Quit,
            ":history" | ":h" => {
                self.editor.clear();
                if arg == "--print" {
                    let lines = self.render_static_history();
                    return AppAction::Commit(CommittedBlock { lines });
                }
                self.mode = Mode::History {
                    query: arg.to_string(),
                    session_only: false,
                    selected: 0,
                };
                AppAction::Continue
            }
            ":vars" | ":v" => {
                self.editor.clear();
                if arg == "--print" {
                    let lines = self.render_static_vars();
                    return AppAction::Commit(CommittedBlock { lines });
                }
                self.open_vars(arg.to_string());
                AppAction::Continue
            }
            ":funcs" | ":f" => {
                self.editor.clear();
                let (cat, filt) = match arg {
                    "posix" => (FuncFilter::Posix, String::new()),
                    "math" => (FuncFilter::Math, String::new()),
                    "stats" => (FuncFilter::Stats, String::new()),
                    "fin" | "financial" => (FuncFilter::Financial, String::new()),
                    "user" => (FuncFilter::User, String::new()),
                    other => (FuncFilter::All, other.to_string()),
                };
                self.open_funcs(filt, cat);
                AppAction::Continue
            }
            ":scale" => {
                self.editor.clear();
                if arg.is_empty() {
                    self.status_msg = Some(format!("当前 scale = {}", self.engine.env.scale));
                } else if let Ok(n) = arg.parse::<usize>() {
                    self.engine.env.scale = n;
                    self.status_msg = Some(format!("已设置 scale = {n}"));
                } else {
                    self.status_msg = Some(format!("无效的 scale 值: '{arg}'"));
                }
                AppAction::Continue
            }
            ":reset" => {
                self.editor.clear();
                self.engine.reset();
                self.status_msg = Some(format!(
                    "已重置本次会话内存 (scale = {})",
                    self.engine.env.scale
                ));
                AppAction::Continue
            }
            ":help" | ":?" => {
                self.editor.clear();
                self.mode = Mode::Help;
                AppAction::Continue
            }
            _ => {
                self.editor.clear();
                self.status_msg = Some(format!("未知元命令 '{cmd}'，输入 :help 查看帮助"));
                AppAction::Continue
            }
        }
    }

    fn render_static_vars(&self) -> Vec<Line<'static>> {
        let snap = self.engine.inspect_memory();
        let mut lines = vec![Line::from(Span::styled(
            format!(
                "── Memory Variables (scale={}, ibase={}, obase={}, last={}) ──",
                snap.scale,
                snap.ibase,
                snap.obase,
                snap.last.format_pretty()
            ),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))];
        for sc in &snap.scalars {
            lines.push(Line::from(vec![
                Span::styled(format!("  {:<14}", sc.name), Style::default().fg(Color::White)),
                Span::styled("Scalar  ", Style::default().fg(Color::Green)),
                Span::styled(
                    format!("scale={:<3} ", sc.value.scale()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(sc.value.format_pretty(), Style::default().fg(Color::Yellow)),
            ]));
        }
        for arr in &snap.arrays {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {:<14}", format!("{}[]", arr.name)),
                    Style::default().fg(Color::White),
                ),
                Span::styled("Array   ", Style::default().fg(Color::Blue)),
                Span::styled(
                    format!("len={:<5} ", arr.elements.len()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format_array_preview(&arr.elements, 6),
                    Style::default().fg(Color::Yellow),
                ),
            ]));
        }
        for uf in &snap.user_functions {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {:<14}", format!("{}()", uf.name)),
                    Style::default().fg(Color::White),
                ),
                Span::styled("UserFn  ", Style::default().fg(Color::Magenta)),
                Span::styled(uf.signature.clone(), Style::default().fg(Color::Cyan)),
            ]));
        }
        if lines.len() == 1 {
            lines.push(Line::from(Span::styled(
                "  (本次启动后尚未定义用户变量或函数)",
                Style::default().fg(Color::DarkGray),
            )));
        }
        lines
    }

    fn render_static_history(&self) -> Vec<Line<'static>> {
        let mut lines = vec![Line::from(Span::styled(
            "── Recent History ──",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))];
        let recent: Vec<_> = self.history.entries().iter().rev().take(15).collect();
        for e in recent.into_iter().rev() {
            let res = e
                .result
                .as_deref()
                .or(e.error.as_deref())
                .unwrap_or("(ok)");
            lines.push(Line::from(vec![
                Span::styled(format!("  #{:<4} ", e.id), Style::default().fg(Color::DarkGray)),
                Span::styled(
                    one_line_preview(&e.expression, 40),
                    Style::default().fg(Color::White),
                ),
                Span::styled("  │  ", Style::default().fg(Color::DarkGray)),
                Span::styled(res.to_string(), Style::default().fg(Color::Green)),
            ]));
        }
        lines
    }

    // ---- Ratatui Inline Rendering ----

    pub fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        match &self.mode {
            Mode::Normal => self.render_normal(frame, area),
            Mode::Completion {
                items, selected, ..
            } => self.render_with_completion(frame, area, items, *selected),
            Mode::History {
                query,
                session_only,
                selected,
            } => self.render_history_panel(frame, area, query, *session_only, *selected),
            Mode::Vars {
                filter,
                tab,
                selected,
                expanded_array,
            } => self.render_vars_panel(frame, area, filter, *tab, *selected, expanded_array.as_deref()),
            Mode::Funcs {
                filter,
                category,
                selected,
            } => self.render_funcs_panel(frame, area, filter, *category, *selected),
            Mode::Help => self.render_help_panel(frame, area),
        }
    }

    fn render_normal(&self, frame: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .split(area);

        self.render_separator(frame, chunks[0]);
        self.render_editor(frame, chunks[1]);
        self.render_status_bar(
            frame,
            chunks[2],
            "Tab:补全  Ctrl+R:历史  Ctrl+V/Alt+V/F2:变量  Alt+F/F3:函数  F1:帮助",
        );
    }

    fn render_with_completion(
        &self,
        frame: &mut Frame,
        area: Rect,
        items: &[CompletionItem],
        selected: usize,
    ) {
        let editor_rows = (self.editor.line_count() as u16).clamp(1, 4);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(editor_rows),
                Constraint::Min(3),
                Constraint::Length(1),
            ])
            .split(area);

        self.render_separator(frame, chunks[0]);
        self.render_editor(frame, chunks[1]);

        let max_visible = chunks[2].height.saturating_sub(2) as usize;
        let offset = if selected >= max_visible && max_visible > 0 {
            selected + 1 - max_visible
        } else {
            0
        };

        let rows: Vec<Row> = items
            .iter()
            .enumerate()
            .skip(offset)
            .take(max_visible.max(1))
            .map(|(idx, item)| {
                let is_sel = idx == selected;
                let badge_color = match item.kind {
                    CompletionKind::Var => Color::Green,
                    CompletionKind::Array => Color::Blue,
                    CompletionKind::UserFn => Color::Magenta,
                    CompletionKind::Builtin("fin") => Color::Yellow,
                    CompletionKind::Builtin(_) => Color::Cyan,
                    CompletionKind::Register => Color::LightBlue,
                    CompletionKind::Keyword => Color::LightMagenta,
                    CompletionKind::MetaCmd => Color::LightCyan,
                };
                let row_style = if is_sel {
                    Style::default()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                Row::new(vec![
                    Cell::from(if is_sel { "▸" } else { " " }),
                    Cell::from(Span::styled(
                        format!("[{}]", item.kind.badge()),
                        Style::default().fg(badge_color),
                    )),
                    Cell::from(Span::styled(
                        item.label.clone(),
                        Style::default().fg(Color::White),
                    )),
                    Cell::from(Span::styled(
                        item.detail.clone(),
                        Style::default().fg(Color::Cyan),
                    )),
                    Cell::from(Span::styled(
                        item.summary.clone(),
                        Style::default().fg(Color::Gray),
                    )),
                ])
                .style(row_style)
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(2),
                Constraint::Length(8),
                Constraint::Length(14),
                Constraint::Length(26),
                Constraint::Min(10),
            ],
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(Span::styled(
                    format!(" Completion ({}/{}) ", selected + 1, items.len()),
                    Style::default().fg(Color::Cyan),
                )),
        );
        frame.render_widget(table, chunks[2]);

        self.render_status_bar(
            frame,
            chunks[3],
            "↑↓/Tab:切换候选  Enter:确认补全  Esc:取消",
        );
    }

    fn render_history_panel(
        &self,
        frame: &mut Frame,
        area: Rect,
        query: &str,
        session_only: bool,
        selected: usize,
    ) {
        let matches = self.history.search(query, session_only);
        let scope_tag = if session_only {
            "当前会话"
        } else {
            "全部历史"
        };

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(3),
                Constraint::Length(1),
            ])
            .split(area);

        // Search header line
        let header = Line::from(vec![
            Span::styled(
                " History Search: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(query.to_string(), Style::default().fg(Color::Yellow)),
            Span::styled("█", Style::default().fg(Color::Yellow)),
            Span::styled(
                format!("   [{} | {} 条匹配]", scope_tag, matches.len()),
                Style::default().fg(Color::DarkGray),
            ),
        ]);
        frame.render_widget(Paragraph::new(header), chunks[0]);

        // Scrollable history table
        let visible_rows = chunks[1].height.saturating_sub(3) as usize;
        let offset = if selected >= visible_rows && visible_rows > 0 {
            selected + 1 - visible_rows
        } else {
            0
        };

        let rows: Vec<Row> = matches
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible_rows.max(1))
            .map(|(idx, e)| {
                let is_sel = idx == selected;
                let (res_text, res_color) = if let Some(ref r) = e.result {
                    (r.clone(), Color::Green)
                } else if let Some(ref err) = e.error {
                    (format!("ERR: {}", one_line_preview(err, 22)), Color::Red)
                } else {
                    ("(assigned)".to_string(), Color::DarkGray)
                };
                let style = if is_sel {
                    Style::default()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                Row::new(vec![
                    Cell::from(format!("{}{}", if is_sel { "▸#" } else { " #" }, e.id)),
                    Cell::from(one_line_preview(&e.expression, 36)),
                    Cell::from(Span::styled(res_text, Style::default().fg(res_color))),
                    Cell::from(Span::styled(
                        format!("s={} {}", e.scale, e.time_hms()),
                        Style::default().fg(Color::DarkGray),
                    )),
                ])
                .style(style)
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(7),
                Constraint::Percentage(48),
                Constraint::Percentage(30),
                Constraint::Length(14),
            ],
        )
        .header(
            Row::new(vec!["ID", "Expression", "Result", "Context"]).style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(table, chunks[1]);

        // Detail preview box
        let preview_lines = if let Some(entry) = matches.get(selected) {
            let res_line = if let Some(ref r) = entry.result {
                Line::from(vec![
                    Span::styled("Result: ", Style::default().fg(Color::DarkGray)),
                    Span::styled(r.clone(), Style::default().fg(Color::Green)),
                ])
            } else if let Some(ref err) = entry.error {
                Line::from(vec![
                    Span::styled("Error : ", Style::default().fg(Color::DarkGray)),
                    Span::styled(err.clone(), Style::default().fg(Color::Red)),
                ])
            } else {
                Line::from(Span::styled(
                    "Result: (no direct output)",
                    Style::default().fg(Color::DarkGray),
                ))
            };
            vec![
                Line::from(vec![
                    Span::styled("Expr  : ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        one_line_preview(&entry.expression, area.width.saturating_sub(12) as usize),
                        Style::default().fg(Color::White),
                    ),
                ]),
                res_line,
            ]
        } else {
            vec![Line::from(Span::styled(
                "(无匹配历史记录)",
                Style::default().fg(Color::DarkGray),
            ))]
        };
        let preview = Paragraph::new(preview_lines).block(
            Block::default()
                .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(preview, chunks[2]);

        self.render_status_bar(
            frame,
            chunks[3],
            "↑↓:选择  Enter:填入表达式  Ctrl+Y:插入结果  Tab:切换会话/全部  Esc:关闭",
        );
    }

    fn render_vars_panel(
        &self,
        frame: &mut Frame,
        area: Rect,
        filter: &str,
        tab: VarTab,
        selected: usize,
        expanded_array: Option<&str>,
    ) {
        let snap = self.engine.inspect_memory();
        let var_rows = build_var_rows(&snap, filter, tab);

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(2),
                Constraint::Length(1),
            ])
            .split(area);

        let header = Line::from(vec![
            Span::styled(
                " Memory Variables ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("[{}] ", tab.label()), Style::default().fg(Color::Magenta)),
            Span::styled("Filter: ", Style::default().fg(Color::DarkGray)),
            Span::styled(filter.to_string(), Style::default().fg(Color::Yellow)),
            Span::styled("█", Style::default().fg(Color::Yellow)),
            Span::styled(
                format!("   ({} 项)", var_rows.len()),
                Style::default().fg(Color::DarkGray),
            ),
        ]);
        frame.render_widget(Paragraph::new(header), chunks[0]);

        let visible_rows = chunks[1].height.saturating_sub(3) as usize;
        let offset = if selected >= visible_rows && visible_rows > 0 {
            selected + 1 - visible_rows
        } else {
            0
        };

        let rows: Vec<Row> = var_rows
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible_rows.max(1))
            .map(|(idx, r)| {
                let is_sel = idx == selected;
                let style = if is_sel {
                    Style::default()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                Row::new(vec![
                    Cell::from(format!("{}{}", if is_sel { "▸" } else { " " }, r.display_name)),
                    Cell::from(Span::styled(r.kind.clone(), Style::default().fg(r.kind_color))),
                    Cell::from(Span::styled(r.meta.clone(), Style::default().fg(Color::DarkGray))),
                    Cell::from(Span::styled(r.value.clone(), Style::default().fg(Color::Yellow))),
                ])
                .style(style)
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(16),
                Constraint::Length(10),
                Constraint::Length(16),
                Constraint::Min(18),
            ],
        )
        .header(
            Row::new(vec!["Name", "Type", "Meta", "Value"]).style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(table, chunks[1]);

        // Footer: expanded array details OR built-in registers summary
        let footer_lines = if let Some(arr_name) = expanded_array
            && let Some(arr) = snap.arrays.iter().find(|a| a.name == arr_name)
        {
            vec![
                Line::from(vec![
                    Span::styled(
                        format!(" {arr_name}[] 展开 ({} 项): ", arr.elements.len()),
                        Style::default().fg(Color::Blue),
                    ),
                    Span::styled(
                        format_array_preview(&arr.elements, 20),
                        Style::default().fg(Color::Yellow),
                    ),
                ]),
                Line::from(Span::styled(
                    format!(
                        " Builtins: scale={}  ibase={}  obase={}  last={}",
                        snap.scale,
                        snap.ibase,
                        snap.obase,
                        snap.last.format_pretty()
                    ),
                    Style::default().fg(Color::DarkGray),
                )),
            ]
        } else {
            vec![
                Line::from(Span::styled(
                    format!(
                        " Builtins: scale={}  ibase={}  obase={}  last={}",
                        snap.scale,
                        snap.ibase,
                        snap.obase,
                        snap.last.format_pretty()
                    ),
                    Style::default().fg(Color::Cyan),
                )),
                Line::from(Span::styled(
                    if var_rows.is_empty() {
                        " (当前会话暂无匹配的变量或函数，可输入如 x = 42 创建)"
                    } else {
                        " 提示: 选中数组按 Space 可展开全部稀疏索引项"
                    },
                    Style::default().fg(Color::DarkGray),
                )),
            ]
        };
        frame.render_widget(Paragraph::new(footer_lines), chunks[2]);

        self.render_status_bar(
            frame,
            chunks[3],
            "↑↓:选择  Tab:切换分类  Space:展开数组  Enter:插入变量名  Esc:关闭",
        );
    }

    fn render_funcs_panel(
        &self,
        frame: &mut Frame,
        area: Rect,
        filter: &str,
        category: FuncFilter,
        selected: usize,
    ) {
        let snap = self.engine.inspect_memory();
        let func_rows = build_func_rows(&snap, filter, category);

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(4),
                Constraint::Length(1),
            ])
            .split(area);

        let header = Line::from(vec![
            Span::styled(
                " Embedded & User Functions ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("[{}] ", category.label()),
                Style::default().fg(Color::Magenta),
            ),
            Span::styled("Filter: ", Style::default().fg(Color::DarkGray)),
            Span::styled(filter.to_string(), Style::default().fg(Color::Yellow)),
            Span::styled("█", Style::default().fg(Color::Yellow)),
            Span::styled(
                format!("   ({} 个函数)", func_rows.len()),
                Style::default().fg(Color::DarkGray),
            ),
        ]);
        frame.render_widget(Paragraph::new(header), chunks[0]);

        let visible_rows = chunks[1].height.saturating_sub(3) as usize;
        let offset = if selected >= visible_rows && visible_rows > 0 {
            selected + 1 - visible_rows
        } else {
            0
        };

        let rows: Vec<Row> = func_rows
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible_rows.max(1))
            .map(|(idx, r)| {
                let is_sel = idx == selected;
                let style = if is_sel {
                    Style::default()
                        .bg(Color::DarkGray)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                Row::new(vec![
                    Cell::from(format!("{}{}", if is_sel { "▸" } else { " " }, r.tag)),
                    Cell::from(Span::styled(r.signature.clone(), Style::default().fg(Color::Cyan))),
                    Cell::from(Span::styled(r.summary.clone(), Style::default().fg(Color::White))),
                ])
                .style(style)
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(8),
                Constraint::Length(34),
                Constraint::Min(20),
            ],
        )
        .header(
            Row::new(vec!["Cat", "Signature", "Description"]).style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray)),
        );
        frame.render_widget(table, chunks[1]);

        self.render_status_bar(
            frame,
            chunks[2],
            "↑↓:选择  Tab:切换分类  Enter:插入函数调用  Esc:关闭",
        );
    }

    fn render_help_panel(&self, frame: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(4), Constraint::Length(1)])
            .split(area);

        let lines = vec![
            Line::from(Span::styled(
                "bc0 — Modern POSIX bc (默认 scale=5, 内嵌科学/金融函数, 非全屏 Inline TUI)",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from("  ↑ / ↓              切换历史命令 (多行编辑时优先移动光标，保留草稿)"),
            Line::from("  Tab                补全变量名、数组、内嵌/自定义函数、关键字与元命令"),
            Line::from("  Ctrl+R / :history  打开运行历史（含结果）查询界面 (Ctrl+Y 插入历史结果)"),
            Line::from("  Ctrl+V / Alt+V / F2 / :vars   查看当次启动后内存中全部变量的类型和值"),
            Line::from("  Alt+F / F3 / :funcs           浏览 POSIX / 科学 / 统计 / 金融函数目录"),
            Line::from("  Shift+Enter        插入换行 (不完整代码块如 define f(x) { 自动续行)"),
            Line::from("  :scale N / :reset  快捷设置默认小数位数 / 重置当前会话内存"),
            Line::from("  Ctrl+C / Ctrl+D    清空当前输入(中断长计算) / 空行退出"),
        ];

        let p = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .title(" Help "),
        );
        frame.render_widget(p, chunks[0]);
        self.render_status_bar(frame, chunks[1], "按 Esc / Enter / F1 关闭帮助");
    }

    fn render_separator(&self, frame: &mut Frame, area: Rect) {
        let rule = "─".repeat(area.width as usize);
        frame.render_widget(
            Paragraph::new(Span::styled(rule, Style::default().fg(Color::DarkGray))),
            area,
        );
    }

    fn render_editor(&self, frame: &mut Frame, area: Rect) {
        let raw_lines: Vec<&str> = self.editor.text().split('\n').collect();
        let (cursor_row, cursor_col) = self.editor.cursor_row_col();

        let visible = area.height as usize;
        let scroll_y = if cursor_row >= visible && visible > 0 {
            cursor_row + 1 - visible
        } else {
            0
        };

        let styled_lines: Vec<Line> = raw_lines
            .iter()
            .enumerate()
            .skip(scroll_y)
            .take(visible.max(1))
            .map(|(idx, l)| {
                let prompt = if idx == 0 {
                    Span::styled(
                        ">> ",
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    Span::styled(".. ", Style::default().fg(Color::DarkGray))
                };
                let mut spans = vec![prompt];
                spans.extend(highlight_bc_line(l).spans);
                Line::from(spans)
            })
            .collect();

        frame.render_widget(Paragraph::new(styled_lines), area);

        // Compute visual cursor position taking Unicode display width into account
        if let Some(cur_line) = raw_lines.get(cursor_row) {
            let prefix: String = cur_line.chars().take(cursor_col).collect();
            let prefix_w = UnicodeWidthStr::width(prefix.as_str()) as u16;
            let prompt_w = 3u16; // ">> " or ".. "
            let cx = area.x + (prompt_w + prefix_w).min(area.width.saturating_sub(1));
            let cy = area.y + (cursor_row.saturating_sub(scroll_y) as u16).min(area.height.saturating_sub(1));
            frame.set_cursor_position((cx, cy));
        }
    }

    fn render_status_bar(&self, frame: &mut Frame, area: Rect, hints: &str) {
        let left = format!(
            "[scale={} | ibase={} | obase={} | vars:{}]",
            self.engine.env.scale,
            self.engine.env.ibase,
            self.engine.env.obase,
            self.engine.env.var_count()
        );
        let right = self.status_msg.as_deref().unwrap_or(hints);
        let right_style = if self.status_msg.is_some() {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(Color::DarkGray)
        };

        let line = Line::from(vec![
            Span::styled(left, Style::default().fg(Color::Blue)),
            Span::raw("  "),
            Span::styled(right.to_string(), right_style),
        ]);
        frame.render_widget(Paragraph::new(line), area);
    }
}

struct VarRow {
    raw_name: String,
    display_name: String,
    insert_text: String,
    kind: String,
    kind_color: Color,
    meta: String,
    value: String,
    is_array: bool,
}

fn build_var_rows(snap: &MemorySnapshot, filter: &str, tab: VarTab) -> Vec<VarRow> {
    let mut rows = Vec::new();
    let f = filter.trim();

    if matches!(tab, VarTab::All | VarTab::Scalars) {
        for sc in &snap.scalars {
            if !f.is_empty()
                && fuzzy_score(f, &sc.name).is_none()
                && fuzzy_score(f, &sc.value.format_pretty()).is_none()
            {
                continue;
            }
            rows.push(VarRow {
                raw_name: sc.name.clone(),
                display_name: sc.name.clone(),
                insert_text: sc.name.clone(),
                kind: "Scalar".to_string(),
                kind_color: Color::Green,
                meta: format!("scale={} len={}", sc.value.scale(), sc.value.length()),
                value: sc.value.format_pretty(),
                is_array: false,
            });
        }
    }

    if matches!(tab, VarTab::All | VarTab::Arrays) {
        for arr in &snap.arrays {
            if !f.is_empty() && fuzzy_score(f, &arr.name).is_none() {
                continue;
            }
            let max_idx = arr.elements.keys().next_back().copied().unwrap_or(0);
            rows.push(VarRow {
                raw_name: arr.name.clone(),
                display_name: format!("{}[]", arr.name),
                insert_text: format!("{}[]", arr.name),
                kind: "Array".to_string(),
                kind_color: Color::Blue,
                meta: format!("len={} max={}", arr.elements.len(), max_idx),
                value: format_array_preview(&arr.elements, 4),
                is_array: true,
            });
        }
    }

    if matches!(tab, VarTab::All | VarTab::Functions) {
        for uf in &snap.user_functions {
            if !f.is_empty() && fuzzy_score(f, &uf.name).is_none() {
                continue;
            }
            rows.push(VarRow {
                raw_name: uf.name.clone(),
                display_name: format!("{}()", uf.name),
                insert_text: format!("{}()", uf.name),
                kind: "UserFn".to_string(),
                kind_color: Color::Magenta,
                meta: format!("params={}", uf.param_count),
                value: uf.signature.clone(),
                is_array: false,
            });
        }
    }

    rows
}

struct FuncRow {
    tag: String,
    signature: String,
    summary: String,
    insert_text: String,
    cursor_back: usize,
}

fn build_func_rows(snap: &MemorySnapshot, filter: &str, cat: FuncFilter) -> Vec<FuncRow> {
    let f = filter.trim();
    let mut rows = Vec::new();

    if matches!(cat, FuncFilter::All | FuncFilter::User) {
        for uf in &snap.user_functions {
            if !f.is_empty() && fuzzy_score(f, &uf.name).is_none() {
                continue;
            }
            rows.push(FuncRow {
                tag: "[user]".to_string(),
                signature: uf.signature.clone(),
                summary: "用户自定义函数".to_string(),
                insert_text: format!("{}()", uf.name),
                cursor_back: usize::from(uf.param_count > 0),
            });
        }
    }

    let core = [
        ("sqrt", "sqrt(x)", "POSIX 平方根"),
        ("length", "length(x)", "POSIX 有效十进制位数"),
        ("scale", "scale(x)", "POSIX 小数位数"),
    ];
    if matches!(cat, FuncFilter::All | FuncFilter::Posix) {
        for (name, sig, desc) in core {
            if !f.is_empty()
                && fuzzy_score(f, name).is_none()
                && fuzzy_score(f, desc).is_none()
            {
                continue;
            }
            rows.push(FuncRow {
                tag: "[posix]".to_string(),
                signature: sig.to_string(),
                summary: desc.to_string(),
                insert_text: format!("{name}()"),
                cursor_back: 1,
            });
        }
    }

    for b in BUILTINS {
        let cat_ok = match cat {
            FuncFilter::All => true,
            FuncFilter::Posix => b.category == FnCategory::Posix,
            FuncFilter::Math => b.category == FnCategory::Math,
            FuncFilter::Stats => b.category == FnCategory::Stats,
            FuncFilter::Financial => b.category == FnCategory::Financial,
            FuncFilter::User => false,
        };
        if !cat_ok {
            continue;
        }
        if !f.is_empty()
            && fuzzy_score(f, b.name).is_none()
            && fuzzy_score(f, b.summary).is_none()
        {
            continue;
        }
        rows.push(FuncRow {
            tag: format!("[{}]", b.category.tag()),
            signature: b.signature.to_string(),
            summary: b.summary.to_string(),
            insert_text: format!("{}()", b.name),
            cursor_back: usize::from(b.max_args > 0),
        });
    }

    rows
}

fn format_array_preview(map: &std::collections::BTreeMap<usize, crate::number::BcNum>, limit: usize) -> String {
    if map.is_empty() {
        return "{}".to_string();
    }
    let mut parts: Vec<String> = map
        .iter()
        .take(limit)
        .map(|(k, v)| format!("[{k}]={}", v.format_pretty()))
        .collect();
    if map.len() > limit {
        parts.push(format!("... (+{})", map.len() - limit));
    }
    parts.join(", ")
}

fn one_line_preview(s: &str, max_chars: usize) -> String {
    let collapsed: String = s
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ; ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let cut: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn format_committed_eval(expr: &str, output_lines: &[String], error: Option<&str>) -> CommittedBlock {
    let mut lines = Vec::new();
    for (idx, line) in expr.lines().enumerate() {
        let prompt = if idx == 0 {
            Span::styled(">> ", Style::default().fg(Color::Cyan))
        } else {
            Span::styled(".. ", Style::default().fg(Color::DarkGray))
        };
        let mut spans = vec![prompt];
        spans.extend(highlight_bc_line(line).spans);
        lines.push(Line::from(spans));
    }
    for out in output_lines {
        lines.push(Line::from(Span::styled(
            out.clone(),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )));
    }
    if let Some(err) = error {
        lines.push(Line::from(vec![
            Span::styled("  !! ", Style::default().fg(Color::Red)),
            Span::styled(err.to_string(), Style::default().fg(Color::Red)),
        ]));
    }
    CommittedBlock { lines }
}

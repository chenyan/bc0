use crate::history::HistoryEntry;
use crate::stdlib;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

/// Multi-line expression editor with char-indexed cursor, history navigation,
/// and draft preservation.
#[derive(Debug, Default)]
pub struct Editor {
    text: String,
    /// Cursor position measured in Unicode scalar values (chars).
    cursor: usize,
    /// Current history navigation index (`None` = editing live draft).
    history_idx: Option<usize>,
    /// Saved live draft when user starts pressing Up through history.
    draft: String,
}

impl Editor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn cursor_char_idx(&self) -> usize {
        self.cursor
    }

    pub fn set_text(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.text = s;
        self.history_idx = None;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.history_idx = None;
        self.draft.clear();
    }

    fn char_to_byte(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    pub fn insert_char(&mut self, ch: char) {
        let byte_idx = self.char_to_byte(self.cursor);
        self.text.insert(byte_idx, ch);
        self.cursor += 1;
        self.history_idx = None;
    }

    pub fn insert_str(&mut self, s: &str) {
        let byte_idx = self.char_to_byte(self.cursor);
        self.text.insert_str(byte_idx, s);
        self.cursor += s.chars().count();
        self.history_idx = None;
    }

    pub fn replace_range(&mut self, start_char: usize, end_char: usize, replacement: &str) {
        let start_b = self.char_to_byte(start_char);
        let end_b = self.char_to_byte(end_char);
        self.text.replace_range(start_b..end_b, replacement);
        self.cursor = start_char + replacement.chars().count();
        self.history_idx = None;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.char_to_byte(self.cursor);
        let start = self.char_to_byte(self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
        self.history_idx = None;
    }

    pub fn delete(&mut self) {
        let len = self.text.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.char_to_byte(self.cursor);
        let end = self.char_to_byte(self.cursor + 1);
        self.text.replace_range(start..end, "");
        self.history_idx = None;
    }

    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub fn move_right(&mut self) {
        let len = self.text.chars().count();
        if self.cursor < len {
            self.cursor += 1;
        }
    }

    pub fn move_home(&mut self) {
        // Move to start of current line
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1] != '\n' {
            i -= 1;
        }
        self.cursor = i;
    }

    pub fn move_end(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i < chars.len() && chars[i] != '\n' {
            i += 1;
        }
        self.cursor = i;
    }

    pub fn delete_to_line_start(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut start = self.cursor;
        while start > 0 && chars[start - 1] != '\n' {
            start -= 1;
        }
        if start < self.cursor {
            self.replace_range(start, self.cursor, "");
        }
    }

    pub fn delete_to_line_end(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut end = self.cursor;
        while end < chars.len() && chars[end] != '\n' {
            end += 1;
        }
        if end > self.cursor {
            let start = self.cursor;
            self.replace_range(start, end, "");
            self.cursor = start;
        }
    }

    pub fn delete_word_back(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
            i -= 1;
        }
        if i == self.cursor {
            i -= 1;
        }
        self.replace_range(i, self.cursor, "");
    }

    /// Returns `(row, col_chars)` of the cursor in the multi-line text.
    pub fn cursor_row_col(&self) -> (usize, usize) {
        let mut row = 0usize;
        let mut col = 0usize;
        for (idx, ch) in self.text.chars().enumerate() {
            if idx == self.cursor {
                break;
            }
            if ch == '\n' {
                row += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        (row, col)
    }

    pub fn line_count(&self) -> usize {
        self.text.chars().filter(|&c| c == '\n').count() + 1
    }

    /// Handle `Up` key: move up within multi-line text first; at row 0, navigate older history.
    pub fn move_up_or_history(&mut self, history: &[HistoryEntry]) {
        let (row, col) = self.cursor_row_col();
        if row > 0 {
            self.set_row_col(row - 1, col);
            return;
        }
        if history.is_empty() {
            return;
        }
        let next_idx = match self.history_idx {
            None => {
                self.draft = self.text.clone();
                history.len() - 1
            }
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_idx = Some(next_idx);
        self.text = history[next_idx].expression.clone();
        self.cursor = self.text.chars().count();
    }

    /// Handle `Down` key: move down within multi-line text first; at last row, navigate newer history / restore draft.
    pub fn move_down_or_history(&mut self, history: &[HistoryEntry]) {
        let (row, col) = self.cursor_row_col();
        let last_row = self.line_count().saturating_sub(1);
        if row < last_row {
            self.set_row_col(row + 1, col);
            return;
        }
        let Some(idx) = self.history_idx else {
            return;
        };
        if idx + 1 >= history.len() {
            self.history_idx = None;
            self.text = self.draft.clone();
            self.cursor = self.text.chars().count();
        } else {
            let next_idx = idx + 1;
            self.history_idx = Some(next_idx);
            self.text = history[next_idx].expression.clone();
            self.cursor = self.text.chars().count();
        }
    }

    fn set_row_col(&mut self, target_row: usize, target_col: usize) {
        let mut row = 0usize;
        let mut col = 0usize;
        for (idx, ch) in self.text.chars().enumerate() {
            if row == target_row && col == target_col {
                self.cursor = idx;
                return;
            }
            if ch == '\n' {
                if row == target_row {
                    self.cursor = idx;
                    return;
                }
                row += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        self.cursor = self.text.chars().count();
    }
}

/// Lightweight syntax highlighter for `bc0` expressions & `:meta` commands.
pub fn highlight_bc_line(line: &str) -> Line<'static> {
    if line.trim_start().starts_with(':') {
        let mut spans = Vec::new();
        if let Some((cmd, rest)) = line.split_once(' ') {
            spans.push(Span::styled(
                cmd.to_string(),
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                rest.to_string(),
                Style::default().fg(Color::Cyan),
            ));
        } else {
            spans.push(Span::styled(
                line.to_string(),
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        return Line::from(spans);
    }

    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut spans = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        // Comment
        if ch == '#' || (ch == '/' && chars.get(i + 1) == Some(&'*')) {
            let rest: String = chars[i..].iter().collect();
            spans.push(Span::styled(rest, Style::default().fg(Color::DarkGray)));
            break;
        }
        // String literal
        if ch == '"' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            spans.push(Span::styled(s, Style::default().fg(Color::Green)));
            continue;
        }
        // Number
        if ch.is_ascii_digit()
            || (ch == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()))
        {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_digit() || matches!(chars[i], 'A'..='F' | '.'))
            {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            spans.push(Span::styled(s, Style::default().fg(Color::Yellow)));
            continue;
        }
        // Identifier / keyword / function
        if ch.is_ascii_lowercase() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_lowercase()
                    || chars[i].is_ascii_digit()
                    || chars[i] == '_')
            {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let style = if is_keyword(&ident) {
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD)
            } else if is_special_reg(&ident) {
                Style::default()
                    .fg(Color::Blue)
                    .add_modifier(Modifier::BOLD)
            } else if stdlib::is_builtin(&ident)
                || matches!(ident.as_str(), "sqrt" | "length")
                || chars.get(i) == Some(&'(')
            {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };
            spans.push(Span::styled(ident, style));
            continue;
        }
        // Operators
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '^' | '=' | '<' | '>' | '!' | '&' | '|'
        ) {
            spans.push(Span::styled(
                ch.to_string(),
                Style::default().fg(Color::LightRed),
            ));
            i += 1;
            continue;
        }
        // Other characters
        spans.push(Span::raw(ch.to_string()));
        i += 1;
    }

    Line::from(spans)
}

fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "define"
            | "void"
            | "auto"
            | "if"
            | "else"
            | "while"
            | "for"
            | "break"
            | "continue"
            | "return"
            | "quit"
            | "print"
    )
}

fn is_special_reg(s: &str) -> bool {
    matches!(s, "scale" | "ibase" | "obase" | "last")
}

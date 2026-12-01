use crate::error::{BcError, Result, Span};
use crate::lang::token::{Token, TokenKind};

pub struct Lexer<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    posix: bool,
    _marker: std::marker::PhantomData<&'a str>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str, posix: bool) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            posix,
            _marker: std::marker::PhantomData,
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        loop {
            self.skip_spaces_and_comments()?;
            let span = Span::new(self.line, self.col);
            let Some(ch) = self.peek() else {
                tokens.push(Token::new(TokenKind::Eof, span));
                break;
            };

            let kind = match ch {
                '\n' => {
                    self.advance();
                    TokenKind::Newline
                }
                ';' => {
                    self.advance();
                    TokenKind::Semicolon
                }
                ',' => {
                    self.advance();
                    TokenKind::Comma
                }
                '(' => {
                    self.advance();
                    TokenKind::LParen
                }
                ')' => {
                    self.advance();
                    TokenKind::RParen
                }
                '[' => {
                    self.advance();
                    TokenKind::LBracket
                }
                ']' => {
                    self.advance();
                    TokenKind::RBracket
                }
                '{' => {
                    self.advance();
                    TokenKind::LBrace
                }
                '}' => {
                    self.advance();
                    TokenKind::RBrace
                }
                '"' => self.lex_string(span)?,
                '+' => {
                    self.advance();
                    match self.peek() {
                        Some('+') => {
                            self.advance();
                            TokenKind::PlusPlus
                        }
                        Some('=') => {
                            self.advance();
                            TokenKind::PlusAssign
                        }
                        _ => TokenKind::Plus,
                    }
                }
                '-' => {
                    self.advance();
                    match self.peek() {
                        Some('-') => {
                            self.advance();
                            TokenKind::MinusMinus
                        }
                        Some('=') => {
                            self.advance();
                            TokenKind::MinusAssign
                        }
                        _ => TokenKind::Minus,
                    }
                }
                '*' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::StarAssign
                    } else {
                        TokenKind::Star
                    }
                }
                '/' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::SlashAssign
                    } else {
                        TokenKind::Slash
                    }
                }
                '%' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::PercentAssign
                    } else {
                        TokenKind::Percent
                    }
                }
                '^' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::CaretAssign
                    } else {
                        TokenKind::Caret
                    }
                }
                '=' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::EqEq
                    } else {
                        TokenKind::Assign
                    }
                }
                '!' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::BangEq
                    } else if self.posix {
                        return Err(BcError::Lex {
                            span,
                            message: "logical '!' is not allowed in --posix mode".to_string(),
                        });
                    } else {
                        TokenKind::Bang
                    }
                }
                '<' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::LtEq
                    } else {
                        TokenKind::Lt
                    }
                }
                '>' => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::GtEq
                    } else {
                        TokenKind::Gt
                    }
                }
                '&' => {
                    self.advance();
                    if self.peek() == Some('&') {
                        self.advance();
                        if self.posix {
                            return Err(BcError::Lex {
                                span,
                                message: "'&&' is not allowed in --posix mode".to_string(),
                            });
                        }
                        TokenKind::AndAnd
                    } else {
                        return Err(BcError::Lex {
                            span,
                            message: "unexpected '&' (did you mean '&&'?)".to_string(),
                        });
                    }
                }
                '|' => {
                    self.advance();
                    if self.peek() == Some('|') {
                        self.advance();
                        if self.posix {
                            return Err(BcError::Lex {
                                span,
                                message: "'||' is not allowed in --posix mode".to_string(),
                            });
                        }
                        TokenKind::OrOr
                    } else {
                        return Err(BcError::Lex {
                            span,
                            message: "unexpected '|' (did you mean '||'?)".to_string(),
                        });
                    }
                }
                '.' => {
                    if self.peek_at(1).is_some_and(is_bc_digit) {
                        self.lex_number()?
                    } else if self.posix {
                        return Err(BcError::Lex {
                            span,
                            message: "standalone '.' (last) is not allowed in --posix mode"
                                .to_string(),
                        });
                    } else {
                        self.advance();
                        TokenKind::Last
                    }
                }
                c if is_bc_digit(c) => self.lex_number()?,
                c if c.is_ascii_lowercase() => self.lex_ident(span)?,
                other => {
                    return Err(BcError::Lex {
                        span,
                        message: format!("unexpected character '{other}'"),
                    });
                }
            };
            tokens.push(Token::new(kind, span));
        }
        Ok(tokens)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn skip_spaces_and_comments(&mut self) -> Result<()> {
        loop {
            match self.peek() {
                Some(' ' | '\t' | '\r') => {
                    self.advance();
                }
                // Backslash line continuation
                Some('\\') if self.peek_at(1) == Some('\n') => {
                    self.advance();
                    self.advance();
                }
                Some('\\') if self.peek_at(1) == Some('\r') && self.peek_at(2) == Some('\n') => {
                    self.advance();
                    self.advance();
                    self.advance();
                }
                // C-style block comment /* ... */
                Some('/') if self.peek_at(1) == Some('*') => {
                    self.advance();
                    self.advance();
                    let mut closed = false;
                    while let Some(c) = self.advance() {
                        if c == '*' && self.peek() == Some('/') {
                            self.advance();
                            closed = true;
                            break;
                        }
                    }
                    if !closed {
                        return Err(BcError::Incomplete);
                    }
                }
                // GNU '#' single-line comment
                Some('#') if !self.posix => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.advance();
                    }
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn lex_string(&mut self, _span: Span) -> Result<TokenKind> {
        self.advance(); // opening '"'
        let mut s = String::new();
        while let Some(ch) = self.advance() {
            if ch == '"' {
                return Ok(TokenKind::String(s));
            }
            s.push(ch);
        }
        Err(BcError::Incomplete)
    }

    fn lex_number(&mut self) -> Result<TokenKind> {
        let mut raw = String::new();
        let mut seen_dot = false;
        loop {
            // Allow backslash-newline inside numeric literals (POSIX bc)
            if self.peek() == Some('\\') && self.peek_at(1) == Some('\n') {
                self.advance();
                self.advance();
                continue;
            }
            match self.peek() {
                Some(c) if is_bc_digit(c) => {
                    raw.push(c);
                    self.advance();
                }
                Some('.') if !seen_dot => {
                    seen_dot = true;
                    raw.push('.');
                    self.advance();
                }
                _ => break,
            }
        }
        Ok(TokenKind::Number(raw))
    }

    fn lex_ident(&mut self, span: Span) -> Result<TokenKind> {
        let mut ident = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
                ident.push(c);
                self.advance();
            } else {
                break;
            }
        }

        let kw = match ident.as_str() {
            "define" => Some(TokenKind::Define),
            "auto" => Some(TokenKind::Auto),
            "if" => Some(TokenKind::If),
            "while" => Some(TokenKind::While),
            "for" => Some(TokenKind::For),
            "break" => Some(TokenKind::Break),
            "return" => Some(TokenKind::Return),
            "quit" => Some(TokenKind::Quit),
            "scale" => Some(TokenKind::Scale),
            "ibase" => Some(TokenKind::Ibase),
            "obase" => Some(TokenKind::Obase),
            "length" => Some(TokenKind::Length),
            "sqrt" => Some(TokenKind::Sqrt),
            "else" if !self.posix => Some(TokenKind::Else),
            "continue" if !self.posix => Some(TokenKind::Continue),
            "print" if !self.posix => Some(TokenKind::Print),
            "last" if !self.posix => Some(TokenKind::Last),
            "void" if !self.posix => Some(TokenKind::Void),
            _ => None,
        };

        if let Some(tok) = kw {
            return Ok(tok);
        }

        if self.posix && ident.len() > 1 {
            return Err(BcError::Lex {
                span,
                message: format!(
                    "multi-character identifier '{ident}' is not allowed in --posix mode"
                ),
            });
        }

        Ok(TokenKind::Ident(ident))
    }
}

#[inline]
fn is_bc_digit(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, 'A'..='F')
}

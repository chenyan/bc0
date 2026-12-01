use crate::error::{BcError, Result, Span};
use crate::lang::ast::*;
use crate::lang::lexer::Lexer;
use crate::lang::token::{Token, TokenKind};

pub fn parse(input: &str, posix: bool) -> Result<Vec<Stmt>> {
    let tokens = Lexer::new(input, posix).tokenize()?;
    let mut parser = Parser::new(tokens);
    parser.parse_program()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_at_kind(&self, offset: usize) -> &TokenKind {
        self.tokens
            .get(self.pos + offset)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len().saturating_sub(1) {
            self.pos += 1;
        }
        tok
    }

    fn is_eof(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek_kind(), TokenKind::Newline) {
            self.advance();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Semicolon) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: &TokenKind, msg: &str) -> Result<Token> {
        if self.peek_kind() == expected {
            Ok(self.advance())
        } else if self.is_eof() {
            Err(BcError::Incomplete)
        } else {
            Err(BcError::Parse {
                span: self.peek().span,
                message: format!("expected {msg}, found {:?}", self.peek_kind()),
            })
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>> {
        let mut stmts = Vec::new();
        self.skip_separators();
        while !self.is_eof() {
            let stmt = self.parse_stmt()?;
            if !matches!(stmt, Stmt::Empty) {
                stmts.push(stmt);
            }
            if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Semicolon) {
                self.skip_separators();
            } else if !self.is_eof() {
                // Allow block-terminated statements (if/while/for/define/{}) without trailing `;`
                match stmts.last() {
                    Some(
                        Stmt::Block(_)
                        | Stmt::FuncDef { .. }
                        | Stmt::If { .. }
                        | Stmt::While { .. }
                        | Stmt::For { .. },
                    ) => {}
                    _ => {
                        return Err(BcError::Parse {
                            span: self.peek().span,
                            message: format!(
                                "unexpected token {:?} after statement",
                                self.peek_kind()
                            ),
                        });
                    }
                }
            }
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt> {
        match self.peek_kind() {
            TokenKind::Semicolon | TokenKind::Newline => {
                self.advance();
                Ok(Stmt::Empty)
            }
            TokenKind::Define => self.parse_func_def(),
            TokenKind::LBrace => self.parse_block(),
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for(),
            TokenKind::Break => {
                self.advance();
                Ok(Stmt::Break)
            }
            TokenKind::Continue => {
                self.advance();
                Ok(Stmt::Continue)
            }
            TokenKind::Quit => {
                self.advance();
                Ok(Stmt::Quit)
            }
            TokenKind::Return => self.parse_return(),
            TokenKind::Print => self.parse_print(),
            TokenKind::String(_) => {
                if let TokenKind::String(s) = self.advance().kind {
                    Ok(Stmt::StringLit(s))
                } else {
                    unreachable!()
                }
            }
            _ => {
                let expr = self.parse_expr()?;
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn parse_block(&mut self) -> Result<Stmt> {
        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        self.skip_separators();
        while !matches!(self.peek_kind(), TokenKind::RBrace) {
            if self.is_eof() {
                return Err(BcError::Incomplete);
            }
            let stmt = self.parse_stmt()?;
            if !matches!(stmt, Stmt::Empty) {
                stmts.push(stmt);
            }
            self.skip_separators();
        }
        self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(Stmt::Block(stmts))
    }

    fn parse_if(&mut self) -> Result<Stmt> {
        self.advance(); // `if`
        self.expect(&TokenKind::LParen, "'('")?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "')'")?;
        self.skip_newlines();
        if self.is_eof() {
            return Err(BcError::Incomplete);
        }
        let then_branch = Box::new(self.parse_stmt()?);

        // Peek past optional `;` or newlines for `else`
        let saved = self.pos;
        if matches!(self.peek_kind(), TokenKind::Semicolon | TokenKind::Newline) {
            self.skip_separators();
        }
        let else_branch = if matches!(self.peek_kind(), TokenKind::Else) {
            self.advance();
            self.skip_newlines();
            if self.is_eof() {
                return Err(BcError::Incomplete);
            }
            Some(Box::new(self.parse_stmt()?))
        } else {
            self.pos = saved;
            None
        };

        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt> {
        self.advance(); // `while`
        self.expect(&TokenKind::LParen, "'('")?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "')'")?;
        self.skip_newlines();
        if self.is_eof() {
            return Err(BcError::Incomplete);
        }
        let body = Box::new(self.parse_stmt()?);
        Ok(Stmt::While { cond, body })
    }

    fn parse_for(&mut self) -> Result<Stmt> {
        self.advance(); // `for`
        self.expect(&TokenKind::LParen, "'('")?;
        let init = if matches!(self.peek_kind(), TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect(&TokenKind::Semicolon, "';'")?;
        let cond = if matches!(self.peek_kind(), TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect(&TokenKind::Semicolon, "';'")?;
        let step = if matches!(self.peek_kind(), TokenKind::RParen) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect(&TokenKind::RParen, "')'")?;
        self.skip_newlines();
        if self.is_eof() {
            return Err(BcError::Incomplete);
        }
        let body = Box::new(self.parse_stmt()?);
        Ok(Stmt::For {
            init,
            cond,
            step,
            body,
        })
    }

    fn parse_return(&mut self) -> Result<Stmt> {
        self.advance(); // `return`
        match self.peek_kind() {
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof => {
                Ok(Stmt::Return(None))
            }
            TokenKind::LParen if self.peek_at_kind(1) == &TokenKind::RParen => {
                self.advance();
                self.advance();
                Ok(Stmt::Return(None))
            }
            _ => {
                let expr = self.parse_expr()?;
                Ok(Stmt::Return(Some(expr)))
            }
        }
    }

    fn parse_print(&mut self) -> Result<Stmt> {
        self.advance(); // `print`
        let mut items = Vec::new();
        loop {
            if let TokenKind::String(s) = self.peek_kind().clone() {
                self.advance();
                items.push(PrintItem::String(s));
            } else {
                let expr = self.parse_expr()?;
                items.push(PrintItem::Expr(expr));
            }
            if matches!(self.peek_kind(), TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(Stmt::Print(items))
    }

    fn parse_func_def(&mut self) -> Result<Stmt> {
        self.advance(); // `define`
        let is_void = if matches!(self.peek_kind(), TokenKind::Void) {
            self.advance();
            true
        } else {
            false
        };

        let name = match self.peek_kind().clone() {
            TokenKind::Ident(n) => {
                self.advance();
                n
            }
            TokenKind::Eof => return Err(BcError::Incomplete),
            other => {
                return Err(BcError::Parse {
                    span: self.peek().span,
                    message: format!("expected function name, found {other:?}"),
                });
            }
        };

        self.expect(&TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        if !matches!(self.peek_kind(), TokenKind::RParen) {
            loop {
                let by_ref = if matches!(self.peek_kind(), TokenKind::Star) {
                    self.advance();
                    true
                } else {
                    false
                };
                let pname = match self.peek_kind().clone() {
                    TokenKind::Ident(n) => {
                        self.advance();
                        n
                    }
                    TokenKind::Eof => return Err(BcError::Incomplete),
                    other => {
                        return Err(BcError::Parse {
                            span: self.peek().span,
                            message: format!("expected parameter name, found {other:?}"),
                        });
                    }
                };
                if matches!(self.peek_kind(), TokenKind::LBracket) {
                    self.advance();
                    self.expect(&TokenKind::RBracket, "']'")?;
                    if by_ref {
                        params.push(Param::ArrayByRef(pname));
                    } else {
                        params.push(Param::ArrayByVal(pname));
                    }
                } else if by_ref {
                    return Err(BcError::Parse {
                        span: self.peek().span,
                        message: "reference parameter '*' requires array syntax '[]'".to_string(),
                    });
                } else {
                    params.push(Param::Scalar(pname));
                }

                if matches!(self.peek_kind(), TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        self.skip_newlines();
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut autos = Vec::new();
        self.skip_separators();
        while matches!(self.peek_kind(), TokenKind::Auto) {
            self.advance();
            loop {
                let aname = match self.peek_kind().clone() {
                    TokenKind::Ident(n) => {
                        self.advance();
                        n
                    }
                    TokenKind::Eof => return Err(BcError::Incomplete),
                    other => {
                        return Err(BcError::Parse {
                            span: self.peek().span,
                            message: format!("expected auto variable name, found {other:?}"),
                        });
                    }
                };
                if matches!(self.peek_kind(), TokenKind::LBracket) {
                    self.advance();
                    self.expect(&TokenKind::RBracket, "']'")?;
                    autos.push(AutoVar::Array(aname));
                } else {
                    autos.push(AutoVar::Scalar(aname));
                }
                if matches!(self.peek_kind(), TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            self.skip_separators();
        }

        let mut body = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace) {
            if self.is_eof() {
                return Err(BcError::Incomplete);
            }
            let stmt = self.parse_stmt()?;
            if !matches!(stmt, Stmt::Empty) {
                body.push(stmt);
            }
            self.skip_separators();
        }
        self.expect(&TokenKind::RBrace, "'}'")?;

        let param_list = params
            .iter()
            .map(|p| match p {
                Param::Scalar(n) => n.clone(),
                Param::ArrayByVal(n) => format!("{n}[]"),
                Param::ArrayByRef(n) => format!("*{n}[]"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let source_preview = format!(
            "define {}{}({})",
            if is_void { "void " } else { "" },
            name,
            param_list
        );

        Ok(Stmt::FuncDef {
            name,
            is_void,
            params,
            autos,
            body,
            source_preview,
        })
    }

    // ---- Expression Pratt Parser ----

    fn parse_expr(&mut self) -> Result<Expr> {
        self.parse_expr_bp(0)
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> Result<Expr> {
        let mut lhs = self.parse_prefix()?;

        loop {
            let op_span = self.peek().span;
            // Check assignment operators (right-associative, precedence 10)
            if let Some(assign_op) = token_to_assign_op(self.peek_kind()) {
                let (l_bp, r_bp) = (11, 10);
                if l_bp < min_bp {
                    break;
                }
                self.advance();
                let target = expr_to_lvalue(lhs, op_span)?;
                let rhs = self.parse_expr_bp(r_bp)?;
                lhs = Expr::Assign {
                    op: assign_op,
                    target,
                    value: Box::new(rhs),
                };
                continue;
            }

            // Check infix binary operators
            let Some((bin_op, l_bp, r_bp)) = infix_binding_power(self.peek_kind()) else {
                break;
            };
            if l_bp < min_bp {
                break;
            }
            self.advance();
            let rhs = self.parse_expr_bp(r_bp)?;
            lhs = Expr::Binary {
                op: bin_op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }

        Ok(lhs)
    }

    fn parse_prefix(&mut self) -> Result<Expr> {
        let span = self.peek().span;
        match self.peek_kind().clone() {
            TokenKind::Minus => {
                self.advance();
                // Per IEEE Std 1003.1 (POSIX bc), unary `-` binds tighter than `^`
                // so `-2^2` == `(-2)^2` == `4`, while `0 - 2^2` == `-4` and `2^-3` == `2^(-3)`.
                let rhs = self.parse_expr_bp(65)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(rhs),
                })
            }
            TokenKind::Plus => {
                self.advance();
                self.parse_expr_bp(65)
            }
            TokenKind::Bang => {
                self.advance();
                let rhs = self.parse_expr_bp(25)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(rhs),
                })
            }
            TokenKind::PlusPlus => {
                self.advance();
                let target_expr = self.parse_primary()?;
                let target = expr_to_lvalue(target_expr, span)?;
                Ok(Expr::PreInc(target))
            }
            TokenKind::MinusMinus => {
                self.advance();
                let target_expr = self.parse_primary()?;
                let target = expr_to_lvalue(target_expr, span)?;
                Ok(Expr::PreDec(target))
            }
            _ => {
                let mut expr = self.parse_primary()?;
                // Postfix ++ / --
                match self.peek_kind() {
                    TokenKind::PlusPlus => {
                        let pspan = self.peek().span;
                        self.advance();
                        let target = expr_to_lvalue(expr, pspan)?;
                        expr = Expr::PostInc(target);
                    }
                    TokenKind::MinusMinus => {
                        let pspan = self.peek().span;
                        self.advance();
                        let target = expr_to_lvalue(expr, pspan)?;
                        expr = Expr::PostDec(target);
                    }
                    _ => {}
                }
                Ok(expr)
            }
        }
    }

    fn parse_primary(&mut self) -> Result<Expr> {
        let span = self.peek().span;
        match self.peek_kind().clone() {
            TokenKind::Number(raw) => {
                self.advance();
                Ok(Expr::Number(raw))
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(Expr::Grouped(Box::new(inner)))
            }
            TokenKind::Scale => {
                self.advance();
                if matches!(self.peek_kind(), TokenKind::LParen) {
                    self.advance();
                    let arg = self.parse_expr()?;
                    self.expect(&TokenKind::RParen, "')'")?;
                    Ok(Expr::ScaleFn(Box::new(arg)))
                } else {
                    Ok(Expr::Special(SpecialVar::Scale))
                }
            }
            TokenKind::Ibase => {
                self.advance();
                Ok(Expr::Special(SpecialVar::Ibase))
            }
            TokenKind::Obase => {
                self.advance();
                Ok(Expr::Special(SpecialVar::Obase))
            }
            TokenKind::Last => {
                self.advance();
                Ok(Expr::Special(SpecialVar::Last))
            }
            TokenKind::Length => {
                self.advance();
                self.expect(&TokenKind::LParen, "'('")?;
                let arg = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(Expr::Length(Box::new(arg)))
            }
            TokenKind::Sqrt => {
                self.advance();
                self.expect(&TokenKind::LParen, "'('")?;
                let arg = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(Expr::Sqrt(Box::new(arg)))
            }
            TokenKind::Ident(name) => {
                self.advance();
                match self.peek_kind() {
                    TokenKind::LParen => {
                        self.advance();
                        let mut args = Vec::new();
                        if !matches!(self.peek_kind(), TokenKind::RParen) {
                            loop {
                                // Check for array argument `arr[]`
                                if let TokenKind::Ident(arr_name) = self.peek_kind().clone()
                                    && self.peek_at_kind(1) == &TokenKind::LBracket
                                    && self.peek_at_kind(2) == &TokenKind::RBracket
                                {
                                    self.advance();
                                    self.advance();
                                    self.advance();
                                    args.push(CallArg::Array(arr_name));
                                } else {
                                    let arg = self.parse_expr()?;
                                    args.push(CallArg::Expr(arg));
                                }
                                if matches!(self.peek_kind(), TokenKind::Comma) {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                        }
                        self.expect(&TokenKind::RParen, "')'")?;
                        Ok(Expr::Call { name, args })
                    }
                    TokenKind::LBracket => {
                        self.advance();
                        let index = self.parse_expr()?;
                        self.expect(&TokenKind::RBracket, "']'")?;
                        Ok(Expr::ArrayElem {
                            name,
                            index: Box::new(index),
                        })
                    }
                    _ => Ok(Expr::Var(name)),
                }
            }
            TokenKind::Eof => Err(BcError::Incomplete),
            other => Err(BcError::Parse {
                span,
                message: format!("unexpected token {other:?} in expression"),
            }),
        }
    }
}

fn token_to_assign_op(kind: &TokenKind) -> Option<AssignOp> {
    match kind {
        TokenKind::Assign => Some(AssignOp::Assign),
        TokenKind::PlusAssign => Some(AssignOp::AddAssign),
        TokenKind::MinusAssign => Some(AssignOp::SubAssign),
        TokenKind::StarAssign => Some(AssignOp::MulAssign),
        TokenKind::SlashAssign => Some(AssignOp::DivAssign),
        TokenKind::PercentAssign => Some(AssignOp::RemAssign),
        TokenKind::CaretAssign => Some(AssignOp::PowAssign),
        _ => None,
    }
}

fn infix_binding_power(kind: &TokenKind) -> Option<(BinaryOp, u8, u8)> {
    // Precedence hierarchy (low to high):
    // || (2,3) -> && (4,5) -> assign (11,10) -> relational (30,31) ->
    // +/- (40,41) -> * / % (50,51) -> unary - (55) -> ^ (61,60 right-assoc)
    // Wait: in GNU bc, relational operators bind TIGHTER than && / || and
    // assignments bind looser than relational? Let's verify: `a = (1 < 2)` vs `a = 1 < 2`!
    // In C and GNU bc: `a = 1 < 2` parses as `a = (1 < 2)` (assignment has LOWER precedence than relational and || / &&? Wait: in C: `||` > `=`! `a = b || c` -> `a = (b || c)`!).
    // Wait: let's check POSIX/GNU bc:
    // Lowest -> Highest:
    // 1. `||` (15, 16) -- wait: `a = 0 || 1` in GNU bc is `a = (0 || 1)`! Wait or is `=` lower than `||`?
    // YES! In C and GNU bc, assignment (`=`, `+=`, ...) has LOWER precedence than `||`, `&&`, relational, `+`, `*`, `^`!
    // Wait: what about `1 == a = 2`? Nobody writes that, whereas `x = a > 0 && b > 0` MUST parse as `x = ((a > 0) && (b > 0))`!
    // Let's set:
    // Assignment: l_bp=11, r_bp=10 (lowest!)
    // || : (14, 15)
    // && : (18, 19)
    // !  : prefix 25
    // Relational (==, !=, <, <=, >, >=) : (30, 31)
    // +, - : (40, 41)
    // *, /, % : (50, 51)
    // Unary -, + : prefix 55
    // ^ : (61, 60) -> right-associative, higher than unary - so `-2^2` == `-(2^2)` and `2^-3` == `2^(-3)`!
    match kind {
        TokenKind::OrOr => Some((BinaryOp::Or, 14, 15)),
        TokenKind::AndAnd => Some((BinaryOp::And, 18, 19)),
        TokenKind::EqEq => Some((BinaryOp::Eq, 30, 31)),
        TokenKind::BangEq => Some((BinaryOp::Ne, 30, 31)),
        TokenKind::Lt => Some((BinaryOp::Lt, 30, 31)),
        TokenKind::LtEq => Some((BinaryOp::Le, 30, 31)),
        TokenKind::Gt => Some((BinaryOp::Gt, 30, 31)),
        TokenKind::GtEq => Some((BinaryOp::Ge, 30, 31)),
        TokenKind::Plus => Some((BinaryOp::Add, 40, 41)),
        TokenKind::Minus => Some((BinaryOp::Sub, 40, 41)),
        TokenKind::Star => Some((BinaryOp::Mul, 50, 51)),
        TokenKind::Slash => Some((BinaryOp::Div, 50, 51)),
        TokenKind::Percent => Some((BinaryOp::Rem, 50, 51)),
        TokenKind::Caret => Some((BinaryOp::Pow, 61, 60)),
        _ => None,
    }
}

fn expr_to_lvalue(expr: Expr, span: Span) -> Result<LValue> {
    match expr {
        Expr::Var(name) => Ok(LValue::Var(name)),
        Expr::ArrayElem { name, index } => Ok(LValue::ArrayElem { name, index }),
        Expr::Special(sv) => Ok(LValue::Special(sv)),
        _ => Err(BcError::Parse {
            span,
            message: "left-hand side of assignment must be a variable or array element".to_string(),
        }),
    }
}

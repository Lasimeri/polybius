//! Port of `unbash` 4.0.1 `dist/arithmetic.js`: the parser of arithmetic expressions.
//!
//! The original collects the `$(...)` nodes of one parse in a module-level list that the caller
//! drains right after the call (`drainArithCmdExps`). Here the caller walks the finished tree
//! instead (`resolve_command_expansions`), which visits the same nodes; they are still unparsed
//! (`inner` set, `script` empty) when the parse returns.
//!
//! Recursion is bounded by the nesting limit of `ParseCtx` (JavaScript runs out of stack and
//! throws instead); past it the parse fails as a whole.

use super::chars::*;
use super::lexer::slice16;
use super::parser::ParseCtx;
use super::types::{ArithmeticExpression, Script};

fn op_prec(op: &str) -> i32 {
    match op {
        "," => 1,
        "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "<<=" | ">>=" | "&=" | "|=" | "^=" => 2,
        "||" => 4,
        "&&" => 5,
        "|" => 6,
        "^" => 7,
        "&" => 8,
        "==" | "!=" => 9,
        "<" | "<=" | ">" | ">=" => 10,
        "<<" | ">>" => 11,
        "+" | "-" => 12,
        "*" | "/" | "%" => 13,
        "**" => 14,
        _ => -1,
    }
}

fn op_right_assoc(op: &str) -> bool {
    matches!(
        op,
        "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "<<=" | ">>=" | "&=" | "|=" | "^=" | "**"
    )
}

/// `parseArithmeticExpression(src, offset)`: `None` for an empty expression. Positions are
/// offsets into `src` plus `offset`.
pub fn parse_arithmetic_expression(src: &str, offset: usize) -> Option<ArithmeticExpression> {
    let units: Vec<u16> = src.encode_utf16().collect();
    let ctx = ParseCtx::new();
    parse_arithmetic_in(&units, offset, &ctx)
}

pub(crate) fn parse_arithmetic_in(
    src: &[u16],
    offset: usize,
    ctx: &ParseCtx,
) -> Option<ArithmeticExpression> {
    let mut parser = ArithParser {
        src,
        pos: 0,
        offset,
        ctx,
    };
    parser.skip_ws();
    if parser.pos >= src.len() {
        return None;
    }
    let result = parser.parse_bin_expr(0);
    parser.skip_ws();
    Some(result)
}

/// Calls `resolve(pos, inner)` for every `$(...)` node of the tree and stores the script it
/// returns (clearing `inner`, as the original does).
pub(crate) fn resolve_command_expansions(
    expression: &mut ArithmeticExpression,
    resolve: &mut dyn FnMut(usize, &str) -> Option<Box<Script>>,
) {
    match expression {
        ArithmeticExpression::Binary { left, right, .. } => {
            resolve_command_expansions(left, resolve);
            resolve_command_expansions(right, resolve);
        }
        ArithmeticExpression::Unary { operand, .. } => resolve_command_expansions(operand, resolve),
        ArithmeticExpression::Ternary {
            test,
            consequent,
            alternate,
            ..
        } => {
            resolve_command_expansions(test, resolve);
            resolve_command_expansions(consequent, resolve);
            resolve_command_expansions(alternate, resolve);
        }
        ArithmeticExpression::Group { expression, .. } => {
            resolve_command_expansions(expression, resolve)
        }
        ArithmeticExpression::Word { .. } => {}
        ArithmeticExpression::CommandExpansion {
            pos, inner, script, ..
        } => {
            if let Some(text) = inner.take() {
                *script = resolve(*pos, &text);
            }
        }
    }
}

/// `offsetArith`: moves every node of the tree by `base`.
pub(crate) fn offset_arith(node: &mut ArithmeticExpression, base: usize) {
    match node {
        ArithmeticExpression::Binary {
            pos,
            end,
            left,
            right,
            ..
        } => {
            *pos += base;
            *end += base;
            offset_arith(left, base);
            offset_arith(right, base);
        }
        ArithmeticExpression::Unary {
            pos, end, operand, ..
        } => {
            *pos += base;
            *end += base;
            offset_arith(operand, base);
        }
        ArithmeticExpression::Ternary {
            pos,
            end,
            test,
            consequent,
            alternate,
        } => {
            *pos += base;
            *end += base;
            offset_arith(test, base);
            offset_arith(consequent, base);
            offset_arith(alternate, base);
        }
        ArithmeticExpression::Group {
            pos,
            end,
            expression,
        } => {
            *pos += base;
            *end += base;
            offset_arith(expression, base);
        }
        ArithmeticExpression::Word { pos, end, .. }
        | ArithmeticExpression::CommandExpansion { pos, end, .. } => {
            *pos += base;
            *end += base;
        }
    }
}

struct ArithParser<'a> {
    src: &'a [u16],
    pos: usize,
    offset: usize,
    ctx: &'a ParseCtx,
}

impl ArithParser<'_> {
    fn at(&self, i: usize) -> u16 {
        self.src.get(i).copied().unwrap_or(0)
    }

    fn len(&self) -> usize {
        self.src.len()
    }

    fn text(&self, a: usize, b: usize) -> String {
        String::from_utf16_lossy(&self.src[a..b.min(self.len()).max(a)])
    }

    fn empty_word(&self, at: usize) -> ArithmeticExpression {
        ArithmeticExpression::Word {
            pos: at + self.offset,
            end: at + self.offset,
            value: String::new(),
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.len() && matches!(self.at(self.pos), CH_SPACE | CH_TAB | CH_NL) {
            self.pos += 1;
        }
    }

    fn try_read_bin_op(&mut self) -> Option<&'static str> {
        if self.pos >= self.len() {
            return None;
        }
        let c = self.at(self.pos);
        let nc = self.at(self.pos + 1);
        let nnc = self.at(self.pos + 2);
        let (op, width) = match c {
            CH_COMMA => (",", 1),
            CH_EQ => {
                if nc == CH_EQ {
                    ("==", 2)
                } else {
                    ("=", 1)
                }
            }
            CH_BANG => {
                if nc == CH_EQ {
                    ("!=", 2)
                } else {
                    return None;
                }
            }
            CH_LT => {
                if nc == CH_LT {
                    if nnc == CH_EQ { ("<<=", 3) } else { ("<<", 2) }
                } else if nc == CH_EQ {
                    ("<=", 2)
                } else {
                    ("<", 1)
                }
            }
            CH_GT => {
                if nc == CH_GT {
                    if nnc == CH_EQ { (">>=", 3) } else { (">>", 2) }
                } else if nc == CH_EQ {
                    (">=", 2)
                } else {
                    (">", 1)
                }
            }
            CH_PLUS => {
                if nc == CH_EQ {
                    ("+=", 2)
                } else if nc == CH_PLUS {
                    return None;
                } else {
                    ("+", 1)
                }
            }
            CH_DASH => {
                if nc == CH_EQ {
                    ("-=", 2)
                } else if nc == CH_DASH {
                    return None;
                } else {
                    ("-", 1)
                }
            }
            CH_STAR => {
                if nc == CH_STAR {
                    ("**", 2)
                } else if nc == CH_EQ {
                    ("*=", 2)
                } else {
                    ("*", 1)
                }
            }
            CH_SLASH => {
                if nc == CH_EQ {
                    ("/=", 2)
                } else {
                    ("/", 1)
                }
            }
            CH_PERCENT => {
                if nc == CH_EQ {
                    ("%=", 2)
                } else {
                    ("%", 1)
                }
            }
            CH_PIPE => {
                if nc == CH_PIPE {
                    ("||", 2)
                } else if nc == CH_EQ {
                    ("|=", 2)
                } else {
                    ("|", 1)
                }
            }
            CH_AMP => {
                if nc == CH_AMP {
                    ("&&", 2)
                } else if nc == CH_EQ {
                    ("&=", 2)
                } else {
                    ("&", 1)
                }
            }
            CH_CARET => {
                if nc == CH_EQ {
                    ("^=", 2)
                } else {
                    ("^", 1)
                }
            }
            CH_QUESTION => ("?", 1),
            _ => return None,
        };
        self.pos += width;
        Some(op)
    }

    fn parse_bin_expr(&mut self, min_prec: i32) -> ArithmeticExpression {
        if !self.ctx.enter() {
            return self.empty_word(self.pos);
        }
        let mut left = self.parse_unary_expr();
        loop {
            self.skip_ws();
            if self.pos >= self.len() {
                break;
            }
            let saved = self.pos;
            let Some(op) = self.try_read_bin_op() else {
                break;
            };
            if op == "?" {
                if 3 < min_prec {
                    self.pos = saved;
                    break;
                }
                let consequent = self.parse_bin_expr(1);
                self.skip_ws();
                if self.pos < self.len() && self.at(self.pos) == CH_COLON {
                    self.pos += 1;
                }
                let alternate = self.parse_bin_expr(3);
                left = ArithmeticExpression::Ternary {
                    pos: left.pos(),
                    end: alternate.end(),
                    test: Box::new(left),
                    consequent: Box::new(consequent),
                    alternate: Box::new(alternate),
                };
                continue;
            }
            let prec = op_prec(op);
            if prec < min_prec {
                self.pos = saved;
                break;
            }
            let next_prec = if op_right_assoc(op) { prec } else { prec + 1 };
            let right = self.parse_bin_expr(next_prec);
            left = ArithmeticExpression::Binary {
                pos: left.pos(),
                end: right.end(),
                operator: op.to_string(),
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        self.ctx.leave();
        left
    }

    fn prefix(&mut self, start: usize, operator: &str, width: usize) -> ArithmeticExpression {
        self.pos += width;
        let operand = self.parse_unary_expr();
        ArithmeticExpression::Unary {
            pos: start + self.offset,
            end: operand.end(),
            operator: operator.to_string(),
            operand: Box::new(operand),
            prefix: true,
        }
    }

    fn parse_unary_expr(&mut self) -> ArithmeticExpression {
        self.skip_ws();
        if self.pos >= self.len() {
            return self.empty_word(self.pos);
        }
        if !self.ctx.enter() {
            return self.empty_word(self.pos);
        }
        let start = self.pos;
        let c = self.at(self.pos);
        let nc = self.at(self.pos + 1);
        let result = if c == CH_PLUS && nc == CH_PLUS {
            self.prefix(start, "++", 2)
        } else if c == CH_DASH && nc == CH_DASH {
            self.prefix(start, "--", 2)
        } else if c == CH_BANG {
            self.prefix(start, "!", 1)
        } else if c == CH_TILDE {
            self.prefix(start, "~", 1)
        } else if c == CH_PLUS && nc != CH_PLUS && nc != CH_EQ {
            self.prefix(start, "+", 1)
        } else if c == CH_DASH && nc != CH_DASH && nc != CH_EQ {
            self.prefix(start, "-", 1)
        } else {
            self.parse_postfix_expr()
        };
        self.ctx.leave();
        result
    }

    fn parse_postfix_expr(&mut self) -> ArithmeticExpression {
        let operand = self.parse_atom();
        self.skip_ws();
        if self.pos + 1 < self.len() {
            let c = self.at(self.pos);
            let nc = self.at(self.pos + 1);
            let operator = if c == CH_PLUS && nc == CH_PLUS {
                "++"
            } else if c == CH_DASH && nc == CH_DASH {
                "--"
            } else {
                return operand;
            };
            self.pos += 2;
            return ArithmeticExpression::Unary {
                pos: operand.pos(),
                end: self.pos + self.offset,
                operator: operator.to_string(),
                operand: Box::new(operand),
                prefix: false,
            };
        }
        operand
    }

    fn parse_atom(&mut self) -> ArithmeticExpression {
        self.skip_ws();
        if self.pos >= self.len() {
            return self.empty_word(self.pos);
        }
        let c = self.at(self.pos);
        if c == CH_LPAREN {
            let start = self.pos;
            self.pos += 1;
            let expression = self.parse_bin_expr(0);
            self.skip_ws();
            if self.pos < self.len() && self.at(self.pos) == CH_RPAREN {
                self.pos += 1;
            }
            return ArithmeticExpression::Group {
                pos: start + self.offset,
                end: self.pos + self.offset,
                expression: Box::new(expression),
            };
        }
        if c == CH_DOLLAR {
            return self.read_dollar_atom();
        }
        self.read_word_atom()
    }

    fn word(&self, start: usize) -> ArithmeticExpression {
        ArithmeticExpression::Word {
            pos: start + self.offset,
            end: self.pos + self.offset,
            value: self.text(start, self.pos),
        }
    }

    fn read_dollar_atom(&mut self) -> ArithmeticExpression {
        let start = self.pos;
        let len = self.len();
        self.pos += 1;
        if self.pos >= len {
            return self.word(start);
        }
        let c = self.at(self.pos);
        if c == CH_LPAREN {
            if self.pos + 1 < len && self.at(self.pos + 1) == CH_LPAREN {
                self.pos += 2;
                let mut depth = 1;
                while self.pos < len && depth > 0 {
                    if self.at(self.pos) == CH_LPAREN
                        && self.pos + 1 < len
                        && self.at(self.pos + 1) == CH_LPAREN
                    {
                        depth += 1;
                        self.pos += 2;
                    } else if self.at(self.pos) == CH_RPAREN
                        && self.pos + 1 < len
                        && self.at(self.pos + 1) == CH_RPAREN
                    {
                        depth -= 1;
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                    }
                }
            } else {
                self.pos += 1;
                let mut depth = 1;
                while self.pos < len && depth > 0 {
                    let ch = self.at(self.pos);
                    if ch == CH_LPAREN {
                        depth += 1;
                    } else if ch == CH_RPAREN {
                        depth -= 1;
                    }
                    self.pos += 1;
                }
                let text = slice16(self.src, start, self.pos);
                let inner = slice16(&text, 2, text.len().saturating_sub(1));
                return ArithmeticExpression::CommandExpansion {
                    pos: start + self.offset,
                    end: self.pos + self.offset,
                    text: String::from_utf16_lossy(&text),
                    inner: Some(String::from_utf16_lossy(&inner)),
                    script: None,
                };
            }
        } else if c == CH_LBRACE {
            self.pos += 1;
            let mut depth = 1;
            while self.pos < len && depth > 0 {
                let ch = self.at(self.pos);
                if ch == CH_LBRACE {
                    depth += 1;
                } else if ch == CH_RBRACE {
                    depth -= 1;
                }
                self.pos += 1;
            }
        } else {
            while self.pos < len && is_name_unit(self.at(self.pos)) {
                self.pos += 1;
            }
        }
        self.word(start)
    }

    fn read_word_atom(&mut self) -> ArithmeticExpression {
        let start = self.pos;
        let len = self.len();
        while self.pos < len && (is_name_unit(self.at(self.pos)) || self.at(self.pos) == CH_HASH) {
            self.pos += 1;
        }
        if self.pos > start && self.pos < len && self.at(self.pos) == CH_LBRACKET {
            self.pos += 1;
            let mut depth = 1;
            while self.pos < len && depth > 0 {
                let c = self.at(self.pos);
                if c == CH_LBRACKET {
                    depth += 1;
                } else if c == CH_RBRACKET {
                    depth -= 1;
                }
                self.pos += 1;
            }
        }
        if self.pos == start {
            self.pos += 1;
        }
        self.word(start)
    }
}

fn is_name_unit(c: u16) -> bool {
    (CH_0..=CH_9).contains(&c)
        || (CH_UPPER_A..=CH_UPPER_Z).contains(&c)
        || (CH_LOWER_A..=CH_LOWER_Z).contains(&c)
        || c == CH_UNDERSCORE
}

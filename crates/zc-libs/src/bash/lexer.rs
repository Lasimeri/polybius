//! Port of `unbash` 4.0.1 `dist/lexer.js`: the tokenizer, and the word scanner that also builds
//! the structure of a word (`buildWordParts`, `buildHereDocParts`).
//!
//! The lexer works on UTF-16 code units, so every offset equals the JavaScript index. Reading
//! past the end of the source gives a unit that compares like JavaScript's `NaN` (`NAN_UNIT`).
//!
//! Differences from the original:
//! - `readTestRegexWord` clears the metacharacter bits of `(`, `)`, `|`, `<`, `>` in the shared
//!   character table for the duration of the call; here a flag of the lexer does it (the same
//!   reads see the same values; no other lexer runs during the call).
//! - A substitution's script is parsed when its part is built (the original collects the parts
//!   and parses them right after the word is scanned; the source is immutable, so the result is
//!   the same).
//! - A here-document body reached by the lexer is recorded under the slot the parser registered
//!   (the original writes into the shared redirect object); the parser applies the records when
//!   it has finished.
//! - The original loops forever on `$'...\` when the backslash is the last unit of the source
//!   (`readAnsiCQuoted` cannot advance). Here the parse fails instead (`ParseCtx::fail`).
//! - The words `toString` and `valueOf` at the start of a command are found by the original's
//!   `text in RESERVED_WORDS` on the object's prototype and become a token that is neither a
//!   command start nor a list terminator (`Token::InheritedProperty`); kept as it is.

use super::arithmetic::{parse_arithmetic_in, resolve_command_expansions};
use super::chars::*;
use super::parser::{ParseCtx, parse_detached, parse_region_in};
use super::types::{ParameterExpansionPart, ParameterReplace, ParameterSlice, Word, WordPart};
use super::types::{ParseError, Script};

/// A code unit that compares like JavaScript's `NaN` for every comparison the lexer makes
/// (`charCodeAt` past the end of the string).
const NAN_UNIT: u32 = u32::MAX;

/// The token kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Word,
    Assignment,
    Semi,
    Newline,
    Pipe,
    And,
    Or,
    Amp,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Bang,
    If,
    Then,
    Else,
    Elif,
    Fi,
    Do,
    Done,
    For,
    While,
    Until,
    In,
    Case,
    Esac,
    Function,
    DoubleSemi,
    SemiAmp,
    DoubleSemiAmp,
    Select,
    DblLBracket,
    DblRBracket,
    Eof,
    ArithCmd,
    Coproc,
    Redirect,
    /// `toString` or `valueOf` in command position (see the module text).
    InheritedProperty,
}

/// A token with its value and positions.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenValue {
    pub token: Token,
    pub value: Vec<u16>,
    pub pos: usize,
    pub end: usize,
    pub file_descriptor: Option<f64>,
    pub variable_name: Option<Vec<u16>>,
    pub content: Option<Vec<u16>>,
    pub target_pos: usize,
    pub target_end: usize,
}

impl Default for TokenValue {
    fn default() -> TokenValue {
        TokenValue {
            token: Token::Eof,
            value: Vec::new(),
            pos: 0,
            end: 0,
            file_descriptor: None,
            variable_name: None,
            content: None,
            target_pos: 0,
            target_end: 0,
        }
    }
}

impl TokenValue {
    /// `reset`.
    pub fn reset(&mut self) {
        *self = TokenValue::default();
    }

    /// `copyFrom`.
    pub fn copy_from(&mut self, other: &TokenValue) {
        self.clone_from(other);
    }
}

/// The context of a `next`/`peek`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexContext {
    Normal,
    CommandStart,
    TestMode,
}

/// The result of `readCStyleForExprs`: the three expressions (trimmed) and their offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CStyleForExprs {
    pub texts: [Vec<u16>; 3],
    pub positions: [usize; 3],
}

/// What the lexer found for a registered here-document.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HereDocFill {
    pub content: String,
    pub quoted: bool,
    pub body: Option<Word>,
}

#[derive(Debug, Clone)]
struct PendingHereDoc {
    delimiter: Vec<u16>,
    strip: bool,
    quoted: bool,
    target: Option<usize>,
}

fn reserved_word(text: &[u16]) -> Option<Token> {
    let token = match String::from_utf16_lossy(text).as_str() {
        "if" => Token::If,
        "then" => Token::Then,
        "else" => Token::Else,
        "elif" => Token::Elif,
        "fi" => Token::Fi,
        "do" => Token::Do,
        "done" => Token::Done,
        "for" => Token::For,
        "while" => Token::While,
        "until" => Token::Until,
        "in" => Token::In,
        "case" => Token::Case,
        "esac" => Token::Esac,
        "function" => Token::Function,
        "select" => Token::Select,
        "coproc" => Token::Coproc,
        "!" => Token::Bang,
        "{" => Token::LBrace,
        "}" => Token::RBrace,
        // Members of Object.prototype that pass the length check in front of the lookup.
        "toString" | "valueOf" => Token::InheritedProperty,
        _ => return None,
    };
    Some(token)
}

/// bit 0: metacharacter, bit 1: special inside a word.
const CHAR_TYPE: [u8; 128] = {
    let mut table = [0u8; 128];
    let meta = [
        CH_PIPE, CH_AMP, CH_SEMI, CH_LPAREN, CH_RPAREN, CH_LT, CH_GT, CH_SPACE, CH_TAB, CH_NL,
    ];
    let mut i = 0;
    while i < meta.len() {
        table[meta[i] as usize] = 1;
        i += 1;
    }
    let special = [
        CH_BACKSLASH,
        CH_SQUOTE,
        CH_DQUOTE,
        CH_DOLLAR,
        CH_BACKTICK,
        CH_LBRACE,
    ];
    let mut j = 0;
    while j < special.len() {
        table[special[j] as usize] = 2;
        j += 1;
    }
    table
};

/// bit 0: may start an identifier, bit 1: may continue one.
const ID_CHAR: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut c = CH_LOWER_A;
    while c <= CH_LOWER_Z {
        table[c as usize] = 3;
        c += 1;
    }
    let mut c = CH_UPPER_A;
    while c <= CH_UPPER_Z {
        table[c as usize] = 3;
        c += 1;
    }
    let mut c = CH_0;
    while c <= CH_9 {
        table[c as usize] = 2;
        c += 1;
    }
    table[CH_UNDERSCORE as usize] = 3;
    table
};

fn id_char(c: u32) -> u8 {
    if c < 128 { ID_CHAR[c as usize] } else { 0 }
}

fn extglob_prefix(c: u32) -> bool {
    c == CH_QUESTION as u32
        || c == CH_AT as u32
        || c == CH_STAR as u32
        || c == CH_PLUS as u32
        || c == CH_BANG as u32
        || c == CH_EQ as u32
}

fn extglob_op(c: u16) -> &'static str {
    match c {
        CH_QUESTION => "?",
        CH_AT => "@",
        CH_STAR => "*",
        CH_PLUS => "+",
        _ => "!",
    }
}

fn is_dq_child(part: &WordPart) -> bool {
    matches!(
        part,
        WordPart::Literal { .. }
            | WordPart::SimpleExpansion { .. }
            | WordPart::ParameterExpansion(_)
            | WordPart::CommandExpansion { .. }
            | WordPart::ArithmeticExpansion { .. }
    )
}

fn is_all_digits(text: &[u16]) -> bool {
    !text.is_empty() && text.iter().all(|&c| (CH_0..=CH_9).contains(&c))
}

/// `"x".charCodeAt(i)` on a slice.
fn unit(s: &[u16], i: usize) -> u32 {
    s.get(i).map_or(NAN_UNIT, |&c| c as u32)
}

fn index_of(s: &[u16], needle: u16, from: usize) -> Option<usize> {
    s.get(from..)?
        .iter()
        .position(|&c| c == needle)
        .map(|i| i + from)
}

fn is_assignment_word(text: &[u16]) -> bool {
    let Some(eq_idx) = index_of(text, CH_EQ, 0) else {
        return false;
    };
    if eq_idx == 0 {
        return false;
    }
    let mut c = unit(text, 0);
    if id_char(c) & 1 == 0 {
        return false;
    }
    let mut i = 1;
    while i < eq_idx {
        c = unit(text, i);
        if id_char(c) & 2 == 0 {
            break;
        }
        i += 1;
    }
    if i == eq_idx {
        return true;
    }
    if c == CH_PLUS as u32 && i + 1 == eq_idx {
        return true;
    }
    if c == CH_LBRACKET as u32
        && let Some(rb_idx) = index_of(text, CH_RBRACKET, i + 1)
        && rb_idx > i
        && (rb_idx + 1 == eq_idx
            || (unit(text, rb_idx + 1) == CH_PLUS as u32 && rb_idx + 2 == eq_idx))
    {
        return true;
    }
    false
}

/// `findUnnested`: the first `target` outside braces and quotes.
fn find_unnested(s: &[u16], target: u16) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == CH_BACKSLASH {
            i += 2;
            continue;
        }
        if c == CH_LBRACE {
            depth += 1;
            i += 1;
            continue;
        }
        if c == CH_RBRACE {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if c == CH_SQUOTE {
            i += 1;
            while i < s.len() && s[i] != CH_SQUOTE {
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == CH_DQUOTE {
            i += 1;
            while i < s.len() && s[i] != CH_DQUOTE {
                if s[i] == CH_BACKSLASH {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == target && depth == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `String.prototype.slice(a, b)` for non-negative arguments.
pub(crate) fn slice16(s: &[u16], a: usize, b: usize) -> Vec<u16> {
    let b = b.min(s.len());
    if a >= b { Vec::new() } else { s[a..b].to_vec() }
}

/// `s.slice(a, -1)`.
fn slice_to_last(s: &[u16], a: usize) -> Vec<u16> {
    slice16(s, a, s.len().saturating_sub(1))
}

pub(crate) fn is_js_whitespace(c: u16) -> bool {
    matches!(
        c,
        0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f
            | 0x3000 | 0xfeff
    )
}

/// `trim()` of a JavaScript string.
pub(crate) fn js_trim(s: &[u16]) -> &[u16] {
    let start = s
        .iter()
        .position(|&c| !is_js_whitespace(c))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&c| !is_js_whitespace(c))
        .map_or(start, |i| i + 1);
    &s[start..end.max(start)]
}

/// Length of the `trimStart()` of a JavaScript string.
fn trim_start_len(s: &[u16]) -> usize {
    s.len()
        - s.iter()
            .position(|&c| !is_js_whitespace(c))
            .unwrap_or(s.len())
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

pub(crate) fn string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn literal(value: &[u16], text: Vec<u16>) -> WordPart {
    WordPart::Literal {
        value: string(value),
        text: string(&text),
    }
}

/// `scanBraceExpansion`: the end of a `{a,b}` / `{1..3}` brace expansion at `pos`, if one.
fn scan_brace_expansion(src: &[u16], pos: usize, len: usize) -> Option<usize> {
    let next = if pos + 1 < len { unit(src, pos + 1) } else { 0 };
    if next <= CH_SPACE as u32 || next == CH_RBRACE as u32 {
        return None;
    }
    let mut depth = 1;
    let mut has_sep = false;
    let mut scan = pos + 1;
    while scan < len && depth > 0 {
        let bc = unit(src, scan);
        if bc == CH_LBRACE as u32 {
            depth += 1;
        } else if bc == CH_RBRACE as u32 {
            depth -= 1;
            if depth == 0 {
                break;
            }
        } else if bc <= CH_SPACE as u32
            || bc == CH_SEMI as u32
            || bc == CH_PIPE as u32
            || bc == CH_AMP as u32
        {
            return None;
        } else if depth == 1
            && (bc == CH_COMMA as u32
                || (bc == CH_DOT as u32 && scan + 1 < len && unit(src, scan + 1) == CH_DOT as u32))
        {
            has_sep = true;
        }
        if bc == CH_BACKSLASH as u32 {
            scan += 1;
        }
        scan += 1;
    }
    (depth == 0 && has_sep).then_some(scan + 1)
}

/// The tokenizer over the window `[start, end)` of a source.
pub struct Lexer<'s> {
    src: &'s [u16],
    src_end: usize,
    pos: usize,
    tokens: [TokenValue; 2],
    current: usize,
    has_peek: bool,
    pending_here_docs: Vec<PendingHereDoc>,
    here_doc_fills: Vec<Option<HereDocFill>>,
    errors: Vec<ParseError>,
    build_parts: bool,
    regex_mode: bool,
    ctx: &'s ParseCtx,
    word_text: Vec<u16>,
    word_quoted: bool,
    word_has_expansions: bool,
    word_parts: Option<Vec<WordPart>>,
    redirect_target_pos: usize,
    result_text: Vec<u16>,
    result_has_expansion: bool,
    result_part: Option<WordPart>,
    dq_text: Vec<u16>,
    dq_has_expansions: bool,
    dq_parts: Option<Vec<WordPart>>,
    here_delim: Vec<u16>,
    here_quoted: bool,
}

impl<'s> Lexer<'s> {
    /// A lexer over `src[start..end]` (`end` may lie past the source: JavaScript reads `NaN`).
    pub(crate) fn new(src: &'s [u16], start: usize, end: usize, ctx: &'s ParseCtx) -> Lexer<'s> {
        let mut pos = start;
        if start == 0 && unit(src, 0) == CH_HASH as u32 && unit(src, 1) == CH_BANG as u32 {
            pos = index_of(src, CH_NL, 0).map_or(end, |nl| nl + 1);
        }
        Lexer {
            src,
            src_end: end,
            pos,
            tokens: [TokenValue::default(), TokenValue::default()],
            current: 0,
            has_peek: false,
            pending_here_docs: Vec::new(),
            here_doc_fills: Vec::new(),
            errors: Vec::new(),
            build_parts: false,
            regex_mode: false,
            ctx,
            word_text: Vec::new(),
            word_quoted: false,
            word_has_expansions: false,
            word_parts: None,
            redirect_target_pos: 0,
            result_text: Vec::new(),
            result_has_expansion: false,
            result_part: None,
            dq_text: Vec::new(),
            dq_has_expansions: false,
            dq_parts: None,
            here_delim: Vec::new(),
            here_quoted: false,
        }
    }

    /// `getSource`.
    pub fn get_source(&self) -> &'s [u16] {
        self.src
    }

    /// The lexer's errors (unterminated quotes and backticks).
    pub fn errors(&self) -> &[ParseError] {
        &self.errors
    }

    pub(crate) fn take_errors(&mut self) -> Vec<ParseError> {
        std::mem::take(&mut self.errors)
    }

    pub(crate) fn take_here_doc_fills(&mut self) -> Vec<Option<HereDocFill>> {
        std::mem::take(&mut self.here_doc_fills)
    }

    /// `getPos`.
    pub fn get_pos(&self) -> usize {
        self.pos
    }

    fn at(&self, i: usize) -> u32 {
        unit(self.src, i)
    }

    fn sl(&self, a: usize, b: usize) -> Vec<u16> {
        slice16(self.src, a, b)
    }

    /// `src[i]` appended to a buffer (`undefined` past the end, as JavaScript's `+=` does).
    fn push_unit(&self, buf: &mut Vec<u16>, i: usize) {
        match self.src.get(i) {
            Some(&c) => buf.push(c),
            None => buf.extend("undefined".encode_utf16()),
        }
    }

    fn ct(&self, c: u32) -> u8 {
        if c >= 128 {
            return 0;
        }
        if self.regex_mode
            && (c == CH_LPAREN as u32
                || c == CH_RPAREN as u32
                || c == CH_PIPE as u32
                || c == CH_LT as u32
                || c == CH_GT as u32)
        {
            return 0;
        }
        CHAR_TYPE[c as usize]
    }

    fn resolve_region(&self, inner_start: usize, inner_len: usize) -> Option<Box<Script>> {
        parse_region_in(self.src, inner_start, inner_start + inner_len, self.ctx).map(Box::new)
    }

    /// `buildWordParts`: scans the word at `start_pos` and returns its structure.
    pub(crate) fn build_word_parts(&mut self, start_pos: usize) -> Option<Vec<WordPart>> {
        self.build_parts = true;
        self.pos = start_pos;
        let ch = self.at(start_pos);
        if (ch == CH_LT as u32 || ch == CH_GT as u32)
            && start_pos + 1 < self.src_end
            && self.at(start_pos + 1) == CH_LPAREN as u32
        {
            self.pos = start_pos + 2;
            let inner = self.extract_balanced();
            let text = self.sl(start_pos, self.pos);
            let part = WordPart::ProcessSubstitution {
                text: string(&text),
                operator: if ch == CH_LT as u32 { "<" } else { ">" }.to_string(),
                script: self.resolve_region(start_pos + 2, inner.len()),
            };
            if self.pos < self.src_end {
                self.read_word_text();
                match self.word_parts.as_mut() {
                    Some(parts) => parts.insert(0, part),
                    None => self.word_parts = Some(vec![part]),
                }
            } else {
                self.word_parts = Some(vec![part]);
            }
        } else {
            self.read_word_text();
        }
        self.word_parts.take()
    }

    /// `buildHereDocParts`: the structure of an unquoted here-document body.
    pub(crate) fn build_here_doc_parts(
        &mut self,
        body_pos: usize,
        body_end: usize,
    ) -> Option<Vec<WordPart>> {
        self.build_parts = true;
        let mut parts: Vec<WordPart> = Vec::new();
        let mut lit_buf: Vec<u16> = Vec::new();
        let mut lit_start = body_pos;
        let mut i = body_pos;
        while i < body_end {
            let ch = self.at(i);
            if ch == CH_BACKSLASH as u32 {
                if i + 1 < body_end {
                    let nc = self.at(i + 1);
                    if nc == CH_DOLLAR as u32
                        || nc == CH_BACKTICK as u32
                        || nc == CH_BACKSLASH as u32
                    {
                        lit_buf.push(nc as u16);
                        i += 2;
                        continue;
                    }
                }
                lit_buf.push(CH_BACKSLASH);
                i += 1;
                continue;
            }
            if ch == CH_DOLLAR as u32 || ch == CH_BACKTICK as u32 {
                if !lit_buf.is_empty() {
                    parts.push(literal(&lit_buf, self.sl(lit_start, i)));
                    lit_buf.clear();
                }
                lit_start = i;
                self.pos = i;
                if ch == CH_DOLLAR as u32 {
                    self.read_dollar();
                } else {
                    self.read_backtick_expansion();
                }
                match self.result_part.take() {
                    Some(part) => {
                        parts.push(part);
                        lit_start = self.pos;
                    }
                    None => lit_buf.extend(self.sl(i, self.pos)),
                }
                i = self.pos;
                continue;
            }
            self.push_unit(&mut lit_buf, i);
            i += 1;
        }
        if !lit_buf.is_empty() {
            parts.push(literal(&lit_buf, self.sl(lit_start, i)));
        }
        let structured =
            parts.len() > 1 || (parts.len() == 1 && !matches!(parts[0], WordPart::Literal { .. }));
        structured.then_some(parts)
    }

    /// `registerHereDocTarget`: the first pending here-document without a target gets `slot`.
    pub(crate) fn register_here_doc_target(&mut self, slot: usize) {
        if let Some(pending) = self
            .pending_here_docs
            .iter_mut()
            .find(|pending| pending.target.is_none())
        {
            pending.target = Some(slot);
        }
    }

    /// `readTestRegexWord`: the right operand of `=~` (parentheses, `|`, `<`, `>` are plain).
    pub fn read_test_regex_word(&mut self) -> TokenValue {
        self.has_peek = false;
        self.regex_mode = true;
        self.skip_spaces_and_tabs();
        let start = self.pos;
        self.read_word(self.current, LexContext::Normal, start);
        self.regex_mode = false;
        self.tokens[self.current].clone()
    }

    /// `readCStyleForExprs`: the three expressions of `for ((init; test; update))`, called with
    /// the position after the first `(`.
    pub fn read_c_style_for_exprs(&mut self) -> CStyleForExprs {
        self.has_peek = false;
        let len = self.src_end;
        while self.pos < len
            && (self.at(self.pos) == CH_SPACE as u32 || self.at(self.pos) == CH_TAB as u32)
        {
            self.pos += 1;
        }
        if self.pos < len && self.at(self.pos) == CH_LPAREN as u32 {
            self.pos += 1;
        }
        let mut starts = [self.pos, 0, 0];
        let mut out = CStyleForExprs {
            texts: [Vec::new(), Vec::new(), Vec::new()],
            positions: [0, 0, 0],
        };
        let mut part_idx = 0;
        let mut depth = 1;
        let mut part_start = self.pos;
        while self.pos < len && depth > 0 {
            let c = self.at(self.pos);
            if c == CH_LPAREN as u32 {
                depth += 1;
                self.pos += 1;
            } else if c == CH_RPAREN as u32 {
                depth -= 1;
                if depth == 0 {
                    let raw = self.sl(part_start, self.pos);
                    out.texts[part_idx] = js_trim(&raw).to_vec();
                    out.positions[part_idx] = starts[part_idx] + raw.len() - trim_start_len(&raw);
                    self.pos += 1;
                    while self.pos < len
                        && (self.at(self.pos) == CH_SPACE as u32
                            || self.at(self.pos) == CH_TAB as u32)
                    {
                        self.pos += 1;
                    }
                    if self.pos < len && self.at(self.pos) == CH_RPAREN as u32 {
                        self.pos += 1;
                    }
                    break;
                }
                self.pos += 1;
            } else if c == CH_SEMI as u32 && depth == 1 {
                let raw = self.sl(part_start, self.pos);
                out.texts[part_idx] = js_trim(&raw).to_vec();
                out.positions[part_idx] = starts[part_idx] + raw.len() - trim_start_len(&raw);
                if part_idx < 2 {
                    part_idx += 1;
                }
                self.pos += 1;
                part_start = self.pos;
                starts[part_idx] = part_start;
            } else if c == CH_SQUOTE as u32 {
                self.pos += 1;
                self.skip_sq();
            } else if c == CH_DQUOTE as u32 {
                self.pos += 1;
                self.skip_dq();
            } else {
                self.pos += 1;
            }
        }
        out
    }

    /// The next token without consuming it.
    pub fn peek(&mut self, ctx: LexContext) -> &TokenValue {
        let next = 1 - self.current;
        if !self.has_peek {
            self.read_next(next, ctx);
            self.has_peek = true;
        }
        &self.tokens[next]
    }

    /// The next token.
    pub fn next(&mut self, ctx: LexContext) -> &TokenValue {
        if self.has_peek {
            self.has_peek = false;
            self.current = 1 - self.current;
            return &self.tokens[self.current];
        }
        self.read_next(self.current, ctx);
        &self.tokens[self.current]
    }

    /// Which of the two token objects `next` returned last (the original hands out references
    /// to two reused objects; a caller that keeps one across later reads sees it overwritten).
    pub(crate) fn current_slot(&self) -> usize {
        self.current
    }

    /// The token object `slot` as it is now.
    pub(crate) fn slot(&self, slot: usize) -> &TokenValue {
        &self.tokens[slot]
    }

    /// `unshift`: makes `tok` the peeked token.
    pub fn unshift(&mut self, tok: &TokenValue) {
        self.tokens[1 - self.current].copy_from(tok);
        self.has_peek = true;
    }

    fn set_token(&mut self, slot: usize, token: Token, value: Vec<u16>, pos: usize, end: usize) {
        let out = &mut self.tokens[slot];
        out.token = token;
        out.value = value;
        out.pos = pos;
        out.end = end;
        out.file_descriptor = None;
        out.variable_name = None;
        out.content = None;
    }

    fn read_next(&mut self, slot: usize, ctx: LexContext) {
        let len = self.src_end;
        loop {
            if self.ctx.failed() {
                let pos = self.pos;
                self.set_token(slot, Token::Eof, Vec::new(), pos, pos);
                return;
            }
            let mut pos = self.pos;
            while pos < len {
                let ch = self.at(pos);
                if ch == CH_SPACE as u32 || ch == CH_TAB as u32 {
                    pos += 1;
                    continue;
                }
                if ch == CH_BACKSLASH as u32 && pos + 1 < len && self.at(pos + 1) == CH_NL as u32 {
                    pos += 2;
                    continue;
                }
                if ch == CH_NL as u32 && ctx == LexContext::TestMode {
                    pos += 1;
                    continue;
                }
                break;
            }
            self.pos = pos;
            if pos >= len {
                self.set_token(slot, Token::Eof, Vec::new(), pos, pos);
                return;
            }
            let token_start = pos;
            let ch = self.at(pos);
            if ch == CH_HASH as u32 {
                while self.pos < len && self.at(self.pos) != CH_NL as u32 {
                    self.pos += 1;
                }
                continue;
            }
            if ch == CH_NL as u32 {
                self.pos += 1;
                self.consume_pending_here_docs();
                let end = self.pos;
                self.set_token(slot, Token::Newline, vec![CH_NL], token_start, end);
                return;
            }
            if ctx == LexContext::TestMode && (ch == CH_LT as u32 || ch == CH_GT as u32) {
                self.pos += 1;
                let end = self.pos;
                self.set_token(slot, Token::Word, vec![ch as u16], token_start, end);
                return;
            }
            if self.try_read_operator(slot, ch, ctx, token_start) {
                return;
            }
            self.read_word(slot, ctx, token_start);
            return;
        }
    }

    fn op(&mut self, slot: usize, token: Token, text: &str, width: usize, token_start: usize) {
        self.pos += width;
        let end = self.pos;
        self.set_token(slot, token, utf16(text), token_start, end);
    }

    fn try_read_operator(
        &mut self,
        slot: usize,
        ch: u32,
        ctx: LexContext,
        token_start: usize,
    ) -> bool {
        let pos = self.pos;
        let next = if pos + 1 < self.src_end {
            self.at(pos + 1)
        } else {
            0
        };
        match ch as u16 {
            _ if ch >= 128 => false,
            CH_SEMI => {
                if next == CH_SEMI as u32 {
                    if pos + 2 < self.src_end && self.at(pos + 2) == CH_AMP as u32 {
                        self.op(slot, Token::DoubleSemiAmp, ";;&", 3, token_start);
                    } else {
                        self.op(slot, Token::DoubleSemi, ";;", 2, token_start);
                    }
                } else if next == CH_AMP as u32 {
                    self.op(slot, Token::SemiAmp, ";&", 2, token_start);
                } else {
                    self.op(slot, Token::Semi, ";", 1, token_start);
                }
                true
            }
            CH_PIPE => {
                if next == CH_PIPE as u32 {
                    self.op(slot, Token::Or, "||", 2, token_start);
                } else if next == CH_AMP as u32 {
                    self.op(slot, Token::Pipe, "|&", 2, token_start);
                } else {
                    self.op(slot, Token::Pipe, "|", 1, token_start);
                }
                true
            }
            CH_AMP => {
                if next == CH_AMP as u32 {
                    self.op(slot, Token::And, "&&", 2, token_start);
                    return true;
                }
                if next == CH_GT as u32 {
                    self.pos += 2;
                    let append = self.pos < self.src_end && self.at(self.pos) == CH_GT as u32;
                    if append {
                        self.pos += 1;
                    }
                    self.skip_spaces_and_tabs();
                    self.redirect_target_pos = self.pos;
                    if self.pos < self.src_end && self.at(self.pos) != CH_NL as u32 {
                        self.read_word_text();
                    }
                    self.redirect_token(slot, if append { "&>>" } else { "&>" }, token_start);
                    return true;
                }
                self.op(slot, Token::Amp, "&", 1, token_start);
                true
            }
            CH_LPAREN => {
                if ctx == LexContext::CommandStart && next == CH_LPAREN as u32 {
                    self.read_arithmetic_command(slot, token_start);
                    return true;
                }
                self.op(slot, Token::LParen, "(", 1, token_start);
                true
            }
            CH_RPAREN => {
                self.op(slot, Token::RParen, ")", 1, token_start);
                true
            }
            CH_LT | CH_GT => self.read_redirection(slot, token_start),
            _ => false,
        }
    }

    fn read_redirection(&mut self, slot: usize, token_start: usize) -> bool {
        let ch = self.at(self.pos);
        let op: &str;
        if ch == CH_LT as u32 {
            self.pos += 1;
            let next = if self.pos < self.src_end {
                self.at(self.pos)
            } else {
                0
            };
            if next == CH_LT as u32 {
                self.pos += 1;
                let third = if self.pos < self.src_end {
                    self.at(self.pos)
                } else {
                    0
                };
                if third == CH_LT as u32 {
                    self.pos += 1;
                    self.skip_spaces_and_tabs();
                    self.redirect_target_pos = self.pos;
                    if self.pos < self.src_end && self.at(self.pos) != CH_NL as u32 {
                        self.read_word_text();
                    }
                    self.redirect_token(slot, "<<<", token_start);
                    return true;
                }
                let dash = third == CH_DASH as u32;
                if dash {
                    self.pos += 1;
                }
                self.skip_spaces_and_tabs();
                self.read_here_doc_delimiter();
                self.pending_here_docs.push(PendingHereDoc {
                    delimiter: self.here_delim.clone(),
                    strip: dash,
                    quoted: self.here_quoted,
                    target: None,
                });
                let end = self.pos;
                self.set_token(
                    slot,
                    Token::Redirect,
                    utf16(if dash { "<<-" } else { "<<" }),
                    token_start,
                    end,
                );
                self.tokens[slot].content = Some(self.here_delim.clone());
                return true;
            }
            if next == CH_LPAREN as u32 {
                self.read_process_substitution(slot, token_start);
                return true;
            }
            if next == CH_GT as u32 {
                op = "<>";
                self.pos += 1;
            } else if next == CH_AMP as u32 {
                op = "<&";
                self.pos += 1;
            } else {
                op = "<";
            }
        } else {
            self.pos += 1;
            let next = if self.pos < self.src_end {
                self.at(self.pos)
            } else {
                0
            };
            if next == CH_LPAREN as u32 {
                self.read_process_substitution(slot, token_start);
                return true;
            }
            if next == CH_GT as u32 {
                op = ">>";
                self.pos += 1;
            } else if next == CH_AMP as u32 {
                op = ">&";
                self.pos += 1;
            } else if next == CH_PIPE as u32 {
                op = ">|";
                self.pos += 1;
            } else {
                op = ">";
            }
        }
        self.skip_spaces_and_tabs();
        if self.pos < self.src_end {
            let nc = self.at(self.pos);
            if (nc == CH_LT as u32 || nc == CH_GT as u32)
                && self.pos + 1 < self.src_end
                && self.at(self.pos + 1) == CH_LPAREN as u32
            {
                let ps_start = self.pos;
                self.pos += 2;
                self.extract_balanced();
                let ps_text = self.sl(ps_start, self.pos);
                let end = self.pos;
                self.set_token(slot, Token::Redirect, utf16(op), token_start, end);
                let out = &mut self.tokens[slot];
                out.content = Some(ps_text);
                out.target_pos = ps_start;
                out.target_end = end;
                return true;
            }
            self.redirect_target_pos = self.pos;
            if nc != CH_NL as u32 {
                self.read_word_text();
            }
        }
        self.redirect_token(slot, op, token_start);
        true
    }

    fn redirect_token(&mut self, slot: usize, operator: &str, token_start: usize) {
        let end = self.pos;
        self.set_token(slot, Token::Redirect, utf16(operator), token_start, end);
        let out = &mut self.tokens[slot];
        out.content = Some(self.word_text.clone());
        out.target_pos = self.redirect_target_pos;
        out.target_end = end;
    }

    fn read_process_substitution(&mut self, slot: usize, token_start: usize) {
        self.pos += 1;
        self.extract_balanced();
        let text = self.sl(token_start, self.pos);
        let end = self.pos;
        self.set_token(slot, Token::Word, text, token_start, end);
    }

    fn read_here_doc_delimiter(&mut self) {
        let len = self.src_end;
        let mut delimiter: Vec<u16> = Vec::new();
        if self.pos < len && self.at(self.pos) == CH_SQUOTE as u32 {
            self.pos += 1;
            let start = self.pos;
            while self.pos < len && self.at(self.pos) != CH_SQUOTE as u32 {
                self.pos += 1;
            }
            self.here_delim = self.sl(start, self.pos);
            if self.pos < len {
                self.pos += 1;
            }
            self.here_quoted = true;
        } else if self.pos < len && self.at(self.pos) == CH_DQUOTE as u32 {
            self.pos += 1;
            while self.pos < len && self.at(self.pos) != CH_DQUOTE as u32 {
                if self.at(self.pos) == CH_BACKSLASH as u32 {
                    self.pos += 1;
                }
                self.push_unit(&mut delimiter, self.pos);
                self.pos += 1;
            }
            if self.pos < len {
                self.pos += 1;
            }
            self.here_delim = delimiter;
            self.here_quoted = true;
        } else if self.pos < len && self.at(self.pos) == CH_BACKSLASH as u32 {
            while self.pos < len {
                let c = self.at(self.pos);
                if c < 128 && self.ct(c) & 1 != 0 {
                    break;
                }
                if c == CH_BACKSLASH as u32 {
                    self.pos += 1;
                }
                if self.pos < len {
                    self.push_unit(&mut delimiter, self.pos);
                    self.pos += 1;
                }
            }
            self.here_delim = delimiter;
            self.here_quoted = true;
        } else {
            let start = self.pos;
            while self.pos < len {
                let c = self.at(self.pos);
                if c < 128 && self.ct(c) & 1 != 0 {
                    break;
                }
                self.pos += 1;
            }
            self.here_delim = self.sl(start, self.pos);
            self.here_quoted = false;
        }
    }

    fn consume_pending_here_docs(&mut self) {
        let pending = std::mem::take(&mut self.pending_here_docs);
        for here_doc in pending {
            let body_pos = self.pos;
            let body = self.read_here_doc_body(&here_doc.delimiter, here_doc.strip);
            if let Some(slot) = here_doc.target {
                let mut fill = HereDocFill {
                    content: string(&body),
                    quoted: here_doc.quoted,
                    body: None,
                };
                if !here_doc.quoted && !body.is_empty() {
                    fill.body = self.parse_here_doc_body(&body, body_pos);
                }
                if self.here_doc_fills.len() <= slot {
                    self.here_doc_fills.resize(slot + 1, None);
                }
                self.here_doc_fills[slot] = Some(fill);
            }
        }
    }

    fn read_here_doc_body(&mut self, delimiter: &[u16], strip: bool) -> Vec<u16> {
        let len = self.src_end;
        let d_len = delimiter.len();
        let body_start = self.pos;
        while self.pos < len {
            let mut line_start = self.pos;
            let line_end = index_of(self.src, CH_NL, self.pos).unwrap_or(len);
            if strip {
                while line_start < line_end && self.at(line_start) == CH_TAB as u32 {
                    line_start += 1;
                }
            }
            if line_end >= line_start
                && line_end - line_start == d_len
                && (d_len == 0 || self.src.get(line_start..line_start + d_len) == Some(delimiter))
            {
                let body = self.sl(body_start, self.pos);
                self.pos = if line_end < len {
                    line_end + 1
                } else {
                    line_end
                };
                return body;
            }
            self.pos = if line_end < len {
                line_end + 1
            } else {
                line_end
            };
        }
        self.sl(body_start, self.pos)
    }

    /// `parseHereDocBody`: the body as a word when it holds an expansion.
    fn parse_here_doc_body(&mut self, body: &[u16], body_pos: usize) -> Option<Word> {
        let mut has_expansion = false;
        let mut i = 0;
        while i < body.len() {
            let c = body[i];
            if c == CH_BACKTICK {
                has_expansion = true;
                break;
            }
            if c == CH_DOLLAR {
                let next = unit(body, i + 1);
                if next == CH_LBRACE as u32
                    || next == CH_LPAREN as u32
                    || next == CH_DOLLAR as u32
                    || (CH_LOWER_A as u32..=CH_LOWER_Z as u32).contains(&next)
                    || (CH_UPPER_A as u32..=CH_UPPER_Z as u32).contains(&next)
                    || next == CH_UNDERSCORE as u32
                    || next == CH_BANG as u32
                    || next == CH_HASH as u32
                    || next == CH_AT as u32
                    || next == CH_STAR as u32
                    || next == CH_QUESTION as u32
                    || next == CH_DASH as u32
                    || (CH_0 as u32..=CH_9 as u32).contains(&next)
                {
                    has_expansion = true;
                    break;
                }
            }
            if c == CH_BACKSLASH {
                i += 1;
            }
            i += 1;
        }
        if !has_expansion {
            return None;
        }
        let end = body_pos + body.len();
        let parts = super::parts::compute_here_doc_body_parts(self.src, body_pos, end, self.ctx);
        Some(super::parts::resolved_word(
            string(body),
            body_pos,
            end,
            parts,
        ))
    }

    fn read_word(&mut self, slot: usize, ctx: LexContext, token_start: usize) {
        self.read_word_text();
        let text = self.word_text.clone();
        let has_expansions = self.word_has_expansions;
        let quoted = self.word_quoted;
        let word_end = self.pos;
        if ctx == LexContext::CommandStart {
            if !has_expansions && !quoted {
                let fc = unit(&text, 0);
                if (((CH_LOWER_A as u32..=CH_LOWER_Z as u32).contains(&fc) && text.len() <= 8)
                    || fc == CH_BANG as u32
                    || fc == CH_LBRACE as u32
                    || fc == CH_RBRACE as u32)
                    && let Some(token) = reserved_word(&text)
                {
                    self.set_token(slot, token, text, token_start, word_end);
                    return;
                }
                if fc == CH_LBRACKET as u32 && text == [CH_LBRACKET, CH_LBRACKET] {
                    self.set_token(slot, Token::DblLBracket, text, token_start, word_end);
                    return;
                }
            }
            if is_assignment_word(&text) {
                self.set_token(slot, Token::Assignment, text, token_start, word_end);
                return;
            }
        }
        if !has_expansions && !quoted && text == [CH_RBRACKET, CH_RBRACKET] {
            self.set_token(slot, Token::DblRBracket, text, token_start, word_end);
            return;
        }
        if !has_expansions && self.pos < self.src_end {
            let nc = self.at(self.pos);
            if nc == CH_LT as u32 || nc == CH_GT as u32 {
                if is_all_digits(&text) {
                    let fd = string(&text).parse::<f64>().unwrap_or(f64::NAN);
                    if self.read_redirection(slot, token_start) {
                        self.tokens[slot].file_descriptor = Some(fd);
                        return;
                    }
                }
                if unit(&text, 0) == CH_LBRACE as u32
                    && text.last() == Some(&CH_RBRACE)
                    && text.len() > 2
                {
                    let name = text[1..text.len() - 1].to_vec();
                    if self.read_redirection(slot, token_start) {
                        self.tokens[slot].variable_name = Some(name);
                        return;
                    }
                }
            }
        }
        self.set_token(slot, Token::Word, text, token_start, word_end);
    }

    fn read_word_text(&mut self) {
        let len = self.src_end;
        let mut pos = self.pos;
        let fast_start = pos;
        while pos < len {
            let c = self.at(pos);
            if c < 128 && self.ct(c) != 0 {
                break;
            }
            pos += 1;
        }
        let exit_ch = if pos < len { self.at(pos) } else { 0 };
        if pos >= len
            || (self.ct(exit_ch) & 1 != 0
                && !(exit_ch == CH_LPAREN as u32
                    && pos > fast_start
                    && extglob_prefix(self.at(pos - 1))))
        {
            self.pos = pos;
            self.word_text = self.sl(fast_start, pos);
            self.word_quoted = false;
            self.word_has_expansions = false;
            if self.build_parts {
                self.word_parts = None;
            }
            return;
        }
        let mut text = self.sl(fast_start, pos);
        let mut quoted = false;
        let mut has_expansions = false;
        let bp = self.build_parts;
        let mut parts: Vec<WordPart> = Vec::new();
        let mut lit_buf: Vec<u16> = Vec::new();
        let mut lit_start = 0;
        if bp {
            lit_buf = text.clone();
            lit_start = fast_start;
        }
        macro_rules! flush {
            ($until:expr) => {
                if !lit_buf.is_empty() {
                    parts.push(literal(&lit_buf, self.sl(lit_start, $until)));
                    lit_buf.clear();
                }
            };
        }
        while pos < len {
            let ch = self.at(pos);
            if ch >= 128 || self.ct(ch) == 0 {
                let run_start = pos;
                pos += 1;
                while pos < len {
                    let c = self.at(pos);
                    if c < 128 && self.ct(c) != 0 {
                        break;
                    }
                    pos += 1;
                }
                let chunk = self.sl(run_start, pos);
                text.extend_from_slice(&chunk);
                if bp {
                    lit_buf.extend_from_slice(&chunk);
                }
                continue;
            }
            if self.ct(ch) & 1 != 0 {
                if ch == CH_LPAREN as u32
                    && let Some(&prefix_char) = text.last()
                    && extglob_prefix(prefix_char as u32)
                {
                    pos += 1;
                    let inner_start = pos;
                    let mut depth = 1;
                    while pos < len && depth > 0 {
                        let c = self.at(pos);
                        if c == CH_LPAREN as u32 {
                            depth += 1;
                        } else if c == CH_RPAREN as u32 {
                            depth -= 1;
                        }
                        pos += 1;
                    }
                    let pattern = self.sl(inner_start, pos.wrapping_sub(1));
                    let mut eg = vec![CH_LPAREN];
                    eg.extend(self.sl(inner_start, pos));
                    text.extend_from_slice(&eg);
                    if bp && prefix_char != CH_EQ {
                        if !lit_buf.is_empty() {
                            let trimmed = slice_to_last(&lit_buf, 0);
                            if !trimmed.is_empty() {
                                parts.push(literal(
                                    &trimmed,
                                    self.sl(lit_start, inner_start.saturating_sub(2)),
                                ));
                            }
                            lit_buf.clear();
                        }
                        let op = extglob_op(prefix_char);
                        let mut full_text = utf16(op);
                        full_text.extend_from_slice(&eg);
                        parts.push(WordPart::ExtendedGlob {
                            text: string(&full_text),
                            operator: op.to_string(),
                            pattern: string(&pattern),
                        });
                        lit_start = pos;
                    } else if bp {
                        lit_buf.extend_from_slice(&eg);
                    }
                    continue;
                }
                break;
            }
            if ch == CH_BACKSLASH as u32 {
                pos += 1;
                if pos < len {
                    if self.at(pos) == CH_NL as u32 {
                        pos += 1;
                    } else {
                        quoted = true;
                        self.push_unit(&mut text, pos);
                        if bp {
                            self.push_unit(&mut lit_buf, pos);
                        }
                        pos += 1;
                    }
                }
                continue;
            }
            if ch == CH_SQUOTE as u32 {
                let sq_start = pos;
                quoted = true;
                pos += 1;
                let start = pos;
                while pos < len && self.at(pos) != CH_SQUOTE as u32 {
                    pos += 1;
                }
                let value = self.sl(start, pos);
                text.extend_from_slice(&value);
                if pos < len {
                    pos += 1;
                } else {
                    self.errors.push(ParseError {
                        message: "unterminated single quote".to_string(),
                        pos: start - 1,
                    });
                }
                if bp {
                    flush!(sq_start);
                    parts.push(WordPart::SingleQuoted {
                        value: string(&value),
                        text: string(&self.sl(sq_start, pos)),
                    });
                    lit_start = pos;
                }
                continue;
            }
            if ch == CH_DQUOTE as u32 {
                let dq_start = pos;
                quoted = true;
                pos += 1;
                self.pos = pos;
                self.read_double_quoted();
                pos = self.pos;
                text.extend_from_slice(&self.dq_text);
                if self.dq_has_expansions {
                    has_expansions = true;
                }
                if bp {
                    flush!(dq_start);
                    let part = self.double_quoted_part(dq_start, pos);
                    parts.push(part);
                    lit_start = pos;
                }
                continue;
            }
            if ch == CH_DOLLAR as u32 {
                let dollar_start = pos;
                self.pos = pos;
                self.read_dollar();
                pos = self.pos;
                text.extend_from_slice(&self.result_text);
                if self.result_has_expansion {
                    has_expansions = true;
                }
                if bp {
                    match self.result_part.take() {
                        Some(part) => {
                            flush!(dollar_start);
                            parts.push(part);
                            lit_start = pos;
                        }
                        None => lit_buf.extend_from_slice(&self.result_text),
                    }
                }
                continue;
            }
            if ch == CH_BACKTICK as u32 {
                let bt_start = pos;
                self.pos = pos;
                self.read_backtick_expansion();
                pos = self.pos;
                text.extend_from_slice(&self.result_text);
                has_expansions = true;
                if bp {
                    flush!(bt_start);
                    if let Some(part) = self.result_part.take() {
                        parts.push(part);
                    }
                    lit_start = pos;
                }
                continue;
            }
            if ch == CH_LBRACE as u32 {
                if let Some(brace_end) = scan_brace_expansion(self.src, pos, len) {
                    let brace_text = self.sl(pos, brace_end);
                    text.extend_from_slice(&brace_text);
                    if bp {
                        flush!(pos);
                        parts.push(WordPart::BraceExpansion {
                            text: string(&brace_text),
                        });
                        lit_start = brace_end;
                    }
                    pos = brace_end;
                    continue;
                }
                text.push(CH_LBRACE);
                if bp {
                    lit_buf.push(CH_LBRACE);
                }
                pos += 1;
                continue;
            }
            pos += 1;
        }
        if bp && !lit_buf.is_empty() {
            parts.push(literal(&lit_buf, self.sl(lit_start, pos)));
        }
        self.pos = pos;
        self.word_text = text;
        self.word_quoted = quoted;
        self.word_has_expansions = has_expansions;
        if bp {
            self.word_parts = structured(parts);
        }
    }

    /// The `DoubleQuoted` part of `"..."` from `dq_start` to `end` (after `readDoubleQuoted`).
    fn double_quoted_part(&mut self, dq_start: usize, end: usize) -> WordPart {
        let parts = match self.dq_parts.take() {
            Some(parts) => parts,
            None => vec![literal(
                &self.dq_text,
                self.sl(dq_start + 1, end.wrapping_sub(1)),
            )],
        };
        WordPart::DoubleQuoted {
            text: string(&self.sl(dq_start, end)),
            parts,
        }
    }

    fn read_inner_word_text(&mut self) {
        let len = self.src_end;
        let mut pos = self.pos;
        let mut text: Vec<u16> = Vec::new();
        let bp = self.build_parts;
        let mut parts: Vec<WordPart> = Vec::new();
        let mut lit_buf: Vec<u16> = Vec::new();
        let mut lit_start = if bp { pos } else { 0 };
        macro_rules! flush {
            ($until:expr) => {
                if !lit_buf.is_empty() {
                    parts.push(literal(&lit_buf, self.sl(lit_start, $until)));
                    lit_buf.clear();
                }
            };
        }
        while pos < len {
            let ch = self.at(pos);
            if ch == CH_BACKSLASH as u32 {
                pos += 1;
                if pos < len {
                    if self.at(pos) == CH_NL as u32 {
                        pos += 1;
                    } else {
                        self.push_unit(&mut text, pos);
                        if bp {
                            self.push_unit(&mut lit_buf, pos);
                        }
                        pos += 1;
                    }
                }
                continue;
            }
            if ch == CH_SQUOTE as u32 {
                let sq_start = pos;
                pos += 1;
                let start = pos;
                while pos < len && self.at(pos) != CH_SQUOTE as u32 {
                    pos += 1;
                }
                let value = self.sl(start, pos);
                text.extend_from_slice(&value);
                if pos < len {
                    pos += 1;
                }
                if bp {
                    flush!(sq_start);
                    parts.push(WordPart::SingleQuoted {
                        value: string(&value),
                        text: string(&self.sl(sq_start, pos)),
                    });
                    lit_start = pos;
                }
                continue;
            }
            if ch == CH_DQUOTE as u32 {
                let dq_start = pos;
                pos += 1;
                self.pos = pos;
                self.read_double_quoted();
                pos = self.pos;
                text.extend_from_slice(&self.dq_text);
                if bp {
                    flush!(dq_start);
                    let part = self.double_quoted_part(dq_start, pos);
                    parts.push(part);
                    lit_start = pos;
                }
                continue;
            }
            if ch == CH_DOLLAR as u32 {
                let dollar_start = pos;
                self.pos = pos;
                self.read_dollar();
                pos = self.pos;
                text.extend_from_slice(&self.result_text);
                if bp {
                    match self.result_part.take() {
                        Some(part) => {
                            flush!(dollar_start);
                            parts.push(part);
                            lit_start = pos;
                        }
                        None => lit_buf.extend_from_slice(&self.result_text),
                    }
                }
                continue;
            }
            if ch == CH_BACKTICK as u32 {
                let bt_start = pos;
                self.pos = pos;
                self.read_backtick_expansion();
                pos = self.pos;
                text.extend_from_slice(&self.result_text);
                if bp {
                    flush!(bt_start);
                    if let Some(part) = self.result_part.take() {
                        parts.push(part);
                    }
                    lit_start = pos;
                }
                continue;
            }
            self.push_unit(&mut text, pos);
            if bp {
                self.push_unit(&mut lit_buf, pos);
            }
            pos += 1;
        }
        if bp && !lit_buf.is_empty() {
            parts.push(literal(&lit_buf, self.sl(lit_start, pos)));
        }
        self.pos = pos;
        self.word_text = text;
        self.word_quoted = false;
        self.word_has_expansions = false;
        if bp {
            self.word_parts = structured(parts);
        }
    }

    /// `parseSubFieldWord`: a word of a parameter expansion (operand, slice bound, pattern),
    /// scanned in place over `[start, end)`.
    fn parse_sub_field_word(&mut self, start: usize, end: usize) -> Word {
        if start >= end {
            return Word::plain(String::new(), start, start);
        }
        if !self.ctx.enter() {
            return Word::plain(String::new(), start, start);
        }
        let saved_end = self.src_end;
        let saved_pos = self.pos;
        let saved_text = std::mem::take(&mut self.word_text);
        let saved_parts = self.word_parts.take();
        let saved_quoted = self.word_quoted;
        self.src_end = end;
        self.pos = start;
        self.read_inner_word_text();
        let parts = if self.build_parts {
            self.word_parts.take()
        } else {
            None
        };
        let word = Word::new(string(&self.sl(start, end)), start, end, parts);
        self.src_end = saved_end;
        self.pos = saved_pos;
        self.word_text = saved_text;
        self.word_parts = saved_parts;
        self.word_quoted = saved_quoted;
        self.ctx.leave();
        word
    }

    fn skip_sq(&mut self) {
        while self.pos < self.src_end && self.at(self.pos) != CH_SQUOTE as u32 {
            self.pos += 1;
        }
        if self.pos < self.src_end {
            self.pos += 1;
        }
    }

    /// `skipDQ` (recursive through `$(...)` and `${...}`; bounded by the nesting limit).
    fn skip_dq(&mut self) {
        if !self.ctx.enter() {
            self.pos = self.src_end;
            return;
        }
        self.skip_dq_body();
        self.ctx.leave();
    }

    fn skip_dq_body(&mut self) {
        let len = self.src_end;
        while self.pos < len {
            let ch = self.at(self.pos);
            if ch == CH_DQUOTE as u32 {
                self.pos += 1;
                return;
            }
            if ch == CH_BACKSLASH as u32 {
                self.pos += 2;
                continue;
            }
            if ch == CH_DOLLAR as u32 && self.pos + 1 < len {
                let next = self.at(self.pos + 1);
                if next == CH_LPAREN as u32 {
                    self.pos += 2;
                    self.extract_balanced();
                    continue;
                }
                if next == CH_LBRACE as u32 {
                    self.pos += 2;
                    let mut d = 1;
                    while self.pos < len && d > 0 {
                        let c = self.at(self.pos);
                        if c == CH_RBRACE as u32 {
                            d -= 1;
                            if d == 0 {
                                self.pos += 1;
                                break;
                            }
                        } else if c == CH_LBRACE as u32
                            && self.pos > 0
                            && self.at(self.pos - 1) == CH_DOLLAR as u32
                        {
                            d += 1;
                        } else if c == CH_BACKSLASH as u32 {
                            self.pos += 1;
                        } else if c == CH_SQUOTE as u32 {
                            self.pos += 1;
                            self.skip_sq();
                            continue;
                        } else if c == CH_DQUOTE as u32 {
                            self.pos += 1;
                            self.skip_dq();
                            continue;
                        }
                        self.pos += 1;
                    }
                    continue;
                }
            }
            if ch == CH_BACKTICK as u32 {
                self.pos += 1;
                while self.pos < len && self.at(self.pos) != CH_BACKTICK as u32 {
                    if self.at(self.pos) == CH_BACKSLASH as u32 {
                        self.pos += 1;
                    }
                    self.pos += 1;
                }
                if self.pos < len {
                    self.pos += 1;
                }
                continue;
            }
            self.pos += 1;
        }
    }

    fn skip_spaces_and_tabs(&mut self) {
        let len = self.src_end;
        while self.pos < len {
            let ch = self.at(self.pos);
            if ch == CH_SPACE as u32 || ch == CH_TAB as u32 {
                self.pos += 1;
            } else if ch == CH_BACKSLASH as u32
                && self.pos + 1 < len
                && self.at(self.pos + 1) == CH_NL as u32
            {
                self.pos += 2;
            } else {
                break;
            }
        }
    }

    fn read_double_quoted(&mut self) {
        let len = self.src_end;
        let content_start = self.pos;
        let mut has_expansions = false;
        let bp = self.build_parts;
        if !bp {
            let mut p = self.pos;
            while p < len {
                let c = self.at(p);
                if c == CH_DQUOTE as u32 {
                    self.dq_text = self.sl(content_start, p);
                    self.pos = p + 1;
                    self.dq_has_expansions = false;
                    self.dq_parts = None;
                    return;
                }
                if c == CH_DOLLAR as u32 || c == CH_BACKTICK as u32 || c == CH_BACKSLASH as u32 {
                    break;
                }
                p += 1;
            }
        }
        let mut text: Vec<u16> = Vec::new();
        let mut parts: Option<Vec<WordPart>> = None;
        let mut lit_buf: Vec<u16> = Vec::new();
        let mut lit_start = if bp { self.pos } else { 0 };
        while self.pos < len && self.at(self.pos) != CH_DQUOTE as u32 {
            let run_start = self.pos;
            while self.pos < len {
                let c = self.at(self.pos);
                if c == CH_DQUOTE as u32
                    || c == CH_BACKSLASH as u32
                    || c == CH_DOLLAR as u32
                    || c == CH_BACKTICK as u32
                {
                    break;
                }
                self.pos += 1;
            }
            if self.pos > run_start {
                let chunk = self.sl(run_start, self.pos);
                text.extend_from_slice(&chunk);
                if bp {
                    lit_buf.extend_from_slice(&chunk);
                }
            }
            if self.pos >= len || self.at(self.pos) == CH_DQUOTE as u32 {
                break;
            }
            let ch = self.at(self.pos);
            if ch == CH_BACKSLASH as u32 {
                self.pos += 1;
                if self.pos < len {
                    let next = self.at(self.pos);
                    if next == CH_NL as u32 {
                        self.pos += 1;
                        continue;
                    }
                    if !(next == CH_DOLLAR as u32
                        || next == CH_BACKTICK as u32
                        || next == CH_DQUOTE as u32
                        || next == CH_BACKSLASH as u32)
                    {
                        text.push(CH_BACKSLASH);
                        if bp {
                            lit_buf.push(CH_BACKSLASH);
                        }
                    }
                    self.push_unit(&mut text, self.pos);
                    if bp {
                        self.push_unit(&mut lit_buf, self.pos);
                    }
                    self.pos += 1;
                }
                continue;
            }
            if ch == CH_DOLLAR as u32 {
                if self.pos + 1 < len && self.at(self.pos + 1) == CH_DQUOTE as u32 {
                    text.push(CH_DOLLAR);
                    if bp {
                        lit_buf.push(CH_DOLLAR);
                    }
                    self.pos += 1;
                    continue;
                }
                let exp_start = self.pos;
                self.read_dollar();
                text.extend_from_slice(&self.result_text);
                if self.result_has_expansion {
                    has_expansions = true;
                }
                if bp {
                    match self.result_part.take() {
                        Some(part) if is_dq_child(&part) => {
                            let list = parts.get_or_insert_with(Vec::new);
                            if !lit_buf.is_empty() {
                                list.push(literal(&lit_buf, self.sl(lit_start, exp_start)));
                                lit_buf.clear();
                            }
                            list.push(part);
                            lit_start = self.pos;
                        }
                        _ => lit_buf.extend_from_slice(&self.result_text),
                    }
                }
                continue;
            }
            if ch == CH_BACKTICK as u32 {
                let bt_start = self.pos;
                self.read_backtick_expansion();
                text.extend_from_slice(&self.result_text);
                has_expansions = true;
                if bp && let Some(part) = self.result_part.take() {
                    let list = parts.get_or_insert_with(Vec::new);
                    if !lit_buf.is_empty() {
                        list.push(literal(&lit_buf, self.sl(lit_start, bt_start)));
                        lit_buf.clear();
                    }
                    list.push(part);
                    lit_start = self.pos;
                }
                continue;
            }
        }
        if bp
            && !lit_buf.is_empty()
            && let Some(list) = parts.as_mut()
        {
            list.push(literal(&lit_buf, self.sl(lit_start, self.pos)));
        }
        if self.pos < len {
            self.pos += 1;
        } else {
            self.errors.push(ParseError {
                message: "unterminated double quote".to_string(),
                pos: content_start - 1,
            });
        }
        self.dq_text = text;
        self.dq_has_expansions = has_expansions;
        self.dq_parts = parts;
    }

    fn simple_expansion(&mut self, start: usize) {
        let text = self.sl(start, self.pos);
        self.result_part = self.build_parts.then(|| WordPart::SimpleExpansion {
            text: string(&text),
        });
        self.result_text = text;
        self.result_has_expansion = false;
    }

    fn read_dollar(&mut self) {
        let dollar_pos = self.pos;
        self.pos += 1;
        let len = self.src_end;
        if self.pos >= len {
            self.result_text = vec![CH_DOLLAR];
            self.result_has_expansion = false;
            self.result_part = None;
            return;
        }
        let ch = self.at(self.pos);
        if ch == CH_LPAREN as u32 {
            if self.pos + 1 < len && self.at(self.pos + 1) == CH_LPAREN as u32 {
                self.read_arithmetic_expansion();
                return;
            }
            self.read_command_substitution();
            return;
        }
        if ch == CH_LBRACE as u32 {
            let after = if self.pos + 1 < len {
                self.at(self.pos + 1)
            } else {
                0
            };
            if after == CH_SPACE as u32 || after == CH_TAB as u32 || after == CH_NL as u32 {
                self.read_brace_substitution("${ ", 1);
                return;
            }
            if after == CH_PIPE as u32 {
                self.read_brace_substitution("${| ", 2);
                return;
            }
            self.read_parameter_expansion();
            return;
        }
        if ch == CH_SQUOTE as u32 {
            self.pos += 1;
            let value = self.read_ansi_c_quoted();
            self.result_part = self.build_parts.then(|| WordPart::AnsiCQuoted {
                text: string(&self.sl(dollar_pos, self.pos)),
                value: string(&value),
            });
            self.result_text = value;
            self.result_has_expansion = false;
            return;
        }
        if ch == CH_DQUOTE as u32 {
            self.pos += 1;
            self.read_double_quoted();
            self.result_text = self.dq_text.clone();
            self.result_has_expansion = self.dq_has_expansions;
            if self.build_parts {
                let end = self.pos;
                let parts = match self.dq_parts.take() {
                    Some(parts) => parts,
                    None => vec![literal(
                        &self.dq_text,
                        self.sl(dollar_pos + 2, end.wrapping_sub(1)),
                    )],
                };
                self.result_part = Some(WordPart::LocaleString {
                    text: string(&self.sl(dollar_pos, end)),
                    parts,
                });
            } else {
                self.result_part = None;
            }
            return;
        }
        if ch == CH_AT as u32
            || ch == CH_STAR as u32
            || ch == CH_HASH as u32
            || ch == CH_QUESTION as u32
            || ch == CH_DASH as u32
            || ch == CH_DOLLAR as u32
            || ch == CH_BANG as u32
            || (CH_0 as u32..=CH_9 as u32).contains(&ch)
        {
            self.pos += 1;
            self.simple_expansion(self.pos - 2);
            return;
        }
        if id_char(ch) & 1 != 0 {
            let start = self.pos - 1;
            while self.pos < len && id_char(self.at(self.pos)) & 2 != 0 {
                self.pos += 1;
            }
            self.simple_expansion(start);
            return;
        }
        self.result_text = vec![CH_DOLLAR];
        self.result_has_expansion = false;
        self.result_part = None;
    }

    fn scan_arithmetic_body(&mut self) -> Vec<u16> {
        self.pos += 2;
        let mut depth = 1;
        let len = self.src_end;
        let start = self.pos;
        while self.pos < len && depth > 0 {
            let c = self.at(self.pos);
            if c == CH_LPAREN as u32
                && self.pos + 1 < len
                && self.at(self.pos + 1) == CH_LPAREN as u32
            {
                depth += 1;
                self.pos += 2;
            } else if c == CH_RPAREN as u32
                && self.pos + 1 < len
                && self.at(self.pos + 1) == CH_RPAREN as u32
            {
                depth -= 1;
                self.pos += 2;
                if depth == 0 {
                    break;
                }
            } else {
                self.pos += 1;
            }
        }
        self.sl(start, self.pos - 2)
    }

    fn read_arithmetic_expansion(&mut self) {
        let body_start = self.pos + 2;
        let body = self.scan_arithmetic_body();
        let mut text = utf16("$((");
        text.extend_from_slice(&body);
        text.extend(utf16("))"));
        self.result_has_expansion = false;
        if self.build_parts {
            let mut expression = parse_arithmetic_in(&body, body_start, self.ctx);
            if let Some(expression) = expression.as_mut() {
                let (src, ctx) = (self.src, self.ctx);
                resolve_command_expansions(expression, &mut |pos, inner| {
                    let start = pos + 2;
                    let end = start + inner.encode_utf16().count();
                    parse_region_in(src, start, end, ctx).map(Box::new)
                });
            }
            self.result_part = Some(WordPart::ArithmeticExpansion {
                text: string(&text),
                expression: expression.map(Box::new),
            });
        } else {
            self.result_part = None;
        }
        self.result_text = text;
    }

    fn read_arithmetic_command(&mut self, slot: usize, token_start: usize) {
        let body = self.scan_arithmetic_body();
        let end = self.pos;
        self.set_token(slot, Token::ArithCmd, body, token_start, end);
    }

    fn read_command_substitution(&mut self) {
        let dollar_pos = self.pos - 1;
        self.pos += 1;
        self.extract_balanced();
        let text = self.sl(dollar_pos, self.pos);
        self.result_has_expansion = true;
        if self.build_parts {
            let inner_len = text.len().saturating_sub(1).saturating_sub(2);
            self.result_part = Some(WordPart::CommandExpansion {
                text: string(&text),
                script: self.resolve_region(dollar_pos + 2, inner_len),
            });
        } else {
            self.result_part = None;
        }
        self.result_text = text;
    }

    fn read_brace_substitution(&mut self, prefix: &str, skip: usize) {
        self.pos += skip;
        let len = self.src_end;
        let mut depth = 1;
        let start = self.pos;
        while self.pos < len {
            let c = self.at(self.pos);
            if c == CH_LBRACE as u32 {
                depth += 1;
            } else if c == CH_RBRACE as u32 {
                depth -= 1;
                if depth == 0 {
                    self.pos += 1;
                    break;
                }
            } else if c == CH_SQUOTE as u32 {
                self.pos += 1;
                self.skip_sq();
                continue;
            } else if c == CH_DQUOTE as u32 {
                self.pos += 1;
                self.skip_dq();
                continue;
            } else if c == CH_BACKSLASH as u32 {
                self.pos += 1;
            }
            self.pos += 1;
        }
        let raw_inner = self.sl(start, self.pos.wrapping_sub(1));
        let inner = js_trim(&raw_inner).to_vec();
        let mut text = utf16(prefix);
        text.extend_from_slice(&inner);
        text.extend(utf16(" }"));
        self.result_has_expansion = true;
        if self.build_parts {
            let inner_start = start + (raw_inner.len() - trim_start_len(&raw_inner));
            self.result_part = Some(WordPart::CommandExpansion {
                text: string(&text),
                script: self.resolve_region(inner_start, inner.len()),
            });
        } else {
            self.result_part = None;
        }
        self.result_text = text;
    }

    fn read_backtick_expansion(&mut self) {
        self.pos += 1;
        let len = self.src_end;
        let start = self.pos;
        let mut has_escapes = false;
        while self.pos < len && self.at(self.pos) != CH_BACKTICK as u32 {
            if self.at(self.pos) == CH_BACKSLASH as u32 {
                has_escapes = true;
                break;
            }
            self.pos += 1;
        }
        let mut inner = self.sl(start, self.pos);
        if has_escapes {
            while self.pos < len && self.at(self.pos) != CH_BACKTICK as u32 {
                if self.at(self.pos) == CH_BACKSLASH as u32 {
                    self.pos += 1;
                    if self.pos < len {
                        let c = self.at(self.pos);
                        if !(c == CH_DOLLAR as u32
                            || c == CH_BACKTICK as u32
                            || c == CH_BACKSLASH as u32)
                        {
                            inner.push(CH_BACKSLASH);
                        }
                        self.push_unit(&mut inner, self.pos);
                        self.pos += 1;
                    }
                } else {
                    let run_start = self.pos;
                    while self.pos < len {
                        let c = self.at(self.pos);
                        if c == CH_BACKTICK as u32 || c == CH_BACKSLASH as u32 {
                            break;
                        }
                        self.pos += 1;
                    }
                    inner.extend(self.sl(run_start, self.pos));
                }
            }
        }
        if self.pos < len {
            self.pos += 1;
        } else {
            self.errors.push(ParseError {
                message: "unterminated backtick".to_string(),
                pos: start - 1,
            });
        }
        let text = self.sl(start - 1, self.pos);
        self.result_has_expansion = true;
        if self.build_parts {
            let script = if has_escapes {
                parse_detached(&inner, self.ctx).map(Box::new)
            } else {
                self.resolve_region(start, inner.len())
            };
            self.result_part = Some(WordPart::CommandExpansion {
                text: string(&text),
                script,
            });
        } else {
            self.result_part = None;
        }
        self.result_text = inner;
    }

    fn read_parameter_expansion(&mut self) {
        let len = self.src_end;
        let start = self.pos;
        self.pos += 1;
        let mut depth = 1;
        while self.pos < len && depth > 0 {
            let ch = self.at(self.pos);
            if ch == CH_LBRACE as u32 && self.pos > 0 && self.at(self.pos - 1) == CH_DOLLAR as u32 {
                depth += 1;
            } else if ch == CH_RBRACE as u32 {
                depth -= 1;
                if depth == 0 {
                    self.pos += 1;
                    break;
                }
            } else if ch == CH_BACKSLASH as u32 {
                self.pos += 1;
            } else if ch == CH_SQUOTE as u32 {
                self.pos += 1;
                self.skip_sq();
                continue;
            } else if ch == CH_DQUOTE as u32 {
                self.pos += 1;
                self.skip_dq();
                continue;
            }
            self.pos += 1;
        }
        let text = self.sl(start - 1, self.pos);
        self.result_has_expansion = false;
        if self.build_parts {
            let inner = self.sl(start + 1, self.pos.wrapping_sub(1));
            let part = self.parse_param_inner(&text, &inner, start + 1);
            self.result_part = Some(WordPart::ParameterExpansion(Box::new(part)));
        } else {
            self.result_part = None;
        }
        self.result_text = text;
    }

    /// `parseParamInner`: the structure of `${inner}`; `inner_start` is the absolute offset of
    /// `inner`.
    fn parse_param_inner(
        &mut self,
        text: &[u16],
        inner: &[u16],
        inner_start: usize,
    ) -> ParameterExpansionPart {
        let mut result = ParameterExpansionPart {
            text: string(text),
            parameter: String::new(),
            index: None,
            indirect: None,
            length: None,
            operator: None,
            operand: None,
            slice: None,
            replace: None,
        };
        let ilen = inner.len();
        if ilen == 0 {
            return result;
        }
        let at = |i: usize| unit(inner, i);
        let mut i = 0;
        if at(0) == CH_BANG as u32 {
            result.indirect = Some(true);
            i = 1;
        }
        if result.indirect.is_none() && at(0) == CH_HASH as u32 {
            if ilen == 1 {
                result.parameter = "#".to_string();
                return result;
            }
            if at(1) == CH_HASH as u32 {
                result.parameter = "#".to_string();
                i = 1;
            } else {
                let try_i = scan_param_name(inner, 1);
                if try_i > 1 {
                    let mut end_i = try_i;
                    if end_i < ilen
                        && at(end_i) == CH_LBRACKET as u32
                        && let Some(close) = find_close_bracket(inner, end_i + 1)
                    {
                        end_i = close + 1;
                    }
                    if end_i >= ilen {
                        result.length = Some(true);
                        result.parameter = string(&slice16(inner, 1, try_i));
                        if try_i < ilen
                            && at(try_i) == CH_LBRACKET as u32
                            && let Some(close) = find_close_bracket(inner, try_i + 1)
                        {
                            result.index = Some(string(&slice16(inner, try_i + 1, close)));
                        }
                        return result;
                    }
                }
                result.parameter = "#".to_string();
                i = 1;
            }
        }
        if result.parameter.is_empty() {
            let name_start = i;
            i = scan_param_name(inner, i);
            result.parameter = string(&slice16(inner, name_start, i));
        }
        if i < ilen
            && at(i) == CH_LBRACKET as u32
            && let Some(close) = find_close_bracket(inner, i + 1)
        {
            result.index = Some(string(&slice16(inner, i + 1, close)));
            i = close + 1;
        }
        if i >= ilen {
            return result;
        }
        let op_char = inner[i];
        let sub = |lexer: &mut Lexer<'s>, a: usize, b: usize| {
            lexer.parse_sub_field_word(inner_start + a, inner_start + b)
        };
        let op_str = |a: usize, b: usize| string(&slice16(inner, a, b));
        match op_char {
            CH_COLON => {
                if i + 1 < ilen {
                    let nc = inner[i + 1];
                    if matches!(nc, CH_DASH | CH_EQ | CH_PLUS | CH_QUESTION) {
                        result.operator = Some(op_str(i, i + 2));
                        result.operand = Some(sub(self, i + 2, ilen));
                        return result;
                    }
                }
                i += 1;
                let slice_rest = slice16(inner, i, ilen);
                result.slice = Some(match find_unnested(&slice_rest, CH_COLON) {
                    None => ParameterSlice {
                        offset: sub(self, i, ilen),
                        length: None,
                    },
                    Some(colon) => ParameterSlice {
                        offset: sub(self, i, i + colon),
                        length: Some(sub(self, i + colon + 1, ilen)),
                    },
                });
            }
            CH_DASH | CH_EQ | CH_PLUS | CH_QUESTION => {
                result.operator = Some(op_str(i, i + 1));
                result.operand = Some(sub(self, i + 1, ilen));
            }
            CH_HASH | CH_PERCENT => {
                let doubled = i + 1 < ilen && inner[i + 1] == op_char;
                let width = if doubled { 2 } else { 1 };
                result.operator = Some(op_str(i, i + width));
                result.operand = Some(sub(self, i + width, ilen));
            }
            CH_SLASH => {
                i += 1;
                let mut repl_op = "/";
                if i < ilen {
                    match inner[i] {
                        CH_SLASH => {
                            repl_op = "//";
                            i += 1;
                        }
                        CH_HASH => {
                            repl_op = "/#";
                            i += 1;
                        }
                        CH_PERCENT => {
                            repl_op = "/%";
                            i += 1;
                        }
                        _ => {}
                    }
                }
                result.operator = Some(repl_op.to_string());
                let rest = slice16(inner, i, ilen);
                result.replace = Some(match find_unnested(&rest, CH_SLASH) {
                    None => ParameterReplace {
                        pattern: sub(self, i, ilen),
                        replacement: Word::plain(
                            String::new(),
                            inner_start + ilen,
                            inner_start + ilen,
                        ),
                    },
                    Some(sep) => ParameterReplace {
                        pattern: sub(self, i, i + sep),
                        replacement: sub(self, i + sep + 1, ilen),
                    },
                });
            }
            CH_CARET | CH_COMMA => {
                let doubled = i + 1 < ilen && inner[i + 1] == op_char;
                let width = if doubled { 2 } else { 1 };
                result.operator = Some(op_str(i, i + width));
                if i + width < ilen {
                    result.operand = Some(sub(self, i + width, ilen));
                }
            }
            CH_AT => {
                result.operator = Some("@".to_string());
                result.operand = Some(sub(self, i + 1, ilen));
            }
            _ => result.operator = Some(op_str(i, ilen)),
        }
        result
    }

    /// `readAnsiCQuoted`: the value of `$'...'`, called after the opening quote.
    fn read_ansi_c_quoted(&mut self) -> Vec<u16> {
        let len = self.src_end;
        let mut text: Vec<u16> = Vec::new();
        while self.pos < len && self.at(self.pos) != CH_SQUOTE as u32 {
            if self.at(self.pos) == CH_BACKSLASH as u32 && self.pos + 1 < len {
                self.pos += 1;
                let ch = self.at(self.pos);
                let mapped: Option<u16> = match char::from_u32(ch) {
                    Some('n') => Some(0x0a),
                    Some('t') => Some(0x09),
                    Some('r') => Some(0x0d),
                    Some('\\') => Some(CH_BACKSLASH),
                    Some('\'') => Some(CH_SQUOTE),
                    Some('"') => Some(CH_DQUOTE),
                    Some('a') => Some(0x07),
                    Some('b') => Some(0x08),
                    Some('e') | Some('E') => Some(0x1b),
                    Some('f') => Some(0x0c),
                    Some('v') => Some(0x0b),
                    _ => None,
                };
                match mapped {
                    Some(c) => text.push(c),
                    None => {
                        text.push(CH_BACKSLASH);
                        self.push_unit(&mut text, self.pos);
                    }
                }
                self.pos += 1;
            } else {
                let run_start = self.pos;
                while self.pos < len {
                    let c = self.at(self.pos);
                    if c == CH_SQUOTE as u32 || c == CH_BACKSLASH as u32 {
                        break;
                    }
                    self.pos += 1;
                }
                if self.pos == run_start {
                    // The original never leaves this loop (a final backslash): fail the parse.
                    self.ctx.fail();
                    break;
                }
                text.extend(self.sl(run_start, self.pos));
            }
        }
        if self.pos < len {
            self.pos += 1;
        }
        text
    }

    /// A `case` word at `pos` (word boundary before it, metacharacter or the end after it).
    fn case_word_at(&self, start: usize, len: usize) -> bool {
        self.at(self.pos) == 'c' as u32
            && (self.pos == start || {
                let before = self.at(self.pos - 1);
                before < 128 && self.ct(before) != 0
            })
            && self.pos + 3 < len
            && self.at(self.pos + 1) == 'a' as u32
            && self.at(self.pos + 2) == 's' as u32
            && self.at(self.pos + 3) == 'e' as u32
            && (self.pos + 4 >= len || {
                let after = self.at(self.pos + 4);
                after < 128 && self.ct(after) & 1 != 0
            })
    }

    /// `extractBalanced`: the text up to the `)` that closes the current `(`, respecting quotes,
    /// backticks and `case ... esac`. Leaves `pos` after that `)`.
    fn extract_balanced(&mut self) -> Vec<u16> {
        let len = self.src_end;
        let mut depth = 1;
        let start = self.pos;
        while self.pos < len && depth > 0 {
            let c = self.at(self.pos);
            if c == CH_RPAREN as u32 {
                depth -= 1;
                if depth == 0 {
                    let result = self.sl(start, self.pos);
                    self.pos += 1;
                    return result;
                }
                self.pos += 1;
            } else if c == CH_LPAREN as u32
                || c == CH_BACKSLASH as u32
                || c == CH_SQUOTE as u32
                || c == CH_DQUOTE as u32
                || c == CH_BACKTICK as u32
                || self.case_word_at(start, len)
            {
                break;
            } else {
                self.pos += 1;
            }
        }
        if depth == 0 {
            return self.sl(start, self.pos);
        }
        let mut case_depth = 0usize;
        while self.pos < len && depth > 0 {
            let ch = self.at(self.pos);
            if ch == CH_LPAREN as u32 {
                depth += 1;
                self.pos += 1;
            } else if ch == CH_RPAREN as u32 {
                if case_depth > 0 {
                    self.pos += 1;
                } else {
                    depth -= 1;
                    if depth == 0 {
                        let result = self.sl(start, self.pos);
                        self.pos += 1;
                        return result;
                    }
                    self.pos += 1;
                }
            } else if ch == CH_BACKSLASH as u32 {
                self.pos += 1;
                if self.pos < len {
                    self.pos += 1;
                }
            } else if ch == CH_SQUOTE as u32 {
                self.pos += 1;
                self.skip_sq();
            } else if ch == CH_DQUOTE as u32 {
                self.pos += 1;
                self.skip_dq();
            } else if ch == CH_BACKTICK as u32 {
                self.pos += 1;
                while self.pos < len && self.at(self.pos) != CH_BACKTICK as u32 {
                    if self.at(self.pos) == CH_BACKSLASH as u32 {
                        self.pos += 1;
                    }
                    if self.pos < len {
                        self.pos += 1;
                    }
                }
                if self.pos < len {
                    self.pos += 1;
                }
            } else {
                let w_start = self.pos;
                while self.pos < len {
                    let wc = self.at(self.pos);
                    if wc < 128 && self.ct(wc) != 0 {
                        break;
                    }
                    self.pos += 1;
                }
                if self.pos > w_start {
                    if self.pos - w_start == 4 {
                        let word = self.sl(w_start, self.pos);
                        if word == utf16("case") {
                            case_depth += 1;
                        } else if word == utf16("esac") && case_depth > 0 {
                            case_depth -= 1;
                        }
                    }
                } else {
                    self.pos += 1;
                }
            }
        }
        self.sl(start, self.pos)
    }
}

/// Parts are kept only when they add structure beyond one literal.
fn structured(parts: Vec<WordPart>) -> Option<Vec<WordPart>> {
    let keep =
        parts.len() > 1 || (parts.len() == 1 && !matches!(parts[0], WordPart::Literal { .. }));
    keep.then_some(parts)
}

fn scan_param_name(s: &[u16], start: usize) -> usize {
    let mut i = start;
    if i >= s.len() {
        return i;
    }
    let c = s[i];
    if matches!(
        c,
        CH_AT | CH_STAR | CH_HASH | CH_QUESTION | CH_DASH | CH_DOLLAR | CH_BANG
    ) {
        return i + 1;
    }
    if (CH_0..=CH_9).contains(&c) {
        while i < s.len() && (CH_0..=CH_9).contains(&s[i]) {
            i += 1;
        }
        return i;
    }
    if id_char(c as u32) & 1 != 0 {
        i += 1;
        while i < s.len() && id_char(s[i] as u32) & 2 != 0 {
            i += 1;
        }
    }
    i
}

fn find_close_bracket(s: &[u16], start: usize) -> Option<usize> {
    let mut depth = 1;
    for (i, &c) in s.iter().enumerate().skip(start) {
        if c == CH_LBRACKET {
            depth += 1;
        } else if c == CH_RBRACKET {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

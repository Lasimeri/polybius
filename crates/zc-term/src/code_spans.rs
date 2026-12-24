//! The highlights of source code in the three languages the original's terminal library has a parser
//! for besides Markdown: typescript, javascript and zig (lane t18).
//!
//! The original asks a tree-sitter grammar and a highlight query for each language (`highlights.scm`
//! under the library's `assets`). There is no tree-sitter here: a scanner cuts the text into tokens
//! and a tolerant descent over them finds what the queries ask of a tree (whose name an identifier
//! is, what is called, which `<` is a bracket). Each highlight carries the number of the query's
//! pattern it stands for, so that the order of highlights with one start is the original's.
//!
//! THE ORIGINAL'S BEHAVIOUR, kept as recorded: its library does not know the predicate
//! `#lua-match?`, so patterns that mean "a name in capitals" hold for every name. In typescript and
//! zig every identifier is `variable`, `type` and `constant` at once, and every comment is also
//! `comment.documentation`. That concerns 1,496 of the 5,619 highlights recorded for the samples of
//! these two (typescript 858, zig 638). In javascript the names decide.
//!
//! NOT GIVEN: what the original's grammar makes of code with an error in it, so also of code that is
//! not written to its end. It loses names or reads them as others; the scanner reads on as if the code
//! were whole. The record is `lanes/t18/code_colors_probe.out`: of its 84 samples 83 are equal, the
//! other has one `function` too many; of the 85 beginnings of samples those with a difference are
//! counted by group in `beginnings_of_samples_differ_in_the_counted_highlights`.

use std::cmp::Reverse;
use std::ops::Range;

/// One highlight: a range of bytes and its group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSpan {
    pub start: usize,
    pub end: usize,
    pub group: &'static str,
}

/// The highlights of `text` in `language` in the original's order: by their starts, of two with one
/// start the longer first. `None` for a language without a scanner.
pub fn code_spans(text: &str, language: &str) -> Option<Vec<CodeSpan>> {
    let mut found = match language {
        "typescript" => Script::new(text, true).read(),
        "javascript" => Script::new(text, false).read(),
        "zig" => zig(text),
        _ => return None,
    };
    found.sort_by_key(|one| (one.at.start, Reverse(one.at.end), one.pattern));
    // At the end of an unfinished text the descent asks for names that are not there yet.
    found.retain(|one| !one.at.is_empty());
    let spans = found.into_iter().map(|one| CodeSpan {
        start: one.at.start,
        end: one.at.end,
        group: one.group,
    });
    Some(spans.collect())
}

/// A highlight with the number of its pattern in the query.
struct Found {
    at: Range<usize>,
    pattern: u8,
    group: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    /// `#name`.
    Private,
    Number,
    Text,
    Regex,
    /// Any sign; what it is stands in the text.
    Sign,
    /// The marks around a template, and those around a part of it that is code.
    TemplateOpen,
    TemplateClose,
    CodeOpen,
    CodeClose,
    /// Only in zig: `@name`, and a character.
    Builtin,
    Char,
    End,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    at: Range<usize>,
    /// Whether a line break stands before it.
    fresh: bool,
}

fn is_word_start(one: char) -> bool {
    one.is_alphabetic() || matches!(one, '_' | '$')
}

fn is_word(one: char) -> bool {
    one.is_alphanumeric() || matches!(one, '_' | '$')
}

/// The end of the run of characters from `at` for which `keep` holds.
fn run(text: &str, at: usize, keep: impl Fn(char) -> bool) -> usize {
    let rest = &text[at..];
    at + rest.find(|one| !keep(one)).unwrap_or(rest.len())
}

fn line_end(text: &str, at: usize) -> usize {
    run(text, at, |one| one != '\n')
}

/// The first of `signs` (the longest first) that stands at `at`, else one character.
fn sign_end(text: &str, at: usize, signs: &[&str]) -> usize {
    let rest = &text[at..];
    let known = signs.iter().find(|sign| rest.starts_with(**sign));
    let width = known.map_or_else(
        || rest.chars().next().map_or(0, char::len_utf8),
        |sign| sign.len(),
    );
    at + width
}

/// Where the brace at `start` closes; braces in quotes do not count.
fn braces_end(text: &str, start: usize) -> Option<usize> {
    let (mut depth, mut quote, mut skip) = (0usize, None, false);
    for (at, one) in text[start..].char_indices() {
        if std::mem::take(&mut skip) {
            continue;
        }
        match (quote, one) {
            (Some(_), '\\') => skip = true,
            (Some(mark), _) if mark == one => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(one),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + at);
                }
            }
            _ => {}
        }
    }
    None
}

/// How deep the descent goes; what lies deeper is only cut into tokens.
const DEPTH: usize = 120;

// ---------------------------------------------------------------------------------------------
// typescript and javascript
// ---------------------------------------------------------------------------------------------

const SCRIPT_SIGNS: [&str; 41] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "<<", ">>", "**", "<", ">", "=", "+", "-", "*", "%", "&",
];

/// The signs between two operands; `/` is one too.
const BINARY: [&str; 24] = [
    "===", "!==", ">>>", "==", "!=", "<=", ">=", "&&", "||", "??", "<<", ">>", "**", "<", ">", "+",
    "-", "*", "%", "&", "|", "^", "/", ",,",
];

const ASSIGN: [&str; 16] = [
    "=", "+=", "-=", "*=", "/=", "%=", "**=", "<<=", ">>=", ">>>=", "&=", "|=", "^=", "&&=", "||=",
    "??=",
];

/// Words behind which a `/` starts a regular expression and an expression may begin.
const BEFORE_VALUE: [&str; 17] = [
    "return",
    "typeof",
    "case",
    "in",
    "of",
    "delete",
    "void",
    "throw",
    "new",
    "do",
    "else",
    "yield",
    "await",
    "instanceof",
    "default",
    "extends",
    "export",
];

const PREDEFINED: [&str; 10] = [
    "any", "number", "boolean", "string", "symbol", "unknown", "never", "object", "void", "asserts",
];

/// What an expression was, as far as a pattern asks for it.
#[derive(Clone, PartialEq)]
enum Value {
    Name(Range<usize>),
    Member(Range<usize>, Kind),
    Function,
    Arrow,
    Other,
}

/// What a type was, as far as a pattern asks for it.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Function,
    /// A function type in parentheses, alone or in a union.
    Parenthesized,
    Union,
    Other,
}

/// Which list the names of a pattern stand in.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Variable,
    Parameter,
    /// Inside a pattern of a parameter, deeper than its first level.
    Deep,
}

struct Script<'a> {
    text: &'a str,
    typed: bool,
    tokens: Vec<Token>,
    now: usize,
    depth: usize,
    found: Vec<Found>,
}

impl<'a> Script<'a> {
    fn new(text: &'a str, typed: bool) -> Script<'a> {
        Script::at_depth(text, typed, 0)
    }

    fn at_depth(text: &'a str, typed: bool, depth: usize) -> Script<'a> {
        let mut script = Script {
            text,
            typed,
            tokens: Vec::new(),
            now: 0,
            depth,
            found: Vec::new(),
        };
        script.cut();
        script
    }

    fn read(mut self) -> Vec<Found> {
        while self.kind() != Kind::End {
            self.statement(false);
        }
        self.found
    }

    fn give(&mut self, at: Range<usize>, pattern: u8, group: &'static str) {
        self.found.push(Found { at, pattern, group });
    }

    /// `typescript` gives the first highlight, javascript the second.
    fn either(
        &mut self,
        at: Range<usize>,
        typescript: (u8, &'static str),
        javascript: (u8, &'static str),
    ) {
        let (pattern, group) = if self.typed { typescript } else { javascript };
        self.give(at, pattern, group);
    }

    // The tokens.

    fn cut(&mut self) {
        let text = self.text;
        let mut at = 0;
        let mut fresh = true;
        // For each open bracket whether it is the code of a template.
        let mut open: Vec<bool> = Vec::new();
        if text.starts_with("#!") {
            at = line_end(text, 0);
            if self.typed {
                self.give(0..at, 43, "keyword.directive");
            }
        }
        while let Some(one) = text[at..].chars().next() {
            let rest = &text[at..];
            let start = at;
            if one.is_whitespace() {
                fresh |= one == '\n';
                at += one.len_utf8();
                continue;
            }
            let html = rest.starts_with("<!--") || (fresh && rest.starts_with("-->"));
            if html || rest.starts_with("//") {
                at = line_end(text, at);
                self.comment(start..at, html);
                continue;
            }
            if let Some(inner) = rest.strip_prefix("/*") {
                at = inner.find("*/").map_or(text.len(), |end| at + end + 4);
                fresh |= text[start..at].contains('\n');
                self.comment(start..at, false);
                continue;
            }
            let kind = match one {
                '"' | '\'' => {
                    at = self.string(at, one);
                    Kind::Text
                }
                '`' => {
                    self.push(Kind::TemplateOpen, start..start + 1, fresh);
                    at = self.template(start + 1, &mut open);
                    fresh = false;
                    continue;
                }
                '}' if open.last() == Some(&true) => {
                    open.pop();
                    self.push(Kind::CodeClose, start..start + 1, fresh);
                    at = self.template(start + 1, &mut open);
                    fresh = false;
                    continue;
                }
                '{' => {
                    open.push(false);
                    at += 1;
                    Kind::Sign
                }
                '}' => {
                    open.pop();
                    at += 1;
                    Kind::Sign
                }
                '#' if rest[1..].starts_with(is_word_start) => {
                    at = run(text, at + 1, is_word);
                    Kind::Private
                }
                _ if is_word_start(one) => {
                    at = run(text, at, is_word);
                    Kind::Word
                }
                _ if one.is_ascii_digit()
                    || (one == '.' && rest[1..].starts_with(|two: char| two.is_ascii_digit())) =>
                {
                    at = number_end(text, at);
                    self.either(start..at, (51, "number"), (21, "number"));
                    Kind::Number
                }
                '/' if self.value_may_start() => match self.regex(at) {
                    Some(end) => {
                        at = end;
                        Kind::Regex
                    }
                    None => {
                        at = sign_end(text, at, &SCRIPT_SIGNS);
                        Kind::Sign
                    }
                },
                '<' if !self.typed
                    && rest[1..].starts_with(|two: char| is_word_start(two) || two == '>')
                    && self.value_may_start() =>
                {
                    match self.element(at) {
                        Some(end) => {
                            at = end;
                            Kind::Text
                        }
                        None => {
                            at += 1;
                            Kind::Sign
                        }
                    }
                }
                '?' if rest.starts_with("?.")
                    && rest[2..].starts_with(|two: char| two.is_ascii_digit()) =>
                {
                    at += 1;
                    Kind::Sign
                }
                _ => {
                    at = sign_end(text, at, &SCRIPT_SIGNS);
                    Kind::Sign
                }
            };
            self.push(kind, start..at, fresh);
            fresh = false;
        }
        self.push(Kind::End, text.len()..text.len(), true);
    }

    /// Only in javascript: the end of the element (`<a b={c}>d</a>`) that starts at `start`. Its names
    /// and signs are given here, the code in its braces is read by a scanner of its own. One that is
    /// not closed goes to the end of the text; `None` when no element starts here.
    fn element(&mut self, start: usize) -> Option<usize> {
        const OPERATOR: (u8, &str) = (23, "operator");
        let text = self.text;
        let before = self.found.len();
        if self.depth >= DEPTH {
            return None;
        }
        self.give(start..start + 1, OPERATOR.0, OPERATOR.1);
        let mut at = self.element_name(start + 1);
        let mut sure = false;
        loop {
            at = run(text, at, char::is_whitespace);
            let rest = &text[at..];
            if rest.is_empty() {
                return Some(at);
            } else if rest.starts_with("/>") {
                return Some(at + 2);
            } else if rest.starts_with('>') {
                self.give(at..at + 1, OPERATOR.0, OPERATOR.1);
                at += 1;
                break;
            } else if rest.starts_with('{') {
                at = self.element_code(at);
                sure = true;
            } else if rest.starts_with(is_word_start) {
                let end = run(text, at, |one| is_word(one) || matches!(one, '-' | ':'));
                self.give(at..end, 1, "property");
                at = run(text, end, char::is_whitespace);
                if !text[at..].starts_with('=') {
                    continue;
                }
                self.give(at..at + 1, OPERATOR.0, OPERATOR.1);
                at = run(text, at + 1, char::is_whitespace);
                if let Some(mark) = text[at..].chars().next().filter(|one| "\"'".contains(*one)) {
                    at = self.string(at, mark);
                }
            } else if sure {
                return Some(at);
            } else {
                self.found.truncate(before);
                return None;
            }
        }
        self.depth += 1;
        while let Some(one) = text[at..].chars().next() {
            if text[at..].starts_with("</") {
                at = self.element_name(run(text, at + 2, char::is_whitespace));
                at = run(text, at, char::is_whitespace);
                if text[at..].starts_with('>') {
                    self.give(at..at + 1, OPERATOR.0, OPERATOR.1);
                    at += 1;
                }
                break;
            }
            at = match one {
                '{' => self.element_code(at),
                '<' => self.element(at).unwrap_or(at + 1),
                _ => at + one.len_utf8(),
            };
        }
        self.depth -= 1;
        Some(at)
    }

    /// The name of an element with its members; its end.
    fn element_name(&mut self, start: usize) -> usize {
        let mut at = run(self.text, start, |one| is_word(one) || one == '-');
        self.give_name(start..at);
        while self.text[at..].starts_with('.') {
            self.give(at..at + 1, 22, "punctuation.delimiter");
            let end = run(self.text, at + 1, is_word);
            self.give(at + 1..end, 1, "property");
            at = end;
        }
        at
    }

    fn give_name(&mut self, at: Range<usize>) {
        if !at.is_empty() {
            self.name(at);
        }
    }

    /// The code in the braces that open at `start`; the end behind them.
    fn element_code(&mut self, start: usize) -> usize {
        const BRACKET: (u8, &str) = (24, "punctuation.bracket");
        let text = self.text;
        let close = braces_end(text, start);
        let inner = start + 1..close.unwrap_or(text.len());
        self.give(start..start + 1, BRACKET.0, BRACKET.1);
        let mut script = Script::at_depth(&text[inner.clone()], false, self.depth + 1);
        script.take("...");
        script.expression(true);
        for one in script.read() {
            let at = one.at.start + inner.start..one.at.end + inner.start;
            self.give(at, one.pattern, one.group);
        }
        if let Some(at) = close {
            self.give(at..at + 1, BRACKET.0, BRACKET.1);
            at + 1
        } else {
            text.len()
        }
    }

    fn push(&mut self, kind: Kind, at: Range<usize>, fresh: bool) {
        self.tokens.push(Token { kind, at, fresh });
    }

    fn comment(&mut self, at: Range<usize>, html: bool) {
        if !self.typed {
            self.give(at, 18, "comment");
            return;
        }
        self.give(at.clone(), 41, "comment");
        self.give(at.clone(), 41, "spell");
        if !html {
            self.give(at, 42, "comment.documentation");
        }
    }

    /// Whether the token before allows a value here, so that a `/` starts a regular expression.
    fn value_may_start(&self) -> bool {
        self.tokens.last().is_none_or(|last| match last.kind {
            Kind::Word => BEFORE_VALUE.contains(&&self.text[last.at.clone()]),
            Kind::Sign => !matches!(&self.text[last.at.clone()], ")" | "]" | "}" | "++" | "--"),
            Kind::CodeOpen => true,
            _ => false,
        })
    }

    fn string(&mut self, start: usize, mark: char) -> usize {
        let mut at = start + 1;
        while let Some(one) = self.text[at..].chars().next() {
            if one == '\\' {
                at = self.escape(at);
            } else if one == '\n' {
                break;
            } else {
                at += one.len_utf8();
                if one == mark {
                    self.either(start..at, (45, "string"), (19, "string"));
                    if self.typed && &self.text[start + 1..at - 1] == "use strict" {
                        self.give(start + 1..at - 1, 44, "keyword.directive");
                    }
                    return at;
                }
            }
        }
        at
    }

    fn escape(&mut self, at: usize) -> usize {
        let end = escape_end(self.text, at);
        if self.typed {
            self.give(at..end, 47, "string.escape");
        }
        end
    }

    /// The text of a template up to its end or to the next code in it.
    fn template(&mut self, mut at: usize, open: &mut Vec<bool>) -> usize {
        while let Some(one) = self.text[at..].chars().next() {
            match one {
                '\\' => at = self.escape(at),
                '`' => {
                    self.push(Kind::TemplateClose, at..at + 1, false);
                    return at + 1;
                }
                '$' if self.text[at..].starts_with("${") => {
                    open.push(true);
                    self.push(Kind::CodeOpen, at..at + 2, false);
                    return at + 2;
                }
                _ => at += one.len_utf8(),
            }
        }
        at
    }

    fn regex(&mut self, start: usize) -> Option<usize> {
        let mut at = start + 1;
        let mut class = false;
        loop {
            let one = self.text[at..].chars().next().filter(|one| *one != '\n')?;
            at += one.len_utf8();
            match one {
                '\\' => at += self.text[at..].chars().next().map_or(0, char::len_utf8),
                '[' => class = true,
                ']' => class = false,
                '/' if !class => break,
                _ => {}
            }
        }
        let end = run(self.text, at, is_word);
        if self.typed {
            self.give(start..start + 1, 50, "punctuation.bracket");
            self.give(start + 1..at - 1, 48, "string.regexp");
            self.give(at - 1..at, 50, "punctuation.bracket");
            if end > at {
                self.give(at..end, 49, "character.special");
            }
        } else {
            self.give(start..end, 20, "string.special");
            self.give(start..start + 1, 23, "operator");
            self.give(at - 1..at, 23, "operator");
        }
        Some(end)
    }

    // Looking at tokens.

    fn token(&self, ahead: usize) -> &Token {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.now + ahead).min(last)]
    }

    fn kind(&self) -> Kind {
        self.token(0).kind
    }

    fn shown(&self, ahead: usize) -> &'a str {
        &self.text[self.token(ahead).at.clone()]
    }

    /// Whether the token is this sign or word (and not a text that reads like it).
    fn is_at(&self, ahead: usize, sign: &str) -> bool {
        matches!(self.token(ahead).kind, Kind::Sign | Kind::Word) && self.shown(ahead) == sign
    }

    fn is(&self, sign: &str) -> bool {
        self.is_at(0, sign)
    }

    fn one_of(&self, ahead: usize, signs: &[&str]) -> bool {
        signs.iter().any(|sign| self.is_at(ahead, sign))
    }

    fn word_at(&self, ahead: usize) -> bool {
        self.token(ahead).kind == Kind::Word
    }

    /// Whether the next token is a word on the same line.
    fn word_follows(&self) -> bool {
        self.word_at(1) && !self.token(1).fresh
    }

    fn next(&mut self) -> Range<usize> {
        let at = self.token(0).at.clone();
        if self.kind() != Kind::End {
            self.now += 1;
        }
        at
    }

    /// Where the bracket at `ahead` closes, counted like `ahead`.
    fn closes(&self, ahead: usize) -> Option<usize> {
        let mut depth = 0usize;
        for at in ahead.. {
            let kind = self.token(at).kind;
            let opens = matches!(kind, Kind::TemplateOpen | Kind::CodeOpen)
                || self.one_of(at, &["(", "[", "{"]);
            let shuts = matches!(kind, Kind::TemplateClose | Kind::CodeClose)
                || self.one_of(at, &[")", "]", "}"]);
            if kind == Kind::End {
                return None;
            } else if opens {
                depth += 1;
            } else if shuts {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
        }
        None
    }

    /// Tries `read`; when it says no, everything is as before.
    fn attempt(&mut self, read: impl FnOnce(&mut Self) -> bool) -> bool {
        let (now, found, depth) = (self.now, self.found.len(), self.depth);
        let ahead = self.tokens[now].clone();
        if read(self) {
            return true;
        }
        // Only a sign of several `>` is ever cut, and only at its place.
        self.tokens[now] = ahead;
        (self.now, self.depth) = (now, depth);
        self.found.truncate(found);
        false
    }

    // Giving highlights.

    /// A name that is an `identifier` of the tree.
    fn name(&mut self, at: Range<usize>) {
        let word = &self.text[at.clone()];
        self.give(at.clone(), 0, "variable");
        if !self.typed {
            if word.starts_with(|one: char| one.is_ascii_uppercase()) {
                self.give(at.clone(), 11, "constructor");
            }
            self.capitals(at.clone());
            if matches!(
                word,
                "arguments" | "module" | "console" | "window" | "document"
            ) {
                self.give(at, 13, "variable.builtin");
            } else if word == "require" {
                self.give(at, 14, "function.builtin");
            }
            return;
        }
        self.give(at.clone(), 6, "type");
        self.give(at.clone(), 7, "constant");
        let special = match word {
            "arguments" | "module" | "console" | "window" | "document" => (9, "variable.builtin"),
            "Intl" => (30, "module.builtin"),
            "eval" | "isFinite" | "isNaN" | "parseFloat" | "parseInt" | "decodeURI"
            | "decodeURIComponent" | "encodeURI" | "encodeURIComponent" | "require" => {
                (31, "function.builtin")
            }
            "self" => (38, "variable.builtin"),
            "NaN" | "Infinity" => (52, "number"),
            _ if BUILTIN_TYPES.contains(&word) => (10, "type.builtin"),
            _ => return,
        };
        self.give(at, special.0, special.1);
    }

    /// Only in javascript: a name in capitals.
    fn capitals(&mut self, at: Range<usize>) {
        let word = &self.text[at.clone()];
        let first = word.starts_with(|one: char| one.is_ascii_uppercase() || one == '_');
        let rest = |one: char| one.is_ascii_uppercase() || one.is_ascii_digit() || one == '_';
        if !self.typed && first && word.len() > 1 && word.chars().all(rest) {
            self.give(at, 12, "constant");
        }
    }

    fn property(&mut self, at: Range<usize>, kind: Kind) {
        if kind != Kind::Private {
            self.either(at, (1, "variable.member"), (1, "property"));
        } else if self.typed {
            self.give(at, 3, "variable.member");
        }
    }

    fn typescript(&mut self, at: Range<usize>, pattern: u8, group: &'static str) {
        if self.typed {
            self.give(at, pattern, group);
        }
    }

    /// Takes the next token as a word of the language or a sign, whatever stands around it.
    fn plain(&mut self) -> Range<usize> {
        let sign = self.shown(0);
        let kind = self.kind();
        let at = self.next();
        let given = if self.typed {
            typescript_plain(sign)
        } else {
            javascript_plain(sign)
        };
        if matches!(kind, Kind::Sign | Kind::Word) {
            for (pattern, group) in given.iter().flatten() {
                self.give(at.clone(), *pattern, group);
            }
        }
        at
    }

    /// Takes the next token if it is `sign`.
    fn take(&mut self, sign: &str) -> bool {
        let there = self.is(sign);
        if there {
            self.plain();
        }
        there
    }

    /// Takes a token that has no place where it stands.
    fn stray(&mut self) {
        match self.kind() {
            Kind::Word if typescript_plain(self.shown(0))[0].is_none() => {
                let at = self.next();
                self.name(at);
            }
            Kind::Private => {
                let at = self.next();
                self.property(at, Kind::Private);
            }
            Kind::TemplateOpen => self.template_value(),
            _ => {
                self.plain();
            }
        }
    }

    // Statements.

    fn block(&mut self) {
        self.take("{");
        while !self.is("}") && self.kind() != Kind::End {
            self.statement(false);
        }
        self.take("}");
    }

    /// One statement, at least one token of it. `ambient`: behind `declare`.
    fn statement(&mut self, ambient: bool) {
        let start = self.now;
        self.depth += 1;
        if self.depth > DEPTH {
            self.stray();
        } else {
            self.statement_inside(ambient);
        }
        self.depth -= 1;
        if self.now == start {
            self.stray();
        }
    }

    fn statement_inside(&mut self, ambient: bool) {
        if self.is("{") {
            return self.block();
        }
        if self.take(";") {
            return;
        }
        if self.is("@") {
            self.decorators();
            return self.statement(ambient);
        }
        if !self.word_at(0) {
            return self.expression_statement();
        }
        if self.is_at(1, ":") && !self.is("default") && !self.is("case") {
            let at = self.next();
            self.typescript(at, 11, "label");
            self.take(":");
            return;
        }
        let value_follows = self.one_of(1, &["(", ".", "=", ",", ";", ")", "?.", "=>"]);
        match self.shown(0) {
            "import" if !self.one_of(1, &["(", "."]) => self.import(),
            "export" => self.export(),
            "const" if self.typed && self.is_at(1, "enum") => {
                self.plain();
                self.enumeration();
            }
            "var" | "let" | "const" if !value_follows => {
                self.variables(true);
                self.take(";");
            }
            "using" if self.typed && self.word_follows() && self.is_at(2, "=") => {
                self.variables(true);
                self.take(";");
            }
            "function" => {
                self.function(ambient);
            }
            "async" if self.is_at(1, "function") && !self.token(1).fresh => {
                self.function(ambient);
            }
            "class" => self.class(),
            "abstract" if self.typed && self.is_at(1, "class") => {
                self.plain();
                self.class();
            }
            "if" | "while" => {
                let branch = self.is("if");
                self.plain();
                self.group();
                self.statement(false);
                if branch && self.take("else") {
                    self.statement(false);
                }
            }
            "with" => {
                self.plain();
                self.group();
                self.statement(false);
            }
            "for" => self.for_loop(),
            "do" => {
                self.plain();
                self.statement(false);
                if self.take("while") {
                    self.group();
                }
                self.take(";");
            }
            "switch" => self.switch(),
            "try" => {
                self.plain();
                self.block();
                if self.take("catch") {
                    if self.take("(") {
                        self.pattern(Place::Variable, false);
                        self.annotation();
                        self.take(")");
                    }
                    self.block();
                }
                if self.take("finally") {
                    self.block();
                }
            }
            "return" | "throw" => {
                self.plain();
                if !self.token(0).fresh && !self.one_of(0, &[";", "}"]) {
                    self.expression(true);
                }
                self.take(";");
            }
            "break" | "continue" => {
                self.plain();
                if self.word_at(0) && !self.token(0).fresh {
                    let at = self.next();
                    self.typescript(at, 11, "label");
                }
                self.take(";");
            }
            "debugger" => {
                self.plain();
                self.take(";");
            }
            _ if self.typed && self.typed_statement() => {}
            _ => self.expression_statement(),
        }
    }

    fn expression_statement(&mut self) {
        self.expression(true);
        self.take(";");
    }

    /// The statements only typescript has; false when none starts here.
    fn typed_statement(&mut self) -> bool {
        match self.shown(0) {
            "type" if self.word_follows() && self.one_of(2, &["=", "<"]) => {
                self.plain();
                self.type_name();
                self.type_parameters();
                if self.take("=") {
                    self.a_type();
                }
                self.take(";");
            }
            "interface" if self.word_follows() => {
                self.plain();
                self.type_name();
                self.type_parameters();
                if self.take("extends") {
                    self.type_list();
                }
                self.object_type();
            }
            "enum" if self.word_follows() => self.enumeration(),
            "namespace" | "module" if self.word_follows() || self.token(1).kind == Kind::Text => {
                self.plain();
                if self.word_at(0) {
                    let at = self.next();
                    self.name(at);
                    self.members();
                } else {
                    self.next();
                }
                if self.is("{") {
                    self.block();
                }
                self.take(";");
            }
            "declare" if self.word_follows() => {
                self.plain();
                if self.is("global") {
                    let at = self.next();
                    self.give(at, 119, "module");
                    self.block();
                } else {
                    self.statement(true);
                }
            }
            _ => return false,
        }
        true
    }

    /// `.name` as often as it comes, each a property.
    fn members(&mut self) {
        while self.is(".") && self.word_at(1) {
            self.plain();
            let at = self.next();
            self.property(at, Kind::Word);
        }
    }

    fn enumeration(&mut self) {
        self.take("enum");
        if self.word_at(0) {
            let at = self.next();
            self.name(at);
        }
        self.take("{");
        while !self.is("}") && self.kind() != Kind::End {
            let start = self.now;
            self.key();
            if self.take("=") {
                self.assignment(true);
            }
            self.take(",");
            if self.now == start {
                self.stray();
            }
        }
        self.take("}");
    }

    fn import(&mut self) {
        self.plain();
        let types = self.typed
            && self.is("type")
            && (self.one_of(1, &["{", "*"]) || (self.word_at(1) && !self.is_at(1, "from")));
        if types {
            self.plain();
        }
        if self.kind() == Kind::Text {
            self.next();
        }
        if self.word_at(0) && !(self.is("from") && self.token(1).kind == Kind::Text) {
            let at = self.next();
            self.name(at);
            if self.take("=") {
                self.required();
                return;
            }
            self.take(",");
        }
        if self.is("*") {
            self.whole_module(60);
        }
        if self.is("{") {
            self.specifiers(types);
        }
        self.source();
    }

    /// `* as name` of an import (one pattern before that of an export).
    fn whole_module(&mut self, pattern: u8) {
        let star = self.plain();
        if self.typed && self.is("as") {
            self.give(star, pattern + 1, "character.special");
            self.plain();
            let at = self.next();
            self.name(at.clone());
            self.give(at, pattern + 1, "module");
        } else {
            if self.typed {
                self.give(star, 63, "character.special");
            }
            if self.take("as") && self.word_at(0) {
                let at = self.next();
                self.name(at);
            }
        }
    }

    fn required(&mut self) {
        if self.typed && self.is("require") && self.is_at(1, "(") {
            let at = self.next();
            self.give(at, 76, "keyword.import");
            self.plain();
            if self.kind() == Kind::Text {
                let at = self.next();
                self.give(at, 77, "string.special.url");
            }
            self.take(")");
        } else {
            self.expression(true);
        }
        self.take(";");
    }

    fn specifiers(&mut self, types: bool) {
        self.plain();
        while !self.is("}") && self.kind() != Kind::End {
            let start = self.now;
            if self.typed && self.is("type") && !self.one_of(1, &[",", "}", "as"]) {
                self.plain();
            }
            if self.word_at(0) {
                let at = self.next();
                self.name(at.clone());
                if types {
                    self.give(at, 86, "type");
                }
            } else if self.kind() == Kind::Text {
                self.next();
            }
            if self.take("as") {
                if self.word_at(0) {
                    let at = self.next();
                    self.name(at);
                } else if self.kind() == Kind::Text {
                    self.next();
                }
            }
            self.take(",");
            if self.now == start {
                self.stray();
            }
        }
        self.take("}");
    }

    /// `from "..."` with what may follow it.
    fn source(&mut self) {
        if self.take("from") && self.kind() == Kind::Text {
            self.next();
            if self.is("with") && self.is_at(1, "{") {
                self.plain();
                self.object();
            }
        }
        self.take(";");
    }

    fn export(&mut self) {
        self.plain();
        if self.is("default") {
            let at = self.next();
            self.either(at, (74, "keyword"), (26, "keyword"));
            if self.one_of(0, &["function", "class", "abstract", "interface", "@"])
                || (self.is("async") && self.is_at(1, "function"))
            {
                self.statement(false);
            } else {
                self.expression_statement();
            }
        } else if self.is("*") {
            self.whole_module(61);
            self.source();
        } else if self.is("{") {
            self.specifiers(false);
            self.source();
        } else if self.typed && self.is("type") && self.one_of(1, &["{", "*"]) {
            self.plain();
            if self.is("*") {
                self.whole_module(61);
            } else {
                self.specifiers(false);
            }
            self.source();
        } else if self.take("=") {
            self.expression_statement();
        } else if self.typed && self.is("as") && self.is_at(1, "namespace") {
            self.plain();
            self.plain();
            let at = self.next();
            self.name(at);
            self.take(";");
        } else {
            self.statement(false);
        }
    }

    /// `let`, `const`, `var` or `using` with its names.
    fn variables(&mut self, in_allowed: bool) {
        self.plain();
        loop {
            let name = self.word_at(0).then(|| self.token(0).at.clone());
            self.pattern(Place::Variable, false);
            if self.typed && self.is("!") && self.is_at(1, ":") {
                self.next();
            }
            self.annotation();
            if self.take("=") {
                let value = self.assignment(in_allowed);
                if let Some(at) = name {
                    self.function_value(at, &value, (23, 22), 7, "function");
                }
            }
            if !self.take(",") {
                break;
            }
        }
    }

    /// The highlight of a name that stands for a function: the patterns of typescript for a function
    /// and for an arrow, and the one of javascript.
    fn function_value(
        &mut self,
        at: Range<usize>,
        value: &Value,
        typescript: (u8, u8),
        javascript: u8,
        group: &'static str,
    ) {
        match value {
            Value::Function => self.either(at, (typescript.0, group), (javascript, group)),
            Value::Arrow => self.either(at, (typescript.1, group), (javascript, group)),
            _ => {}
        }
    }

    /// `( expression )`.
    fn group(&mut self) {
        if self.take("(") {
            self.expression(true);
            self.take(")");
        }
    }

    fn for_loop(&mut self) {
        self.plain();
        self.take("await");
        if self.take("(") {
            if self.one_of(0, &["var", "let", "const"]) {
                self.variables(false);
            } else if !self.is(";") {
                self.expression(false);
            }
            while !self.is(")") && self.kind() != Kind::End {
                let start = self.now;
                if !(self.take("of") || self.take("in") || self.take(";")) {
                    self.expression(true);
                }
                if self.now == start {
                    self.stray();
                }
            }
            self.take(")");
        }
        self.statement(false);
    }

    fn switch(&mut self) {
        self.plain();
        self.group();
        self.take("{");
        while !self.is("}") && self.kind() != Kind::End {
            if self.take("case") {
                self.expression(true);
                self.take(":");
            } else if self.is("default") {
                let at = self.next();
                self.either(at, (75, "keyword.conditional"), (26, "keyword"));
                self.take(":");
            } else {
                self.statement(false);
            }
        }
        self.take("}");
    }

    // Functions, classes, patterns.

    /// `function` as a statement.
    fn function(&mut self, ambient: bool) {
        self.take("async");
        self.take("function");
        let generator = self.take("*");
        let name = self.word_at(0).then(|| self.next());
        if let Some(at) = &name {
            self.name(at.clone());
        }
        self.signature();
        let body = self.is("{");
        if let Some(at) = name {
            match (body, generator) {
                (true, false) => self.either(at, (13, "function"), (3, "function")),
                (true, true) => self.typescript(at, 15, "function"),
                (false, _) if ambient => self.typescript(at, 120, "function"),
                _ => {}
            }
        }
        if body {
            self.block();
        } else {
            self.take(";");
        }
    }

    /// Type parameters, parameters and the type of the result.
    fn signature(&mut self) {
        self.type_parameters();
        self.parameters();
        self.result_type();
    }

    fn parameters(&mut self) {
        if !self.take("(") {
            return;
        }
        while !self.is(")") && self.kind() != Kind::End {
            let start = self.now;
            self.decorators();
            while self.typed
                && self.one_of(
                    0,
                    &["public", "private", "protected", "readonly", "override"],
                )
                && (self.word_at(1) || self.one_of(1, &["{", "["]))
            {
                self.plain();
            }
            if self.is("this") {
                self.value(false);
            } else {
                let optional = self.is_at(1, "?");
                self.pattern(Place::Parameter, optional);
            }
            if self.is("?") {
                let at = self.next();
                self.typescript(at, 105, "punctuation.special");
            }
            self.annotation();
            if self.take("=") {
                self.assignment(true);
            }
            self.take(",");
            if self.now == start {
                self.stray();
            }
        }
        self.take(")");
    }

    /// A name, or an object or a list of names. `optional`: a `?` follows the name.
    fn pattern(&mut self, place: Place, optional: bool) {
        let parameter = place == Place::Parameter;
        if self.is("...") {
            self.plain();
            let name = self.word_at(0).then(|| self.token(0).at.clone());
            self.pattern(Place::Deep, false);
            if let Some(at) = name.filter(|_| parameter) {
                self.typescript(at, 113, "variable.parameter");
            }
        } else if self.is("{") {
            self.plain();
            while !self.is("}") && self.kind() != Kind::End {
                let start = self.now;
                self.pattern_member(parameter);
                self.take(",");
                if self.now == start {
                    self.stray();
                }
            }
            self.take("}");
        } else if self.is("[") {
            self.plain();
            while !self.is("]") && self.kind() != Kind::End {
                let start = self.now;
                let name = self.word_at(0).then(|| self.token(0).at.clone());
                self.pattern(Place::Deep, false);
                if self.take("=") {
                    self.assignment(true);
                } else if let Some(at) = name.filter(|_| parameter) {
                    self.typescript(at, 117, "variable.parameter");
                }
                self.take(",");
                if self.now == start {
                    self.stray();
                }
            }
            self.take("]");
        } else if self.word_at(0) {
            let at = self.next();
            self.name(at.clone());
            if parameter {
                let pattern = if optional { 112 } else { 111 };
                self.typescript(at, pattern, "variable.parameter");
            }
        }
    }

    /// One member of a pattern in `{}`.
    fn pattern_member(&mut self, parameter: bool) {
        if self.is("...") {
            return self.pattern(Place::Deep, false);
        }
        if self.word_at(0) && !self.is_at(1, ":") {
            let at = self.next();
            let default = self.is("=");
            self.capitals(at.clone());
            let (own, given) = if default { (5, 115) } else { (4, 114) };
            self.typescript(at.clone(), own, "variable");
            if parameter {
                self.typescript(at, given, "variable.parameter");
            }
            if self.take("=") {
                self.assignment(true);
            }
            return;
        }
        self.key();
        if self.take(":") {
            let name = self.word_at(0).then(|| self.token(0).at.clone());
            self.pattern(Place::Deep, false);
            if self.take("=") {
                self.assignment(true);
            } else if let Some(at) = name.filter(|_| parameter) {
                self.typescript(at, 116, "variable.parameter");
            }
        }
    }

    /// The name of a member: its range, and its kind when a pattern may ask for it.
    fn key(&mut self) -> (Range<usize>, Kind) {
        let kind = self.kind();
        match kind {
            Kind::Word | Kind::Private => {
                let at = self.next();
                self.property(at.clone(), kind);
                (at, kind)
            }
            Kind::Text | Kind::Number => (self.next(), kind),
            _ if self.is("[") => {
                let start = self.plain().start;
                self.assignment(true);
                let end = self.token(0).at.end;
                self.take("]");
                (start..end, Kind::Sign)
            }
            _ => (self.token(0).at.clone(), Kind::End),
        }
    }

    fn decorators(&mut self) {
        while self.is("@") {
            let sign = self.next();
            if !self.word_at(0) {
                continue;
            }
            let first = self.next();
            self.name(first.clone());
            let mut last = (first, false);
            while self.is(".") && self.word_at(1) {
                self.plain();
                let at = self.next();
                self.property(at.clone(), Kind::Word);
                last = (at, true);
            }
            let call = self.is("(");
            if call {
                let value = if last.1 {
                    Value::Member(last.0.clone(), Kind::Word)
                } else {
                    Value::Name(last.0.clone())
                };
                self.called(&value, false);
                self.arguments();
            }
            let pattern = 33 + u8::from(call) + 2 * u8::from(last.1);
            self.typescript(sign, pattern, "attribute");
            self.typescript(last.0, pattern, "attribute");
        }
    }

    fn class(&mut self) {
        self.take("class");
        if self.word_at(0) && !self.one_of(0, &["extends", "implements"]) {
            if self.typed {
                self.type_name();
            } else {
                let at = self.next();
                self.name(at);
            }
        }
        self.type_parameters();
        if self.take("extends") {
            self.value(false);
            if self.typed && self.is("<") {
                self.type_arguments();
            }
        }
        if self.typed && self.take("implements") {
            self.type_list();
        }
        if !self.take("{") {
            return;
        }
        while !self.is("}") && self.kind() != Kind::End {
            let start = self.now;
            self.class_member();
            if self.now == start {
                self.stray();
            }
        }
        self.take("}");
    }

    fn class_member(&mut self) {
        self.decorators();
        if self.take(";") {
            return;
        }
        if self.is("static") && self.is_at(1, "{") {
            self.plain();
            return self.block();
        }
        let mut is_abstract = false;
        while self.modifier() {
            is_abstract |= self.is("abstract");
            self.plain();
        }
        self.take("*");
        if self.typed && self.is("[") && self.index_signature() {
            self.take(";");
            return;
        }
        let (name, kind) = self.key();
        let mark = (self.typed && self.one_of(0, &["?", "!"])).then(|| self.next());
        if self.one_of(0, &["(", "<"]) {
            self.signature();
            let body = self.is("{");
            if let Some(at) = mark {
                let pattern = if body {
                    103
                } else {
                    102 - u8::from(is_abstract)
                };
                self.give(at, pattern, "punctuation.special");
            }
            self.method_name(name, kind, body, is_abstract);
            if body {
                self.block();
            }
        } else {
            if let Some(at) = mark {
                self.give(at, 107, "punctuation.special");
            }
            self.annotation();
            if self.take("=") {
                self.assignment(true);
            }
        }
        self.take(";");
    }

    /// Whether a word before the name of a member stands here.
    fn modifier(&self) -> bool {
        const TYPED: [&str; 8] = [
            "declare",
            "override",
            "abstract",
            "readonly",
            "public",
            "private",
            "protected",
            "accessor",
        ];
        let known = self.one_of(0, &["static", "get", "set", "async"])
            || (self.typed && self.one_of(0, &TYPED));
        let ends = self.one_of(1, &["(", "=", ";", ":", "?", "!", "}", "<", ","]);
        known && !ends && self.token(1).kind != Kind::End
    }

    fn method_name(&mut self, at: Range<usize>, kind: Kind, body: bool, is_abstract: bool) {
        const GROUP: &str = "function.method";
        if body {
            if kind == Kind::Word || (self.typed && kind == Kind::Private) {
                self.either(at.clone(), (16, GROUP), (4, GROUP));
            }
            if kind == Kind::Word && &self.text[at.clone()] == "constructor" {
                self.typescript(at, 17, "constructor");
            }
        } else if !is_abstract {
            self.typescript(at, 121, GROUP);
        } else if kind == Kind::Word {
            self.typescript(at, 122, GROUP);
        }
    }

    // Expressions.

    fn expression(&mut self, in_allowed: bool) {
        loop {
            self.assignment(in_allowed);
            if !self.take(",") {
                break;
            }
        }
    }

    fn assignment(&mut self, in_allowed: bool) -> Value {
        self.depth += 1;
        let value = if self.depth > DEPTH {
            self.stray();
            Value::Other
        } else {
            self.assignment_inside(in_allowed)
        };
        self.depth -= 1;
        value
    }

    fn assignment_inside(&mut self, in_allowed: bool) -> Value {
        if self.is("yield") {
            self.plain();
            self.take("*");
            if !self.token(0).fresh && !self.one_of(0, &[")", "]", "}", ";", ","]) {
                self.assignment(in_allowed);
            }
            return Value::Other;
        }
        if self.arrow() {
            return Value::Arrow;
        }
        let left = self.conditional(in_allowed);
        if !self.one_of(0, &ASSIGN) {
            return left;
        }
        let set = self.is("=");
        self.plain();
        let right = self.assignment(in_allowed);
        match left {
            Value::Name(at) if set => self.function_value(at, &right, (25, 24), 8, "function"),
            Value::Member(at, Kind::Word) if set => {
                self.function_value(at, &right, (21, 20), 6, "function.method");
            }
            _ => {}
        }
        Value::Other
    }

    /// An arrow function, if one starts here.
    fn arrow(&mut self) -> bool {
        let at = usize::from(self.is("async") && !self.token(1).fresh && !self.is_at(1, "=>"));
        if self.word_at(at) && self.is_at(at + 1, "=>") {
            if at == 1 {
                self.plain();
            }
            let name = self.next();
            self.name(name.clone());
            self.typescript(name, 118, "variable.parameter");
            self.arrow_body();
            return true;
        }
        let sure =
            self.is_at(at, "(") && self.closes(at).is_some_and(|end| self.is_at(end + 1, "=>"));
        let maybe = self.typed
            && (self.is_at(at, "<")
                || (self.is_at(at, "(")
                    && self.closes(at).is_some_and(|end| self.is_at(end + 1, ":"))));
        if !sure && !maybe {
            return false;
        }
        let head = |script: &mut Self| {
            if at == 1 {
                script.plain();
            }
            script.signature();
            script.is("=>")
        };
        let found = if sure { head(self) } else { self.attempt(head) };
        if found {
            self.arrow_body();
        }
        found
    }

    fn arrow_body(&mut self) {
        self.take("=>");
        if self.is("{") {
            self.block();
        } else {
            self.assignment(true);
        }
    }

    fn conditional(&mut self, in_allowed: bool) -> Value {
        let value = self.binary(in_allowed);
        if !self.is("?") {
            return value;
        }
        let at = self.next();
        self.typescript(at, 56, "keyword.conditional.ternary");
        self.assignment(true);
        if self.is(":") {
            let at = self.plain();
            self.typescript(at, 56, "keyword.conditional.ternary");
            self.assignment(in_allowed);
        }
        Value::Other
    }

    fn binary(&mut self, in_allowed: bool) -> Value {
        let mut value = self.value(true);
        loop {
            if self.one_of(0, &BINARY) {
                let slash = self.is("/");
                let at = self.plain();
                if slash {
                    self.typescript(at, 55, "operator");
                }
                self.value(true);
            } else if self.is("instanceof") || (in_allowed && self.is("in")) {
                self.plain();
                self.value(true);
            } else if self.typed && self.one_of(0, &["as", "satisfies"]) && !self.token(0).fresh {
                let cast = self.is("as");
                let at = self.plain();
                if cast {
                    self.give(at, 81, "keyword.operator");
                }
                if !self.take("const") {
                    self.a_type();
                }
            } else {
                return value;
            }
            value = Value::Other;
        }
    }

    /// An operand with the signs before and behind it.
    fn value(&mut self, signs: bool) -> Value {
        let mut signed = false;
        let mut awaited = false;
        loop {
            if !signs {
                break;
            }
            if self.one_of(0, &["!", "~", "-", "+"]) {
                let at = self.plain();
                self.typescript(at, 57, "operator");
            } else if self.one_of(0, &["++", "--", "typeof"]) {
                self.plain();
            } else if self.one_of(0, &["delete", "void"]) {
                let at = self.plain();
                self.typescript(at, 58, "keyword.operator");
            } else if self.is("await") {
                self.plain();
                awaited = true;
            } else if self.typed && self.is("<") {
                self.type_arguments();
            } else {
                break;
            }
            signed = true;
        }
        let first = self.operand();
        let value = self.behind(first, awaited);
        if signed { Value::Other } else { value }
    }

    /// Members, calls and marks behind an operand.
    fn behind(&mut self, mut value: Value, mut awaited: bool) -> Value {
        loop {
            let chain = self.is("?.");
            if chain && self.one_of(1, &["(", "["]) {
                self.plain();
            } else if chain || self.is(".") {
                self.plain();
                let kind = self.kind();
                if !matches!(kind, Kind::Word | Kind::Private) {
                    return Value::Other;
                }
                let at = self.next();
                self.property(at.clone(), kind);
                value = Value::Member(at, kind);
                continue;
            }
            if self.is("(") {
                self.called(&value, false);
                self.arguments();
                awaited = false;
            } else if self.kind() == Kind::TemplateOpen {
                self.called(&value, false);
                self.template_value();
            } else if self.is("[") {
                self.plain();
                self.expression(true);
                self.take("]");
            } else if self.one_of(0, &["++", "--"]) && !self.token(0).fresh {
                self.plain();
            } else if self.typed && self.is("!") && !self.token(0).fresh {
                let at = self.next();
                self.give(at, 88, "operator");
            } else if self.typed
                && self.is("<")
                && self.attempt(|script| script.type_arguments() && script.is("("))
            {
                self.called(&value, awaited);
                self.arguments();
                awaited = false;
            } else {
                return value;
            }
            value = Value::Other;
        }
    }

    /// The highlight of what is called. `awaited`: the original reads `await a<T>()` as a call of
    /// `await a`.
    fn called(&mut self, value: &Value, awaited: bool) {
        let more = 2 * u8::from(awaited);
        match value {
            Value::Name(at) => {
                self.either(at.clone(), (26 + more, "function.call"), (9, "function"))
            }
            Value::Member(at, kind) if self.typed || *kind == Kind::Word => self.either(
                at.clone(),
                (27 + more, "function.method.call"),
                (10, "function.method"),
            ),
            _ => {}
        }
    }

    fn arguments(&mut self) {
        self.take("(");
        self.list(")");
    }

    /// Expressions with commas between them up to `end`.
    fn list(&mut self, end: &str) {
        while !self.is(end) && self.kind() != Kind::End {
            let start = self.now;
            self.take("...");
            if !self.is(",") {
                self.assignment(true);
            }
            self.take(",");
            if self.now == start {
                if self.one_of(0, &[")", "]", "}", ";"]) {
                    return;
                }
                self.stray();
            }
        }
        self.take(end);
    }

    fn operand(&mut self) -> Value {
        match self.kind() {
            Kind::Number | Kind::Text | Kind::Regex => {
                self.next();
                return Value::Other;
            }
            Kind::TemplateOpen => {
                self.template_value();
                return Value::Other;
            }
            Kind::Private => {
                let at = self.next();
                self.property(at, Kind::Private);
                return Value::Other;
            }
            Kind::Word => {}
            _ => {
                if self.is("(") {
                    self.group();
                } else if self.is("[") {
                    self.plain();
                    self.list("]");
                } else if self.is("{") {
                    self.object();
                } else if self.is("@") {
                    self.decorators();
                    self.class();
                }
                return Value::Other;
            }
        }
        match self.shown(0) {
            "function" => self.function_expression(),
            "async" if self.is_at(1, "function") && !self.token(1).fresh => {
                self.function_expression()
            }
            "class" => {
                self.class();
                Value::Other
            }
            "new" => {
                self.creation();
                Value::Other
            }
            "import" => {
                self.plain();
                if self.is(".") {
                    self.plain();
                    self.next();
                }
                Value::Other
            }
            "this" | "super" => {
                let pattern = 15 + u8::from(self.is("super"));
                let at = self.next();
                self.either(at, (37, "variable.builtin"), (pattern, "variable.builtin"));
                Value::Other
            }
            "true" | "false" => {
                let at = self.next();
                self.either(at, (39, "boolean"), (17, "constant.builtin"));
                Value::Other
            }
            "null" | "undefined" => {
                let at = self.next();
                self.either(at, (40, "constant.builtin"), (17, "constant.builtin"));
                Value::Other
            }
            // Words that never are a name; what they begin has its own place.
            "return" | "if" | "for" | "while" | "do" | "switch" | "case" | "break" | "continue"
            | "var" | "const" | "throw" | "try" | "catch" | "finally" | "else" | "in"
            | "instanceof" | "extends" | "export" | "default" | "with" | "debugger" => Value::Other,
            _ => {
                let at = self.next();
                self.name(at.clone());
                Value::Name(at)
            }
        }
    }

    fn function_expression(&mut self) -> Value {
        self.take("async");
        self.take("function");
        let generator = self.take("*");
        if self.word_at(0) {
            let at = self.next();
            self.name(at.clone());
            if generator {
                self.typescript(at, 14, "function");
            } else {
                self.either(at, (12, "function"), (2, "function"));
            }
        }
        self.signature();
        if self.is("{") {
            self.block();
        }
        if generator {
            Value::Other
        } else {
            Value::Function
        }
    }

    fn creation(&mut self) {
        self.plain();
        if self.is(".") {
            self.plain();
            self.plain();
            return;
        }
        if self.is("new") {
            return self.creation();
        }
        let mut callee = self.operand();
        while self.is(".") && matches!(self.token(1).kind, Kind::Word | Kind::Private) {
            self.plain();
            let kind = self.kind();
            let at = self.next();
            self.property(at.clone(), kind);
            callee = Value::Member(at, kind);
        }
        if let Value::Name(at) = callee {
            self.typescript(at, 32, "constructor");
        }
        if self.typed && self.is("<") {
            self.attempt(Self::type_arguments);
        }
        if self.is("(") {
            self.arguments();
        }
    }

    fn template_value(&mut self) {
        let start = self.next().start;
        self.template_parts(start, |script| script.expression(true), false);
    }

    /// The parts of a template up to its end. `types`: it is one of the types.
    fn template_parts(&mut self, start: usize, read: impl Fn(&mut Self), types: bool) {
        while !matches!(self.kind(), Kind::TemplateClose | Kind::End) {
            let before = self.now;
            if self.kind() == Kind::CodeOpen {
                let open = self.next();
                read(self);
                while !matches!(self.kind(), Kind::CodeClose | Kind::End) {
                    self.stray();
                }
                if self.kind() == Kind::CodeClose {
                    let close = self.next();
                    self.template_code(open, close, types);
                }
            }
            if self.now == before {
                self.stray();
            }
        }
        if self.kind() == Kind::TemplateClose {
            let end = self.next().end;
            let own = if types { 87 } else { 46 };
            self.either(start..end, (own, "string"), (19, "string"));
        }
    }

    fn template_code(&mut self, open: Range<usize>, close: Range<usize>, types: bool) {
        const SPECIAL: &str = "punctuation.special";
        const BRACKET: &str = "punctuation.bracket";
        let whole = open.start..close.end;
        self.either(close.clone(), (59, BRACKET), (24, BRACKET));
        let pattern = if types { 109 } else { 60 };
        self.either(open, (pattern, SPECIAL), (25, SPECIAL));
        self.either(close, (pattern, SPECIAL), (25, SPECIAL));
        if !self.typed {
            self.give(whole, 25, "embedded");
        } else if !types {
            // Once for each of its two marks.
            self.give(whole.clone(), 60, "none");
            self.give(whole, 60, "none");
        }
    }

    fn object(&mut self) {
        self.take("{");
        while !self.is("}") && self.kind() != Kind::End {
            let start = self.now;
            self.object_member();
            self.take(",");
            if self.now == start {
                if self.one_of(0, &[")", "]", ";"]) {
                    return;
                }
                self.stray();
            }
        }
        self.take("}");
    }

    fn object_member(&mut self) {
        if self.take("...") {
            self.assignment(true);
            return;
        }
        while self.one_of(0, &["async", "get", "set"])
            && !self.one_of(1, &[",", ":", "(", "}", "=", "<"])
        {
            self.plain();
        }
        self.take("*");
        if self.word_at(0) && !self.one_of(1, &[":", "(", "<"]) {
            let at = self.next();
            self.typescript(at.clone(), 2, "variable.member");
            self.typescript(at.clone(), 8, "constant");
            self.capitals(at);
            if self.take("=") {
                self.assignment(true);
            }
            return;
        }
        let (name, kind) = self.key();
        if self.one_of(0, &["(", "<"]) {
            self.signature();
            self.method_name(name, kind, true, false);
            self.block();
        } else if self.take(":") {
            let value = self.assignment(true);
            if kind == Kind::Word {
                self.function_value(name, &value, (18, 19), 5, "function.method");
            }
        }
    }

    // Types, only in typescript.

    fn type_name(&mut self) {
        if self.word_at(0) {
            let at = self.next();
            self.give(at, 84, "type");
        }
    }

    /// `: type`, if one stands here.
    fn annotation(&mut self) -> Shape {
        if !self.typed || !self.is(":") {
            return Shape::Other;
        }
        let at = self.plain();
        self.give(at, 94, "punctuation.delimiter");
        self.a_type()
    }

    /// The type of a result, which may be a statement about a parameter.
    fn result_type(&mut self) {
        if !self.typed || !self.is(":") {
            return;
        }
        let at = self.plain();
        if self.is("asserts") && self.word_follows() && !self.is_at(1, "is") {
            self.plain();
            self.about();
        } else if self.word_at(0) && self.is_at(1, "is") && !self.token(1).fresh {
            self.give(at, 95, "punctuation.delimiter");
            self.about();
        } else {
            self.give(at, 94, "punctuation.delimiter");
            self.a_type();
        }
    }

    /// `name is type`, or the name alone.
    fn about(&mut self) {
        if self.is("this") {
            self.value(false);
        } else {
            let at = self.next();
            self.name(at);
        }
        if self.take("is") {
            self.a_type();
        }
    }

    fn type_parameters(&mut self) {
        if !self.typed || !self.is("<") {
            return;
        }
        let at = self.plain();
        self.give(at, 90, "punctuation.bracket");
        while !self.closing_angle() && self.kind() != Kind::End {
            let start = self.now;
            while self.one_of(0, &["const", "in", "out"]) && self.word_at(1) {
                self.plain();
            }
            self.type_name();
            if self.take("extends") {
                self.a_type();
            }
            if self.take("=") {
                self.a_type();
            }
            self.take(",");
            if self.now == start {
                return;
            }
        }
        self.close_angle(90);
    }

    /// `<types>`; whether it was whole.
    fn type_arguments(&mut self) -> bool {
        let at = self.plain();
        self.give(at, 89, "punctuation.bracket");
        while !self.closing_angle() {
            let start = self.now;
            self.a_type();
            if !self.take(",") && !self.closing_angle() {
                return false;
            }
            if self.now == start {
                return false;
            }
        }
        self.close_angle(89)
    }

    fn closing_angle(&self) -> bool {
        self.kind() == Kind::Sign && self.shown(0).starts_with('>')
    }

    /// Takes one `>`, also from a sign of several.
    fn close_angle(&mut self, pattern: u8) -> bool {
        if !self.closing_angle() {
            return false;
        }
        let at = self.token(0).at.clone();
        let one = at.start..at.start + 1;
        if at.len() > 1 {
            let place = self.now;
            self.tokens[place].at.start += 1;
        } else {
            self.now += 1;
        }
        self.give(one.clone(), 54, "operator");
        self.give(one, pattern, "punctuation.bracket");
        true
    }

    fn type_list(&mut self) {
        loop {
            self.a_type();
            if !self.take(",") {
                break;
            }
        }
    }

    fn a_type(&mut self) -> Shape {
        self.depth += 1;
        let shape = if self.depth > DEPTH {
            self.stray();
            Shape::Other
        } else {
            self.type_inside()
        };
        self.depth -= 1;
        shape
    }

    fn type_inside(&mut self) -> Shape {
        let shape = self.union();
        if !self.is("extends") || self.token(0).fresh {
            return shape;
        }
        self.plain();
        self.union();
        if self.is("?") {
            let at = self.next();
            self.give(at, 110, "keyword.conditional.ternary");
            self.a_type();
            if self.is(":") {
                let at = self.plain();
                self.give(at, 110, "keyword.conditional.ternary");
                self.a_type();
            }
        }
        Shape::Other
    }

    fn union(&mut self) -> Shape {
        let mut shape = Shape::Other;
        let mut parts = 0;
        loop {
            // A `|` before a `}` closes an exact object type.
            if self.one_of(0, &["|", "&"]) && !self.is_at(1, "}") {
                let either = self.is("|");
                let at = self.plain();
                let pattern = if either { 92 } else { 93 };
                self.give(at, pattern, "punctuation.delimiter");
            } else if parts > 0 {
                break;
            }
            let part = self.type_part();
            parts += 1;
            if shape != Shape::Parenthesized {
                shape = part;
            }
            if part == Shape::Function {
                break;
            }
        }
        match (parts, shape) {
            (1, Shape::Parenthesized) => Shape::Other,
            (2.., Shape::Parenthesized) => Shape::Union,
            _ => shape,
        }
    }

    fn type_part(&mut self) -> Shape {
        if self.one_of(0, &["keyof", "readonly", "infer"]) && !self.type_ends(1) {
            let infer = self.is("infer");
            self.plain();
            if infer {
                self.type_name();
            } else {
                self.type_part();
            }
            return Shape::Other;
        }
        if self.is("?") {
            let at = self.next();
            self.give(at, 108, "punctuation.special");
            self.type_part();
            return Shape::Other;
        }
        let constructs = usize::from(self.is("abstract") && self.is_at(1, "new"));
        if self.is_at(constructs, "new") {
            while self.one_of(0, &["abstract", "new"]) {
                self.plain();
            }
            self.function_type();
            return Shape::Other;
        }
        let is_function = self.is("<")
            || (self.is("(") && self.closes(0).is_some_and(|end| self.is_at(end + 1, "=>")));
        if is_function {
            self.function_type();
            return Shape::Function;
        }
        let shape = self.first_type();
        while self.is("[") && !self.token(0).fresh {
            self.plain();
            if !self.is("]") {
                self.a_type();
            }
            self.take("]");
        }
        shape
    }

    /// Whether the token ends a type, so that a word before it is a name.
    fn type_ends(&self, ahead: usize) -> bool {
        self.token(ahead).kind == Kind::End
            || self.one_of(
                ahead,
                &[
                    ",", ";", ")", "]", "}", ">", "=", "|", "&", ".", "<", "[", "?", ":",
                ],
            ) && !self.one_of(ahead, &["["])
    }

    fn function_type(&mut self) {
        self.type_parameters();
        self.parameters();
        if self.take("=>") {
            if self.is("asserts") && self.word_follows() && !self.is_at(1, "is") {
                self.plain();
                self.about();
            } else if self.word_at(0) && self.is_at(1, "is") && !self.token(1).fresh {
                self.about();
            } else {
                self.a_type();
            }
        }
    }

    fn first_type(&mut self) -> Shape {
        match self.kind() {
            Kind::Text | Kind::Number => {
                self.next();
            }
            Kind::TemplateOpen => {
                let start = self.next().start;
                let read = |script: &mut Self| {
                    script.a_type();
                };
                self.template_parts(start, read, true);
            }
            Kind::Word => self.named_type(),
            _ if self.is("(") => {
                self.plain();
                let inner = self.a_type();
                self.take(")");
                if inner == Shape::Function {
                    return Shape::Parenthesized;
                }
            }
            _ if self.is("[") => self.tuple(),
            _ if self.is("{") => self.object_type(),
            _ if self.is("-") => {
                let at = self.plain();
                self.give(at, 57, "operator");
                self.next();
            }
            _ => {}
        }
        Shape::Other
    }

    fn named_type(&mut self) {
        match self.shown(0) {
            "unique" if self.is_at(1, "symbol") => {
                let start = self.next().start;
                let end = self.next().end;
                self.give(start..end, 85, "type.builtin");
            }
            "typeof" => {
                self.plain();
                let first = self.operand();
                self.behind_type_query(first);
            }
            "import" => {
                self.plain();
                self.arguments();
                self.members();
            }
            "this" | "true" | "false" | "null" | "undefined" => {
                self.operand();
            }
            word if PREDEFINED.contains(&word) && word != "asserts" && !self.is_at(1, ".") => {
                let at = self.next();
                self.give(at, 85, "type.builtin");
            }
            _ => {
                if self.is_at(1, ".") {
                    let at = self.next();
                    self.name(at);
                    while self.is(".") && self.word_at(1) && self.is_at(2, ".") {
                        self.plain();
                        let at = self.next();
                        self.property(at, Kind::Word);
                    }
                    self.take(".");
                }
                self.type_name();
                if self.is("<") {
                    self.type_arguments();
                }
            }
        }
    }

    /// What `typeof` asks for: a name with members.
    fn behind_type_query(&mut self, _: Value) {
        self.members();
        if self.is("<") {
            self.type_arguments();
        }
    }

    fn tuple(&mut self) {
        self.plain();
        while !self.is("]") && self.kind() != Kind::End {
            let start = self.now;
            self.take("...");
            let named = self.word_at(0)
                && (self.is_at(1, ":") || (self.is_at(1, "?") && self.is_at(2, ":")));
            if named {
                let at = self.next();
                self.name(at);
                if self.is("?") {
                    let at = self.next();
                    self.give(at, 105, "punctuation.special");
                }
                self.annotation();
            } else {
                self.a_type();
                if self.is("?") {
                    let at = self.next();
                    self.give(at, 106, "punctuation.special");
                }
            }
            self.take(",");
            if self.now == start {
                self.stray();
            }
        }
        self.take("]");
    }

    /// `{ ... }` as a type, or the body of an interface.
    fn object_type(&mut self) {
        if !self.is("{") {
            return;
        }
        let touches = |script: &Self| script.token(0).at.end == script.token(1).at.start;
        let exact = self.is_at(1, "|") && touches(self);
        if exact {
            let start = self.next().start;
            let end = self.next().end;
            self.give(start..end, 91, "punctuation.bracket");
        } else {
            self.plain();
        }
        while !self.is("}") && self.kind() != Kind::End {
            let start = self.now;
            if exact && self.is("|") && self.is_at(1, "}") {
                break;
            }
            self.type_member();
            if !self.take(";") {
                self.take(",");
            }
            if self.now == start {
                self.stray();
            }
        }
        if exact && self.is("|") {
            let start = self.next().start;
            let end = self.next().end;
            self.give(start..end, 91, "punctuation.bracket");
        } else {
            self.take("}");
        }
    }

    fn type_member(&mut self) {
        while self.one_of(0, &["+", "-"]) && self.is_at(1, "readonly") {
            self.plain();
        }
        while self.one_of(0, &["readonly", "get", "set"])
            && !self.one_of(1, &[":", "?", "(", "<", ",", ";", "}"])
        {
            self.plain();
        }
        if self.one_of(0, &["(", "<"]) {
            return self.signature();
        }
        if self.is("new") && self.one_of(1, &["(", "<"]) {
            self.plain();
            return self.signature();
        }
        if self.is("[") && self.index_signature() {
            return;
        }
        let (name, kind) = self.key();
        let optional = self.is("?").then(|| self.next());
        let method = self.one_of(0, &["(", "<"]);
        if let Some(at) = optional {
            let pattern = if method { 102 } else { 104 };
            self.give(at, pattern, "punctuation.special");
        }
        if method {
            self.signature();
            self.method_name(name, kind, false, false);
        } else {
            let shape = self.annotation();
            if kind == Kind::Word && matches!(shape, Shape::Function | Shape::Union) {
                self.give(name, 123, "function.method");
            }
        }
    }

    /// `[key: type]: type` or `[Key in type as type]: type`; false when it is neither.
    fn index_signature(&mut self) -> bool {
        if !self.word_at(1) || !self.one_of(2, &[":", "in"]) {
            return false;
        }
        let mapped = self.is_at(2, "in");
        self.plain();
        if mapped {
            self.type_name();
            self.plain();
            self.a_type();
            if self.is("as") {
                let at = self.plain();
                self.give(at, 82, "keyword.operator");
                self.a_type();
            }
        } else {
            let at = self.next();
            self.name(at);
            let at = self.plain();
            self.give(at, 96, "punctuation.delimiter");
            self.a_type();
        }
        self.take("]");
        let start = self.token(0).at.start;
        let pattern = match self.shown(0) {
            "-" => 97,
            "+" => 98,
            "?" => 99,
            _ => {
                self.annotation();
                return true;
            }
        };
        while self.one_of(0, &["-", "+", "?"]) {
            self.next();
        }
        if self.is(":") {
            let end = self.next().end;
            self.give(start..end, pattern, "punctuation.delimiter");
            self.a_type();
        }
        true
    }
}

const BUILTIN_TYPES: [&str; 34] = [
    "Object",
    "Function",
    "Boolean",
    "Symbol",
    "Number",
    "Math",
    "Date",
    "String",
    "RegExp",
    "Map",
    "Set",
    "WeakMap",
    "WeakSet",
    "Promise",
    "Array",
    "Int8Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "Int16Array",
    "Uint16Array",
    "Int32Array",
    "Uint32Array",
    "Float32Array",
    "Float64Array",
    "ArrayBuffer",
    "DataView",
    "Error",
    "EvalError",
    "InternalError",
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "TypeError",
    "URIError",
];

type Given = [Option<(u8, &'static str)>; 2];

/// What a sign or a word of the language is in typescript wherever it stands.
fn typescript_plain(sign: &str) -> Given {
    let first = match sign {
        ";" | "." | "," | ":" => (53, "punctuation.delimiter"),
        "?." => (100, "punctuation.delimiter"),
        "(" | ")" | "[" | "]" | "{" | "}" => (59, "punctuation.bracket"),
        "--" | "-" | "-=" | "&&" | "+" | "++" | "+=" | "&=" | "/=" | "**=" | "<<=" | "<" | "<="
        | "<<" | "=" | "==" | "===" | "!=" | "!==" | "=>" | ">" | ">=" | ">>" | "||" | "%"
        | "%=" | "*" | "**" | ">>>" | "&" | "|" | "^" | "??" | "*=" | ">>=" | ">>>=" | "^="
        | "|=" | "&&=" | "||=" | "??=" | "..." => (54, "operator"),
        "if" | "else" | "switch" | "case" => (64, "keyword.conditional"),
        "import" | "from" | "as" | "export" => (65, "keyword.import"),
        "for" | "of" | "do" | "while" | "continue" => (66, "keyword.repeat"),
        "break" | "const" | "debugger" | "extends" | "get" | "let" | "set" | "static"
        | "target" | "var" | "with" => (67, "keyword"),
        "class" => (68, "keyword.type"),
        "async" | "await" => (69, "keyword.coroutine"),
        "return" | "yield" => (70, "keyword.return"),
        "function" => (71, "keyword.function"),
        "new" | "delete" | "in" | "instanceof" | "typeof" => (72, "keyword.operator"),
        "throw" | "try" | "catch" | "finally" => (73, "keyword.exception"),
        "declare" | "implements" | "type" | "override" | "module" | "asserts" | "infer" | "is"
        | "using" => (78, "keyword"),
        "namespace" | "interface" | "enum" => (79, "keyword.type"),
        "keyof" | "satisfies" => (80, "keyword.operator"),
        "abstract" | "private" | "protected" | "public" | "readonly" => (83, "keyword.modifier"),
        _ => return [None, None],
    };
    [Some(first), None]
}

/// The same in javascript.
fn javascript_plain(sign: &str) -> Given {
    let first = match sign {
        ";" | "?." | "." | "," => (22, "punctuation.delimiter"),
        "(" | ")" | "[" | "]" | "{" | "}" => (24, "punctuation.bracket"),
        "..." | "?" | ":" | "@" => return [None, None],
        "as" | "async" | "await" | "break" | "case" | "catch" | "class" | "const" | "continue"
        | "debugger" | "default" | "delete" | "do" | "else" | "export" | "extends" | "finally"
        | "for" | "from" | "function" | "get" | "if" | "import" | "in" | "instanceof" | "let"
        | "new" | "of" | "return" | "set" | "static" | "switch" | "target" | "throw" | "try"
        | "typeof" | "var" | "void" | "while" | "with" | "yield" => (26, "keyword"),
        _ if sign.starts_with(is_word_start) => return [None, None],
        _ => (23, "operator"),
    };
    [Some(first), None]
}

fn number_end(text: &str, start: usize) -> usize {
    let mut at = start;
    let hexadecimal = text[at..].starts_with("0x") || text[at..].starts_with("0X");
    loop {
        at = run(text, at, |one| one.is_ascii_alphanumeric() || one == '_');
        let rest = &text[at..];
        let digit = rest[rest.len().min(1)..].starts_with(|one: char| one.is_ascii_digit());
        let sign = rest.starts_with(['+', '-']) && !hexadecimal && text[..at].ends_with(['e', 'E']);
        let point = rest.starts_with('.') && !text[start..at].contains('.');
        if (sign && digit) || (point && (digit || !rest[1..].starts_with(is_word_start))) {
            at += 1;
        } else {
            return at;
        }
    }
}

/// The end of the escape at `at`, a backslash and what it changes.
fn escape_end(text: &str, at: usize) -> usize {
    let Some(one) = text[at + 1..].chars().next() else {
        return at + 1;
    };
    let after = at + 1 + one.len_utf8();
    let hexadecimal = |one: char| one.is_ascii_hexdigit();
    match one {
        'x' => run(text, after, hexadecimal).min(after + 2),
        'u' if text[after..].starts_with('{') => {
            let end = run(text, after + 1, hexadecimal);
            end + usize::from(text[end..].starts_with('}'))
        }
        'u' => run(text, after, hexadecimal).min(after + 4),
        _ => after,
    }
}

// ---------------------------------------------------------------------------------------------
// zig
// ---------------------------------------------------------------------------------------------

const ZIG_SIGNS: [&str; 46] = [
    "<<|=", "...", "*%=", "*|=", "+%=", "+|=", "-%=", "-|=", "<<=", "<<|", ">>=", ".*", ".?", "..",
    "*=", "*%", "*|", "**", "/=", "%=", "+=", "+%", "+|", "++", "-=", "-%", "-|", "->", "=>", "==",
    "&=", "^=", "|=", "||", "!=", ">=", "<=", "<<", ">>", "=", "<", ">", "+", "-", "*", "|",
];

/// What a bracket of zig holds.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// Statements, or anything no pattern asks about.
    Code,
    /// The fields and declarations of a container, and whether it is an enum.
    Fields {
        of_enum: bool,
    },
    /// Values, with or without names.
    Values,
    Parameters,
    /// The head of an `if`, a loop or a `switch`: a payload may follow it.
    Head,
    CallingConvention,
}

struct Zig<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    found: Vec<Found>,
}

fn zig(text: &str) -> Vec<Found> {
    let mut zig = Zig {
        text,
        tokens: Vec::new(),
        found: Vec::new(),
    };
    zig.cut();
    zig.read();
    zig.found
}

impl Zig<'_> {
    fn give(&mut self, at: Range<usize>, pattern: u8, group: &'static str) {
        self.found.push(Found { at, pattern, group });
    }

    fn cut(&mut self) {
        let text = self.text;
        let mut at = 0;
        let mut fresh = true;
        while let Some(one) = text[at..].chars().next() {
            let rest = &text[at..];
            let start = at;
            if one.is_whitespace() {
                fresh |= one == '\n';
                at += one.len_utf8();
                continue;
            }
            if rest.starts_with("//") {
                at = line_end(text, at);
                self.give(start..at, 46, "comment");
                self.give(start..at, 46, "spell");
                self.give(start..at, 47, "comment.documentation");
                continue;
            }
            let kind = if rest.starts_with("\\\\") {
                at = lines_end(text, at);
                self.give(start..at, 38, "string");
                Kind::Text
            } else if one == '"' || one == '\'' {
                at = self.quoted(at, one);
                if one == '"' { Kind::Text } else { Kind::Char }
            } else if rest.starts_with("@\"") {
                at = self.quoted(at + 1, ' ');
                Kind::Word
            } else if one == '@' {
                at = run(text, at + 1, is_word);
                self.give(start..at, 17, "function.builtin");
                Kind::Builtin
            } else if one.is_ascii_digit() {
                at = self.number(at);
                Kind::Number
            } else if is_word_start(one) {
                at = run(text, at, is_word);
                Kind::Word
            } else {
                at = sign_end(text, at, &ZIG_SIGNS);
                Kind::Sign
            };
            self.tokens.push(Token {
                kind,
                at: start..at,
                fresh,
            });
            fresh = false;
        }
        let end = text.len()..text.len();
        self.tokens.push(Token {
            kind: Kind::End,
            at: end,
            fresh: true,
        });
    }

    /// The end of what a `"` or `'` at `start` begins; with a blank as `mark` it is a name in quotes.
    fn quoted(&mut self, start: usize, mark: char) -> usize {
        let close = if mark == '\'' { '\'' } else { '"' };
        let mut at = start + 1;
        while let Some(one) = self.text[at..].chars().next() {
            match one {
                '\\' => {
                    let end = escape_end(self.text, at);
                    self.give(at..end, 42, "string.escape");
                    at = end;
                }
                '\n' => return at,
                _ => {
                    at += one.len_utf8();
                    if one == close {
                        if one == '"' {
                            self.give(start..at, 38, "string");
                        } else {
                            self.give(start..at, 37, "character");
                        }
                        return at;
                    }
                }
            }
        }
        at
    }

    fn number(&mut self, start: usize) -> usize {
        let text = self.text;
        let part = |one: char| one.is_ascii_alphanumeric() || one == '_';
        let mut at = run(text, start, part);
        let mut broken = false;
        let hexadecimal = text[start..].starts_with("0x");
        let point = text[at..].starts_with('.')
            && text[at + 1..].starts_with(|one: char| one.is_ascii_digit());
        if point {
            at = run(text, at + 1, part);
            broken = true;
        }
        let marks: &[char] = if hexadecimal {
            &['p', 'P']
        } else {
            &['e', 'E']
        };
        broken |= text[start..at].contains(marks);
        if text[start..at].ends_with(marks) && text[at..].starts_with(['+', '-']) {
            at = run(text, at + 1, part);
        }
        let given = if broken {
            (40, "number.float")
        } else {
            (39, "number")
        };
        self.give(start..at, given.0, given.1);
        at
    }

    fn shown(&self, at: usize) -> &str {
        self.tokens
            .get(at)
            .map_or("", |token| &self.text[token.at.clone()])
    }

    fn kind(&self, at: usize) -> Kind {
        self.tokens.get(at).map_or(Kind::End, |token| token.kind)
    }

    fn is(&self, at: usize, sign: &str) -> bool {
        matches!(self.kind(at), Kind::Sign | Kind::Word) && self.shown(at) == sign
    }

    fn one_of(&self, at: usize, signs: &[&str]) -> bool {
        signs.iter().any(|sign| self.is(at, sign))
    }

    /// Whether the token is a name of the program, not a word of the language.
    fn name_at(&self, at: usize) -> bool {
        self.kind(at) == Kind::Word
            && zig_plain(self.shown(at)).is_none()
            && !is_zig_type(self.shown(at))
            && !matches!(self.shown(at), "true" | "false")
    }

    /// Whether the token before `at` ends a value, so that a `.` behind it asks for a member.
    fn value_before(&self, at: usize) -> bool {
        let Some(last) = at.checked_sub(1) else {
            return false;
        };
        self.name_at(last)
            || matches!(self.kind(last), Kind::Text | Kind::Builtin)
            || is_zig_type(self.shown(last))
            || self.one_of(last, &[")", "]", "}", ".*", ".?"])
    }

    fn read(&mut self) {
        let mut open = vec![Holds::Fields { of_enum: false }];
        let mut closed = Holds::Code;
        let mut payload = false;
        // The token that begins a declaration, while its head is read.
        let mut declared: Option<usize> = None;
        for at in 0..self.tokens.len() - 1 {
            let place = self.tokens[at].at.clone();
            let holds = *open.last().unwrap_or(&Holds::Code);
            if self.kind(at) == Kind::Word && !self.name_at(at) {
                self.word(at);
                if self.one_of(at, &["const", "var"]) && self.name_at(at + 1) {
                    declared = Some(at + 1);
                }
                continue;
            }
            if self.name_at(at) {
                self.name(at, holds, payload, declared);
                continue;
            }
            if self.kind(at) != Kind::Sign {
                continue;
            }
            let sign = self.shown(at);
            match sign {
                "(" | "[" | "{" => {
                    let next = self.opens(at, holds);
                    open.push(next);
                }
                ")" | "]" | "}" => closed = open.pop().unwrap_or(Holds::Code),
                "=" | ";" => declared = None,
                _ => {}
            }
            if sign == "|" {
                let before = at.checked_sub(1);
                let starts = before.is_some_and(|last| {
                    (closed == Holds::Head && self.is(last, ")"))
                        || self.one_of(last, &["else", "catch", "errdefer", "=>"])
                });
                if payload || starts {
                    payload = !payload;
                    self.give(place.clone(), 45, "punctuation.bracket");
                }
            }
            if let Some((pattern, group)) = zig_plain(self.shown(at)) {
                self.give(place, pattern, group);
            }
        }
    }

    /// What the bracket at `at` holds.
    fn opens(&self, at: usize, around: Holds) -> Holds {
        let Some(last) = at.checked_sub(1) else {
            return Holds::Code;
        };
        match self.shown(at) {
            "(" if self.is(last, "fn") => Holds::Parameters,
            "(" if self.name_at(last) && last > 0 && self.is(last - 1, "fn") => Holds::Parameters,
            "(" if self.one_of(last, &["if", "while", "for", "switch"]) => Holds::Head,
            // The second pair of a loop: `while (a) : (b)`.
            "(" if self.is(last, ":") && last > 0 && self.is(last - 1, ")") => Holds::Head,
            "(" if self.is(last, "callconv") => Holds::CallingConvention,
            "(" => Holds::Code,
            "[" => Holds::Code,
            _ if self.is(last, ".") => Holds::Values,
            _ if self.one_of(last, &["struct", "union", "opaque"]) => {
                Holds::Fields { of_enum: false }
            }
            _ if self.is(last, "enum") => Holds::Fields { of_enum: true },
            _ if self.is(last, ")") => self.behind_parentheses(last),
            // `Name{` holds values, but the body of a function stands behind its type too.
            _ if self.name_at(last) || self.is(last, "]") => {
                if self.ends_function_head(last) {
                    Holds::Code
                } else {
                    Holds::Values
                }
            }
            _ if around == Holds::Values => Holds::Values,
            _ => Holds::Code,
        }
    }

    /// What a `{` behind the `)` at `close` holds: `union(enum) {` and `enum(u8) {` have fields.
    fn behind_parentheses(&self, close: usize) -> Holds {
        let mut depth = 0usize;
        for at in (0..=close).rev() {
            if self.is(at, ")") {
                depth += 1;
            } else if self.is(at, "(") {
                depth -= 1;
                if depth == 0 {
                    let before = at.saturating_sub(1);
                    return if self.is(before, "enum") {
                        Holds::Fields { of_enum: true }
                    } else if self.one_of(before, &["union", "struct"]) {
                        Holds::Fields { of_enum: false }
                    } else {
                        Holds::Code
                    };
                }
            }
        }
        Holds::Code
    }

    /// Whether the type that ends at `last` is the result of a function.
    fn ends_function_head(&self, last: usize) -> bool {
        for at in (0..last).rev() {
            if self.one_of(at, &["fn"]) {
                return true;
            }
            if self.one_of(at, &["{", "}", ";", "="]) {
                return false;
            }
        }
        false
    }

    fn word(&mut self, at: usize) {
        let word = self.shown(at);
        let place = self.tokens[at].at.clone();
        if word == "c" {
            return;
        }
        if matches!(word, "true" | "false") {
            self.give(place, 41, "boolean");
        } else if let Some((pattern, group)) = zig_plain(word) {
            self.give(place, pattern, group);
        } else {
            self.give(place, 6, "type.builtin");
        }
    }

    fn name(&mut self, at: usize, holds: Holds, payload: bool, declared: Option<usize>) {
        let place = self.tokens[at].at.clone();
        // `[*c]`
        if self.shown(at) == "c" && at > 1 && self.is(at - 1, "*") && self.is(at - 2, "[") {
            return self.give(place, 22, "variable.builtin");
        }
        self.give(place.clone(), 0, "variable");
        self.give(place.clone(), 4, "type");
        self.give(place.clone(), 7, "constant");
        if self.shown(at) == "_" {
            self.give(place.clone(), 23, "variable.builtin");
        }
        let is_before = |sign: &str| at > 0 && self.is(at - 1, sign);
        let called = self.is(at + 1, "(");
        let field = matches!(holds, Holds::Fields { .. });
        let line_starts = at == 0
            || self.one_of(at - 1, &["{", "}", ",", ";", "comptime"])
            || self.kind(at - 1) == Kind::End;
        let mut given: Vec<(u8, &'static str)> = Vec::new();
        if is_before(".") {
            if self.value_before(at - 1) {
                given.push((14, "variable.member"));
            } else if at < 2 || !self.is(at - 2, "error") {
                given.push((9, "constant"));
                if holds == Holds::Values && self.is(at + 1, "=") {
                    given.push((16, "variable.member"));
                }
            }
            if called {
                given.push((19, "function.call"));
            }
        } else if is_before("fn") {
            given.push((20, "function"));
        } else if payload {
            given.push((2, "variable.parameter"));
        } else if is_before(":") && at > 1 && self.one_of(at - 2, &["break", "continue"]) {
            given.push((12, "label"));
        } else if holds == Holds::CallingConvention {
            given.push((24, "variable.builtin"));
        } else if holds == Holds::Parameters && self.is(at + 1, ":") {
            given.push((1, "variable.parameter"));
        } else if holds == Holds::Parameters && is_before(":") && self.one_of(at + 1, &[",", ")"]) {
            given.push((3, "type"));
        } else if self.is(at + 1, ":")
            && !field
            && declared != Some(at)
            && self.one_of(at + 2, &["{", "while", "for", "switch", "inline"])
        {
            given.push((11, "label"));
        } else if field && line_starts && !called {
            given.push((15, "variable.member"));
        } else if holds == (Holds::Fields { of_enum: true }) && is_before(":") {
            given.push((10, "constant"));
        } else if called {
            given.push((18, "function.call"));
        }
        if declared.is_some_and(|name| at == name || (at == name + 2 && self.is(at - 1, ":"))) {
            self.declared(at, &mut given);
        }
        for (pattern, group) in given {
            self.give(place.clone(), pattern, group);
        }
    }

    /// A name that a declaration gives to a container or to a module.
    fn declared(&mut self, at: usize, given: &mut Vec<(u8, &'static str)>) {
        let mut value = at + 1;
        while !self.one_of(value, &["=", ";"]) && self.kind(value) != Kind::End {
            value += 1;
        }
        value += 1;
        let mut container = value;
        while self.one_of(container, &["packed", "extern"]) {
            container += 1;
        }
        if self.one_of(container, &["struct", "enum", "union", "opaque"]) {
            given.push((5, "type"));
        }
        let module = self.kind(value) == Kind::Builtin
            && matches!(self.shown(value), "@import" | "@cImport");
        if module
            && self
                .closes(value + 1)
                .is_some_and(|end| self.is(end + 1, ";"))
        {
            given.push((21, "module"));
            let builtin = self.tokens[value].at.clone();
            self.give(builtin, 21, "keyword.import");
        }
    }

    fn closes(&self, from: usize) -> Option<usize> {
        let mut depth = 0usize;
        for at in from..self.tokens.len() {
            if self.one_of(at, &["(", "[", "{"]) {
                depth += 1;
            } else if self.one_of(at, &[")", "]", "}"]) {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
        }
        None
    }
}

/// The end of the lines that start with `\\` from `at` on.
fn lines_end(text: &str, at: usize) -> usize {
    let mut end = line_end(text, at);
    loop {
        let next = run(text, end, char::is_whitespace);
        if !text[next..].starts_with("\\\\") {
            return end;
        }
        end = line_end(text, next);
    }
}

fn is_zig_type(word: &str) -> bool {
    let sized = word
        .strip_prefix(['u', 'i'])
        .is_some_and(|size| !size.is_empty() && size.bytes().all(|one| one.is_ascii_digit()));
    sized
        || matches!(
            word,
            "bool"
                | "f16"
                | "f32"
                | "f64"
                | "f80"
                | "f128"
                | "void"
                | "type"
                | "anyerror"
                | "anyopaque"
                | "anyframe"
                | "anytype"
                | "noreturn"
                | "isize"
                | "usize"
                | "comptime_int"
                | "comptime_float"
                | "c_char"
                | "c_short"
                | "c_ushort"
                | "c_int"
                | "c_uint"
                | "c_long"
                | "c_ulong"
                | "c_longlong"
                | "c_ulonglong"
                | "c_longdouble"
        )
}

/// What a sign or a word of the language is in zig wherever it stands.
fn zig_plain(sign: &str) -> Option<(u8, &'static str)> {
    Some(match sign {
        "null" | "unreachable" | "undefined" => (8, "constant.builtin"),
        "..." => (22, "variable.builtin"),
        "asm" | "defer" | "errdefer" | "test" | "error" | "const" | "var" => (25, "keyword"),
        "struct" | "union" | "enum" | "opaque" => (26, "keyword.type"),
        "async" | "await" | "suspend" | "nosuspend" | "resume" => (27, "keyword.coroutine"),
        "fn" => (28, "keyword.function"),
        "and" | "or" | "orelse" => (29, "keyword.operator"),
        "return" => (30, "keyword.return"),
        "if" | "else" | "switch" => (31, "keyword.conditional"),
        "for" | "while" | "break" | "continue" => (32, "keyword.repeat"),
        "usingnamespace" | "export" => (33, "keyword.import"),
        "try" | "catch" => (34, "keyword.exception"),
        "volatile" | "allowzero" | "noalias" | "addrspace" | "align" | "callconv"
        | "linksection" | "pub" | "inline" | "noinline" | "extern" | "comptime" | "packed"
        | "threadlocal" => (35, "keyword.modifier"),
        "(" | ")" | "[" | "]" | "{" | "}" => (43, "punctuation.bracket"),
        ";" | "." | "," | ":" | "=>" | "->" => (44, "punctuation.delimiter"),
        _ if sign.starts_with(|one: char| one.is_ascii_punctuation() && !"_@\"'".contains(one)) => {
            (36, "operator")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown_spans::tests::{Json, byte_at};
    use std::collections::BTreeMap;

    type Shown = (Range<usize>, String);

    /// The lines of the record with this label: the name with its language, the text and its
    /// highlights. Those without a character are left out, nobody can see them.
    fn recorded(label: &str) -> Vec<(String, String, String, Vec<Shown>)> {
        let record = include_str!("../../../lanes/t18/code_colors_probe.out").lines();
        let lines = record.filter_map(|line| line.strip_prefix(label)?.strip_prefix('\t'));
        let read = |line: &str| {
            let line = Json::read(line);
            let language = line.get("language").str().to_string();
            let name = format!("{language}, {}", line.get("name").str());
            let text = line.get("text").str().to_string();
            let spans = line.get("highlights").list().iter().map(|one| {
                let one = one.list();
                let place = |at: usize| byte_at(&text, one[at].number());
                (place(0)..place(1), one[2].str().to_string())
            });
            let spans = spans.filter(|one| !one.0.is_empty()).collect();
            (name, language, text, spans)
        };
        lines.map(read).collect()
    }

    fn found(text: &str, language: &str) -> Vec<Shown> {
        let spans = code_spans(text, language).unwrap().into_iter();
        spans
            .map(|one| (one.start..one.end, one.group.to_string()))
            .collect()
    }

    /// The highlights of `left` that `right` has not, each as often as it is missing.
    fn without(left: &[Shown], right: &[Shown]) -> Vec<Shown> {
        let mut rest = right.to_vec();
        let mut missing = Vec::new();
        for one in left {
            match rest.iter().position(|other| other == one) {
                Some(at) => {
                    rest.remove(at);
                }
                None => missing.push(one.clone()),
            }
        }
        missing
    }

    /// Compares the lines with the label in one language: how many texts have the recorded highlights
    /// in the recorded order, how many highlights the record holds, and which are missing (-) or too
    /// many (+) in the others, by their groups.
    fn compare(label: &str, language: &str) -> String {
        let (mut texts, mut equal, mut spans) = (0, 0, 0);
        let mut differ: BTreeMap<String, usize> = BTreeMap::new();
        for (_, _, text, expected) in recorded(label).into_iter().filter(|one| one.1 == language) {
            let found = found(&text, language);
            texts += 1;
            equal += usize::from(found == expected);
            spans += expected.len();
            for (sign, all) in [
                ('-', without(&expected, &found)),
                ('+', without(&found, &expected)),
            ] {
                for one in all {
                    *differ.entry(format!("{sign}{}", one.1)).or_default() += 1;
                }
            }
        }
        let differ: Vec<String> = differ
            .iter()
            .map(|one| format!(" {}:{}", one.0, one.1))
            .collect();
        format!("{equal} of {texts}, {spans}{}", differ.concat())
    }

    #[test]
    fn every_sample_has_the_recorded_highlights() {
        assert_eq!(compare("code", "typescript"), "41 of 41, 3527");
        assert_eq!(compare("code", "javascript"), "21 of 21, 1227");
        // "zig, constants" is no whole zig: the original's tree holds an error before the function
        // in it and loses its name.
        assert_eq!(compare("code", "zig"), "21 of 22, 2087 +function:1");
    }

    /// Code that breaks off. The original's grammar puts the rest into an error of the tree and with it
    /// loses names, or reads them as others; which ones no rule of the queries says. NOT GIVEN by the
    /// scanner, which reads on as if the code were whole.
    #[test]
    fn beginnings_of_samples_differ_in_the_counted_highlights() {
        assert_eq!(
            compare("cut", "typescript"),
            "12 of 39, 1917 +comment:1 +comment.documentation:1 +constant:3 +function:9 \
             +function.call:1 +function.method:8 +function.method.call:2 +keyword.conditional:1 \
             +keyword.import:2 +punctuation.bracket:1 +punctuation.delimiter:3 \
             +punctuation.special:1 +spell:1 +type:1 +variable:4 +variable.parameter:3 \
             -constant:16 -keyword:1 -punctuation.delimiter:2 -string.regexp:1 -type:3 \
             -type.builtin:1 -variable:15 -variable.parameter:1"
        );
        assert_eq!(
            compare("cut", "javascript"),
            "10 of 24, 850 +comment:1 +function:4 +function.method:11 -operator:1 -variable:1"
        );
        assert_eq!(
            compare("cut", "zig"),
            "9 of 22, 1349 +function:11 +function.call:2 +type:5 +variable.member:1 \
             +variable.parameter:1"
        );
    }

    /// Code is drawn while it is written: no beginning of a sample may stop the scanner, and every
    /// highlight lies in the text.
    #[test]
    fn every_beginning_of_every_sample_has_its_highlights_in_the_text() {
        let mut beginnings = 0;
        for (name, language, text, _) in recorded("code") {
            for (end, _) in text.char_indices() {
                let text = &text[..end];
                for one in code_spans(text, &language).unwrap() {
                    let whole = text
                        .get(one.start..one.end)
                        .is_some_and(|it| !it.is_empty());
                    assert!(whole, "{name} at {end}: {one:?}");
                }
                beginnings += 1;
            }
        }
        assert_eq!(beginnings, 12_606);
    }

    #[test]
    fn deep_code_does_not_go_deeper_than_the_scanner() {
        let cases = [
            ("typescript", "(["),
            ("typescript", "a<b<"),
            ("typescript", "(a: "),
            ("javascript", "{(`${"),
            ("javascript", "<a b={"),
            ("javascript", "<a>{"),
            ("zig", ".{("),
        ];
        for (language, one) in cases {
            let text = one.repeat(1_000);
            assert!(code_spans(&text, language).is_some());
        }
    }

    #[test]
    fn another_language_has_no_scanner() {
        assert_eq!(code_spans("a", "rust"), None);
    }
}

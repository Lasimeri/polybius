//! Backtracking matcher for the JavaScript regular expressions the automaton engine cannot run:
//! lookahead `(?=..)` `(?!..)`, lookbehind `(?<=..)` `(?<!..)` and backreferences `\1`
//! `\k<name>`.
//!
//! No TypeScript file is ported here. [`crate::js_regex::JsRegex::new`] compiles a pattern with
//! this module when [`crate::translate::translate`] reports one of those three features as
//! unsupported; every other pattern keeps the `regex` crate engine.
//!
//! # Design
//!
//! The pattern is parsed into a tree ([`compile`]), compiled into a small instruction program
//! and run by a backtracking machine with an explicit stack (no recursion per character, so a
//! long input cannot overflow the thread stack). The stack holds choice points and undo records
//! for every capture, loop counter and loop start it overwrites; failing pops records until the
//! next choice point. Lookaround bodies run as a nested machine on the same stack: a positive
//! lookaround keeps the undo records of its body and drops its choice points (it is atomic), a
//! negative one unwinds everything its body did.
//!
//! Matching follows the ECMAScript `RegExpBuiltinExec` semantics: greedy and lazy quantifiers
//! with the empty-iteration check of `RepeatMatcher` (an optional iteration that matches empty
//! fails), captures of a quantified group reset at every iteration, captures inside a negative
//! lookaround never visible afterwards, a backreference to a group that did not take part
//! matching empty, lookbehind bodies matched right to left (captures and backreferences
//! included), `^` `$` with `m` at `\n`, `\r`, U+2028 and U+2029 (an empty line between the `\r`
//! and `\n` of a CRLF), `\b` over the ASCII word characters plus U+017F and U+212A with `iu`.
//!
//! Characters, classes, `.` and escapes are not reinterpreted here: each one is translated by
//! [`crate::translate::translate`] into `regex` syntax and compiled into a one-character
//! `regex::Regex`, so they mean exactly what they mean to the automaton engine (the dialect and
//! its documented differences, including `Canonicalize` for `i` with and without `u`). The
//! first 256 code points of every such set are answered from a bitmap computed at compile time.
//!
//! # Differences from JavaScript
//!
//! - Positions are code points, as in the automaton engine: without `u`, JavaScript can match
//!   half of an astral character; this machine cannot (a Rust `&str` has no lone surrogates).
//! - A case-insensitive backreference without `u` compares under the exact non-Unicode
//!   `Canonicalize` of the translator; with `u` under simple case folding approximated with the
//!   standard library mappings (a character folds to the lowercase of its uppercase when both
//!   are single characters, except U+0130 and U+0131 which fold to themselves). The 43 `iu`
//!   backreference rows of tests/lookaround.rs agree with JavaScript.
//! - Every search has a step budget ([`STEP_BUDGET_BASE`] plus [`STEP_BUDGET_PER_BYTE`] per byte
//!   of the searched text). A search that exhausts it ends with `RegexError::Engine` instead of
//!   running for minutes, where JavaScript would keep backtracking.

use crate::js_regex::RegexError;
use crate::translate::{
    Flags, canonicalize_non_unicode, is_group_name_part, is_group_name_start, prescan, translate,
};

/// Steps every search may take regardless of the text length. One step is one instruction or
/// one popped stack record; a step costs a few nanoseconds, so the base allows about 0.05 s.
pub const STEP_BUDGET_BASE: u64 = 10_000_000;

/// Steps added per byte of the searched text, so that a linear or mildly quadratic scan of a
/// long text is never cut short while an exponential one still is.
pub const STEP_BUDGET_PER_BYTE: u64 = 100;

/// Deepest group nesting accepted (the limit of the translator too).
const MAX_DEPTH: usize = 300;

/// A capture slot that is not set.
const UNSET: usize = usize::MAX;

/// Why the parser stopped.
enum Fail {
    /// A JavaScript `SyntaxError`, with V8's message.
    Syntax(String),
    /// The `regex` crate refused a translated character set.
    Engine(String),
}

type Parsed<T> = Result<T, Fail>;

fn syntax<T>(message: &str) -> Parsed<T> {
    Err(Fail::Syntax(message.to_owned()))
}

/// A zero-width assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assertion {
    /// `^`.
    Start,
    /// `$`.
    End,
    /// `\b`.
    WordBoundary,
    /// `\B`.
    NotWordBoundary,
}

/// The pattern tree.
#[derive(Debug)]
enum Node {
    Empty,
    /// A literal code point compared exactly (only without `i`).
    Char(char),
    /// One code point of a translated set (index into the atom table).
    Atom(usize),
    Assert(Assertion),
    /// A group; `index` is the capture number of a capturing group.
    Group {
        index: Option<usize>,
        body: Box<Node>,
    },
    Look {
        behind: bool,
        negate: bool,
        body: Box<Node>,
    },
    /// A backreference (index into the backreference table).
    BackRef(usize),
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    /// A quantified term; `groups` is the range of capture numbers inside it.
    Repeat {
        body: Box<Node>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        groups: (usize, usize),
    },
}

/// What a parsed term allows after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Term {
    /// A quantifier may follow.
    Quantifiable,
    /// `^ $ \b \B`: a quantifier is "Nothing to repeat".
    Assertion,
    /// Lookbehind, and lookahead with `u`: a quantifier is "Invalid quantifier".
    Fixed,
}

/// One code point set: a bitmap of the first 256 code points and the `regex` that decides the
/// rest.
#[derive(Debug)]
struct Atom {
    latin1: [u64; 4],
    regex: regex::Regex,
}

impl Atom {
    fn new(pattern: &str) -> Parsed<Atom> {
        let regex = regex::Regex::new(&format!("\\A(?:{pattern})\\z"))
            .map_err(|error| Fail::Engine(error.to_string()))?;
        let mut latin1 = [0u64; 4];
        let mut buffer = [0u8; 4];
        for code in 0u32..256 {
            let c = char::from_u32(code).unwrap_or('\0');
            let bit = u64::from(regex.is_match(c.encode_utf8(&mut buffer)));
            latin1[(code >> 6) as usize] |= bit << (code & 63);
        }
        Ok(Atom { latin1, regex })
    }

    #[inline]
    fn matches(&self, c: char) -> bool {
        let code = u32::from(c);
        if code < 256 {
            return (self.latin1[(code >> 6) as usize] >> (code & 63)) & 1 == 1;
        }
        let mut buffer = [0u8; 4];
        self.regex.is_match(c.encode_utf8(&mut buffer))
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    flags: Flags,
    total_groups: usize,
    has_named_groups: bool,
    names: Vec<Option<String>>,
    depth: usize,
    disjunction_count: usize,
    alternative_path: Vec<(usize, usize)>,
    group_paths: Vec<(String, Vec<(usize, usize)>)>,
    atoms: Vec<Atom>,
    atom_keys: Vec<String>,
    backrefs: Vec<Vec<usize>>,
    named_refs: Vec<(usize, String)>,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.chars[from..to.min(self.chars.len())].iter().collect()
    }

    fn parse_disjunction(&mut self) -> Parsed<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return syntax("Regular expression too large");
        }
        let disjunction = self.disjunction_count;
        self.disjunction_count += 1;
        let mut alternatives = Vec::new();
        let mut index = 0usize;
        loop {
            self.alternative_path.push((disjunction, index));
            let alternative = self.parse_alternative();
            self.alternative_path.pop();
            alternatives.push(alternative?);
            if self.eat('|') {
                index += 1;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(match alternatives.len() {
            1 => alternatives.swap_remove(0),
            _ => Node::Alt(alternatives),
        })
    }

    fn parse_alternative(&mut self) -> Parsed<Node> {
        let mut terms = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            terms.push(self.parse_term()?);
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.swap_remove(0),
            _ => Node::Concat(terms),
        })
    }

    /// The same rule as the translator: an earlier group of the same name must sit in another
    /// alternative of some enclosing disjunction (ES2025 duplicate named groups).
    fn name_is_available(&self, name: &str) -> bool {
        self.group_paths
            .iter()
            .filter(|(existing, _)| existing == name)
            .all(|(_, path)| {
                path.iter().any(|(disjunction, alternative)| {
                    self.alternative_path
                        .iter()
                        .any(|(other, other_alternative)| {
                            other == disjunction && other_alternative != alternative
                        })
                })
            })
    }

    fn parse_term(&mut self) -> Parsed<Node> {
        let groups_before = self.names.len();
        let Some(c) = self.next() else {
            return Ok(Node::Empty);
        };
        let (node, term) = match c {
            '^' => (Node::Assert(Assertion::Start), Term::Assertion),
            '$' => (Node::Assert(Assertion::End), Term::Assertion),
            '(' => self.parse_group()?,
            '.' => (self.translated(".".to_owned())?, Term::Quantifiable),
            '[' => {
                let start = self.pos - 1;
                let end = self.class_end(start);
                self.pos = end;
                (self.translated(self.slice(start, end))?, Term::Quantifiable)
            }
            '\\' => self.parse_escape()?,
            '*' | '+' | '?' => return syntax("Nothing to repeat"),
            '{' => {
                if self.braced_quantifier_at(self.pos - 1).is_some() {
                    return syntax("Nothing to repeat");
                }
                if self.flags.unicode {
                    return syntax("Incomplete quantifier");
                }
                (self.literal('{')?, Term::Quantifiable)
            }
            '}' | ']' => {
                if self.flags.unicode {
                    return syntax("Lone quantifier brackets");
                }
                (self.literal(c)?, Term::Quantifiable)
            }
            other => (self.literal(other)?, Term::Quantifiable),
        };
        match term {
            Term::Quantifiable => self.parse_quantifier(node, groups_before),
            Term::Assertion if self.at_quantifier() => syntax("Nothing to repeat"),
            Term::Fixed if self.at_quantifier() => syntax("Invalid quantifier"),
            Term::Assertion | Term::Fixed => Ok(node),
        }
    }

    /// The end (exclusive) of the class that starts at `start` (`[`), or the end of the pattern
    /// when it is unterminated (the translator then reports the error).
    fn class_end(&self, start: usize) -> usize {
        let mut index = start + 1;
        while index < self.chars.len() {
            match self.chars[index] {
                '\\' => index += 2,
                ']' => return index + 1,
                _ => index += 1,
            }
        }
        self.chars.len()
    }

    fn parse_group(&mut self) -> Parsed<(Node, Term)> {
        if self.eat('?') {
            match self.next() {
                Some(':') => {
                    let body = self.group_body()?;
                    Ok((
                        Node::Group {
                            index: None,
                            body: Box::new(body),
                        },
                        Term::Quantifiable,
                    ))
                }
                Some(c @ ('=' | '!')) => {
                    let body = self.group_body()?;
                    let term = if self.flags.unicode {
                        Term::Fixed
                    } else {
                        Term::Quantifiable
                    };
                    Ok((
                        Node::Look {
                            behind: false,
                            negate: c == '!',
                            body: Box::new(body),
                        },
                        term,
                    ))
                }
                Some('<') if matches!(self.peek(), Some('=' | '!')) => {
                    let negate = self.next() == Some('!');
                    let body = self.group_body()?;
                    Ok((
                        Node::Look {
                            behind: true,
                            negate,
                            body: Box::new(body),
                        },
                        Term::Fixed,
                    ))
                }
                Some('<') => {
                    let name = self.parse_group_name()?;
                    if !self.name_is_available(&name) {
                        return syntax("Duplicate capture group name");
                    }
                    self.group_paths
                        .push((name.clone(), self.alternative_path.clone()));
                    self.names.push(Some(name));
                    self.capture_group()
                }
                _ => syntax("Invalid group"),
            }
        } else {
            self.names.push(None);
            self.capture_group()
        }
    }

    fn capture_group(&mut self) -> Parsed<(Node, Term)> {
        let index = self.names.len();
        let body = self.group_body()?;
        Ok((
            Node::Group {
                index: Some(index),
                body: Box::new(body),
            },
            Term::Quantifiable,
        ))
    }

    fn group_body(&mut self) -> Parsed<Node> {
        let body = self.parse_disjunction()?;
        if !self.eat(')') {
            return syntax("Unterminated group");
        }
        Ok(body)
    }

    fn parse_group_name(&mut self) -> Parsed<String> {
        let mut name = String::new();
        loop {
            let Some(c) = self.next() else {
                return syntax("Invalid capture group name");
            };
            if c == '>' {
                break;
            }
            let valid = if name.is_empty() {
                is_group_name_start(c)
            } else {
                is_group_name_part(c)
            };
            if !valid {
                return syntax("Invalid capture group name");
            }
            name.push(c);
        }
        if name.is_empty() {
            return syntax("Invalid capture group name");
        }
        Ok(name)
    }

    /// An escape outside a class (the backslash consumed).
    fn parse_escape(&mut self) -> Parsed<(Node, Term)> {
        let Some(c) = self.peek() else {
            return syntax("\\ at end of pattern");
        };
        let start = self.pos - 1;
        match c {
            'b' | 'B' => {
                self.pos += 1;
                let assertion = if c == 'b' {
                    Assertion::WordBoundary
                } else {
                    Assertion::NotWordBoundary
                };
                Ok((Node::Assert(assertion), Term::Assertion))
            }
            '1'..='9' => {
                let mut value = 0u64;
                let mut end = self.pos;
                while let Some(digit) = self.chars.get(end).and_then(|d| d.to_digit(10)) {
                    value = value.saturating_mul(10).saturating_add(u64::from(digit));
                    end += 1;
                }
                if let Ok(group) = usize::try_from(value)
                    && group <= self.total_groups
                {
                    self.pos = end;
                    let slot = self.backrefs.len();
                    self.backrefs.push(vec![group]);
                    return Ok((Node::BackRef(slot), Term::Quantifiable));
                }
                if self.flags.unicode {
                    return syntax("Invalid escape");
                }
                let end = if c >= '8' {
                    self.pos + 1
                } else {
                    self.octal_end(self.pos + 1, c.to_digit(8).unwrap_or(0))
                };
                self.pos = end;
                Ok((self.translated(self.slice(start, end))?, Term::Quantifiable))
            }
            'k' if self.flags.unicode || self.has_named_groups => {
                self.pos += 1;
                if !self.eat('<') {
                    return syntax("Invalid named reference");
                }
                let name = self.parse_group_name()?;
                let slot = self.backrefs.len();
                self.backrefs.push(Vec::new());
                self.named_refs.push((slot, name));
                Ok((Node::BackRef(slot), Term::Quantifiable))
            }
            'c' if !self.flags.unicode
                && !self
                    .chars
                    .get(self.pos + 1)
                    .is_some_and(char::is_ascii_alphabetic) =>
            {
                // Annex B: a `\c` that is no control escape is a backslash; the `c` follows.
                Ok((self.literal('\\')?, Term::Quantifiable))
            }
            _ => {
                let end = self.escape_end(self.pos);
                self.pos = end;
                Ok((self.translated(self.slice(start, end))?, Term::Quantifiable))
            }
        }
    }

    /// The end of a legacy octal escape whose first digit (value `first`) ends before `from`.
    fn octal_end(&self, from: usize, first: u32) -> usize {
        let mut value = first;
        let mut end = from;
        for _ in 0..2 {
            match self.chars.get(end).and_then(|c| c.to_digit(8)) {
                Some(digit) if value * 8 + digit <= 255 => {
                    value = value * 8 + digit;
                    end += 1;
                }
                _ => break,
            }
        }
        end
    }

    fn hex_at(&self, at: usize, count: usize) -> Option<u32> {
        let mut value = 0u32;
        for offset in 0..count {
            value = value * 16 + self.chars.get(at + offset)?.to_digit(16)?;
        }
        Some(value)
    }

    /// The end of the character escape whose letter sits at `at` (the extent the translator
    /// consumes for it).
    fn escape_end(&self, at: usize) -> usize {
        let unicode = self.flags.unicode;
        let after = |index: usize| self.chars.get(index).copied();
        match after(at) {
            Some('0') if after(at + 1).is_some_and(|c| c.is_ascii_digit()) => {
                if unicode {
                    at + 2
                } else {
                    self.octal_end(at + 1, 0)
                }
            }
            Some('x') if self.hex_at(at + 1, 2).is_some() => at + 3,
            Some('u') if unicode && after(at + 1) == Some('{') => {
                let mut end = at + 2;
                while after(end).is_some_and(|c| c.is_ascii_hexdigit()) {
                    end += 1;
                }
                if after(end) == Some('}') {
                    end + 1
                } else {
                    end
                }
            }
            Some('u') => match self.hex_at(at + 1, 4) {
                Some(unit) => {
                    let end = at + 5;
                    let pair = (0xD800..0xDC00).contains(&unit)
                        && after(end) == Some('\\')
                        && after(end + 1) == Some('u')
                        && self
                            .hex_at(end + 2, 4)
                            .is_some_and(|low| (0xDC00..0xE000).contains(&low));
                    if pair { end + 6 } else { end }
                }
                None => at + 1,
            },
            Some('p' | 'P') if unicode && after(at + 1) == Some('{') => {
                let mut end = at + 2;
                while after(end).is_some_and(|c| c != '}') {
                    end += 1;
                }
                (end + 1).min(self.chars.len())
            }
            Some('c') if after(at + 1).is_some_and(|c| c.is_ascii_alphabetic()) => at + 2,
            _ => at + 1,
        }
    }

    fn at_quantifier(&self) -> bool {
        match self.peek() {
            Some('*' | '+' | '?') => true,
            Some('{') => self.braced_quantifier_at(self.pos).is_some(),
            _ => false,
        }
    }

    /// `{n}`, `{n,}` or `{n,m}` starting at `at`: `(min, max, end)`.
    fn braced_quantifier_at(&self, at: usize) -> Option<(u64, Option<u64>, usize)> {
        if self.chars.get(at) != Some(&'{') {
            return None;
        }
        let read_number = |from: usize| -> Option<(u64, usize)> {
            let mut end = from;
            let mut value = 0u64;
            while let Some(digit) = self.chars.get(end).and_then(|c| c.to_digit(10)) {
                value = value.saturating_mul(10).saturating_add(u64::from(digit));
                end += 1;
            }
            (end > from).then_some((value, end))
        };
        let (min, mut end) = read_number(at + 1)?;
        let max = if self.chars.get(end) == Some(&',') {
            end += 1;
            match read_number(end) {
                Some((value, next)) => {
                    end = next;
                    Some(value)
                }
                None => None,
            }
        } else {
            Some(min)
        };
        (self.chars.get(end) == Some(&'}')).then_some((min, max, end + 1))
    }

    fn parse_quantifier(&mut self, node: Node, groups_before: usize) -> Parsed<Node> {
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => match self.braced_quantifier_at(self.pos) {
                Some((min, max, end)) => {
                    if max.is_some_and(|max| min > max) {
                        return syntax("numbers out of order in {} quantifier");
                    }
                    self.pos = end - 1;
                    (min, max)
                }
                None => return Ok(node),
            },
            _ => return Ok(node),
        };
        self.pos += 1;
        let greedy = !self.eat('?');
        if self.at_quantifier() {
            return syntax("Nothing to repeat");
        }
        let clamp = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(Node::Repeat {
            body: Box::new(node),
            min: clamp(min),
            max: max.map(clamp),
            greedy,
            groups: (groups_before + 1, self.names.len() + 1),
        })
    }

    /// A literal code point: compared exactly, or as a case-insensitive set under `i`.
    fn literal(&mut self, c: char) -> Parsed<Node> {
        if self.flags.ignore_case {
            // The translator owns the meaning of `i` (Canonicalize with and without `u`).
            let code = u32::from(c);
            let escape = if self.flags.unicode {
                format!("\\u{{{code:X}}}")
            } else if code > 0xFFFF {
                let offset = code - 0x10000;
                format!(
                    "\\u{:04X}\\u{:04X}",
                    0xD800 + (offset >> 10),
                    0xDC00 + (offset & 0x3FF)
                )
            } else {
                format!("\\u{code:04X}")
            };
            self.translated(escape)
        } else {
            Ok(Node::Char(c))
        }
    }

    /// A class, `.` or escape, translated exactly as the automaton engine translates it.
    fn translated(&mut self, source: String) -> Parsed<Node> {
        let flags = Flags {
            has_indices: false,
            global: false,
            multiline: false,
            sticky: false,
            ..self.flags
        };
        match translate(&source, &flags) {
            Ok(translation) => self.atom(translation.pattern),
            Err(RegexError::Syntax { message, .. }) => Err(Fail::Syntax(message)),
            Err(other) => Err(Fail::Engine(other.to_string())),
        }
    }

    fn atom(&mut self, pattern: String) -> Parsed<Node> {
        if let Some(index) = self.atom_keys.iter().position(|key| *key == pattern) {
            return Ok(Node::Atom(index));
        }
        self.atoms.push(Atom::new(&pattern)?);
        self.atom_keys.push(pattern);
        Ok(Node::Atom(self.atoms.len() - 1))
    }
}

/// One step of a single-character repetition.
#[derive(Debug, Clone, Copy)]
enum Unit {
    Char(char),
    Atom(usize),
}

/// One instruction. `back` is true inside a lookbehind body (the machine reads to the left).
#[derive(Debug, Clone, Copy)]
enum Inst {
    Char(char, bool),
    Atom(usize, bool),
    Assert(Assertion),
    /// Try the first target; on failure the second.
    Split(usize, usize),
    Jmp(usize),
    Save(usize),
    /// Unset the capture slots `from..to`.
    Clear(usize, usize),
    BackRef(usize, bool),
    /// A lookaround; its body starts at the next instruction and ends at `end` (a `LookEnd`).
    Look {
        negate: bool,
        end: usize,
    },
    LookEnd,
    LoopInit(usize),
    LoopTest {
        id: usize,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        exit: usize,
    },
    LoopIter(usize),
    LoopEnd {
        id: usize,
        min: u32,
        head: usize,
    },
    /// A repetition of one character (no captures, never empty): consumed in a tight loop.
    Star {
        unit: Unit,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        back: bool,
    },
    Match,
}

/// A compiled backtracking program.
#[derive(Debug)]
pub struct Program {
    insts: Vec<Inst>,
    atoms: Vec<Atom>,
    backrefs: Vec<Vec<usize>>,
    group_count: usize,
    loop_count: usize,
    ignore_case: bool,
    unicode: bool,
    multiline: bool,
    word_extra: bool,
    first: Option<char>,
}

struct Compiler {
    insts: Vec<Inst>,
    loops: usize,
}

impl Compiler {
    fn push(&mut self, inst: Inst) -> usize {
        self.insts.push(inst);
        self.insts.len() - 1
    }

    fn emit(&mut self, node: &Node, back: bool) {
        match node {
            Node::Empty => {}
            Node::Char(c) => {
                self.push(Inst::Char(*c, back));
            }
            Node::Atom(index) => {
                self.push(Inst::Atom(*index, back));
            }
            Node::Assert(assertion) => {
                self.push(Inst::Assert(*assertion));
            }
            Node::Group { index, body } => match index {
                Some(group) => {
                    let (first, second) = if back {
                        (2 * group + 1, 2 * group)
                    } else {
                        (2 * group, 2 * group + 1)
                    };
                    self.push(Inst::Save(first));
                    self.emit(body, back);
                    self.push(Inst::Save(second));
                }
                None => self.emit(body, back),
            },
            Node::Look {
                behind,
                negate,
                body,
            } => {
                let at = self.push(Inst::Look {
                    negate: *negate,
                    end: 0,
                });
                self.emit(body, *behind);
                let end = self.push(Inst::LookEnd);
                self.insts[at] = Inst::Look {
                    negate: *negate,
                    end,
                };
            }
            Node::BackRef(index) => {
                self.push(Inst::BackRef(*index, back));
            }
            Node::Concat(items) => {
                if back {
                    for item in items.iter().rev() {
                        self.emit(item, back);
                    }
                } else {
                    for item in items {
                        self.emit(item, back);
                    }
                }
            }
            Node::Alt(alternatives) => {
                let mut jumps = Vec::new();
                let last = alternatives.len().saturating_sub(1);
                for (index, alternative) in alternatives.iter().enumerate() {
                    if index == last {
                        self.emit(alternative, back);
                        break;
                    }
                    let split = self.push(Inst::Split(0, 0));
                    self.emit(alternative, back);
                    jumps.push(self.push(Inst::Jmp(0)));
                    self.insts[split] = Inst::Split(split + 1, self.insts.len());
                }
                let end = self.insts.len();
                for jump in jumps {
                    self.insts[jump] = Inst::Jmp(end);
                }
            }
            Node::Repeat {
                body,
                min,
                max,
                greedy,
                groups,
            } => self.emit_repeat(body, *min, *max, *greedy, *groups, back),
        }
    }

    fn emit_repeat(
        &mut self,
        body: &Node,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        groups: (usize, usize),
        back: bool,
    ) {
        if max == Some(0) {
            return;
        }
        if min == 1 && max == Some(1) {
            self.emit(body, back);
            return;
        }
        let unit = match body {
            Node::Char(c) => Some(Unit::Char(*c)),
            Node::Atom(index) => Some(Unit::Atom(*index)),
            _ => None,
        };
        if let Some(unit) = unit {
            self.push(Inst::Star {
                unit,
                min,
                max,
                greedy,
                back,
            });
            return;
        }
        let id = self.loops;
        self.loops += 1;
        self.push(Inst::LoopInit(id));
        let head = self.push(Inst::LoopTest {
            id,
            min,
            max,
            greedy,
            exit: 0,
        });
        self.push(Inst::LoopIter(id));
        if groups.0 < groups.1 {
            self.push(Inst::Clear(2 * groups.0, 2 * groups.1));
        }
        self.emit(body, back);
        self.push(Inst::LoopEnd { id, min, head });
        let exit = self.insts.len();
        self.insts[head] = Inst::LoopTest {
            id,
            min,
            max,
            greedy,
            exit,
        };
    }
}

/// The literal character every match must start with, when the pattern says so plainly.
fn first_char(node: &Node) -> Option<char> {
    match node {
        Node::Char(c) => Some(*c),
        Node::Concat(items) => items.first().and_then(first_char),
        Node::Group { body, .. } => first_char(body),
        Node::Repeat { body, min, .. } if *min > 0 => first_char(body),
        _ => None,
    }
}

/// Compiles JavaScript pattern text and flags into a backtracking [`Program`] and the capture
/// group names (`names[i]` is the name of group `i + 1`).
pub fn compile(pattern: &str, flags: &Flags) -> Result<(Program, Vec<Option<String>>), RegexError> {
    let chars: Vec<char> = pattern.chars().collect();
    let (total_groups, has_named_groups) = prescan(&chars);
    let mut parser = Parser {
        chars,
        pos: 0,
        flags: *flags,
        total_groups,
        has_named_groups,
        names: Vec::new(),
        depth: 0,
        disjunction_count: 0,
        alternative_path: Vec::new(),
        group_paths: Vec::new(),
        atoms: Vec::new(),
        atom_keys: Vec::new(),
        backrefs: Vec::new(),
        named_refs: Vec::new(),
    };
    let fail = |error: Fail| match error {
        Fail::Syntax(message) => RegexError::Syntax {
            pattern: pattern.to_owned(),
            flags: flags.canonical(),
            message,
        },
        Fail::Engine(message) => RegexError::Engine { message },
    };
    let root = parser.parse_disjunction().map_err(fail)?;
    if parser.pos < parser.chars.len() {
        return Err(fail(Fail::Syntax("Unmatched ')'".to_owned())));
    }
    for (slot, name) in std::mem::take(&mut parser.named_refs) {
        let groups: Vec<usize> = parser
            .names
            .iter()
            .enumerate()
            .filter(|(_, candidate)| candidate.as_deref() == Some(name.as_str()))
            .map(|(index, _)| index + 1)
            .collect();
        if groups.is_empty() {
            return Err(fail(Fail::Syntax(
                "Invalid named capture referenced".to_owned(),
            )));
        }
        parser.backrefs[slot] = groups;
    }
    let mut compiler = Compiler {
        insts: Vec::new(),
        loops: 0,
    };
    compiler.push(Inst::Save(0));
    compiler.emit(&root, false);
    compiler.push(Inst::Save(1));
    compiler.push(Inst::Match);
    let program = Program {
        insts: compiler.insts,
        atoms: parser.atoms,
        backrefs: parser.backrefs,
        group_count: parser.names.len(),
        loop_count: compiler.loops,
        ignore_case: flags.ignore_case,
        unicode: flags.unicode,
        multiline: flags.multiline,
        word_extra: flags.ignore_case && flags.unicode,
        first: first_char(&root),
    };
    Ok((program, parser.names))
}

/// A record of the machine's stack.
#[derive(Debug, Clone, Copy)]
enum Frame {
    /// Resume at `pc` with position `pos`.
    Branch { pc: usize, pos: usize },
    /// Restore a capture slot.
    Slot { slot: usize, old: usize },
    /// Restore a loop counter.
    Counter { id: usize, old: u32 },
    /// Restore a loop iteration start.
    IterStart { id: usize, old: usize },
    /// A greedy one-character repetition that can still give back characters down to `limit`.
    StarGreedy {
        pc: usize,
        pos: usize,
        limit: usize,
        back: bool,
    },
    /// A lazy one-character repetition (the `Star` at `pc`) that can still take one more.
    StarLazy { pc: usize, pos: usize, count: u32 },
}

/// The step budget ran out.
struct Exhausted;

/// The character before byte offset `pos`, if any.
#[inline]
fn char_before(text: &str, pos: usize) -> Option<char> {
    text[..pos].chars().next_back()
}

/// The character at byte offset `pos`, if any.
#[inline]
fn char_at(text: &str, pos: usize) -> Option<char> {
    text[pos..].chars().next()
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// ECMAScript `Canonicalize` for a backreference under `i`: simple case folding with `u`, the
/// uppercase rule of [`canonicalize_non_unicode`] without it.
fn canonicalize(c: char, unicode: bool) -> char {
    if unicode {
        fold(c)
    } else {
        canonicalize_non_unicode(c)
    }
}

/// Unicode simple case folding as the backreference comparison under `iu` uses it.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    if c == '\u{130}' || c == '\u{131}' {
        return c;
    }
    if let Some(upper) = single(c.to_uppercase())
        && let Some(lower) = single(upper.to_lowercase())
    {
        return lower;
    }
    single(c.to_lowercase()).unwrap_or(c)
}

/// The only character of a case mapping, or `None` when it maps to several.
fn single(mut mapping: impl Iterator<Item = char>) -> Option<char> {
    let first = mapping.next()?;
    mapping.next().is_none().then_some(first)
}

struct Machine<'p, 't> {
    prog: &'p Program,
    text: &'t str,
    slots: Vec<usize>,
    counters: Vec<u32>,
    iter_start: Vec<usize>,
    stack: Vec<Frame>,
    steps: u64,
}

impl Machine<'_, '_> {
    #[inline]
    fn tick(&mut self) -> Result<(), Exhausted> {
        if self.steps == 0 {
            return Err(Exhausted);
        }
        self.steps -= 1;
        Ok(())
    }

    #[inline]
    fn unit_matches(&self, unit: Unit, c: char) -> bool {
        match unit {
            Unit::Char(expected) => c == expected,
            Unit::Atom(index) => self.prog.atoms[index].matches(c),
        }
    }

    /// The position after one character matching `unit` read from `pos` (leftwards when
    /// `back`).
    #[inline]
    fn step_unit(&self, unit: Unit, pos: usize, back: bool) -> Option<usize> {
        if back {
            let c = char_before(self.text, pos)?;
            self.unit_matches(unit, c).then(|| pos - c.len_utf8())
        } else {
            let c = char_at(self.text, pos)?;
            self.unit_matches(unit, c).then(|| pos + c.len_utf8())
        }
    }

    fn set_slot(&mut self, slot: usize, value: usize) {
        let old = self.slots[slot];
        if old != value {
            self.stack.push(Frame::Slot { slot, old });
            self.slots[slot] = value;
        }
    }

    fn set_counter(&mut self, id: usize, value: u32) {
        let old = self.counters[id];
        self.stack.push(Frame::Counter { id, old });
        self.counters[id] = value;
    }

    fn is_word(&self, c: Option<char>) -> bool {
        c.is_some_and(|c| {
            c.is_ascii_alphanumeric()
                || c == '_'
                || (self.prog.word_extra && (c == '\u{17F}' || c == '\u{212A}'))
        })
    }

    fn assert(&self, assertion: Assertion, pos: usize) -> bool {
        let multiline = self.prog.multiline;
        match assertion {
            Assertion::Start => {
                pos == 0
                    || (multiline && char_before(self.text, pos).is_some_and(is_line_terminator))
            }
            Assertion::End => {
                pos == self.text.len()
                    || (multiline && char_at(self.text, pos).is_some_and(is_line_terminator))
            }
            Assertion::WordBoundary => {
                self.is_word(char_before(self.text, pos)) != self.is_word(char_at(self.text, pos))
            }
            Assertion::NotWordBoundary => {
                self.is_word(char_before(self.text, pos)) == self.is_word(char_at(self.text, pos))
            }
        }
    }

    /// The position after the backreference `index` matched at `pos`, or `None`.
    fn backref(&self, index: usize, pos: usize, back: bool) -> Option<usize> {
        let span = self.prog.backrefs[index].iter().find_map(|group| {
            let (start, end) = (self.slots[2 * group], self.slots[2 * group + 1]);
            (start != UNSET && end != UNSET).then_some((start, end))
        });
        let Some((start, end)) = span else {
            return Some(pos);
        };
        let captured = &self.text[start..end];
        let text = self.text;
        if !self.prog.ignore_case {
            return if back {
                text[..pos]
                    .ends_with(captured)
                    .then(|| pos - captured.len())
            } else {
                text[pos..]
                    .starts_with(captured)
                    .then(|| pos + captured.len())
            };
        }
        let unicode = self.prog.unicode;
        let same = |a: char, b: char| canonicalize(a, unicode) == canonicalize(b, unicode);
        let mut at = pos;
        if back {
            for expected in captured.chars().rev() {
                let c = char_before(text, at)?;
                if !same(c, expected) {
                    return None;
                }
                at -= c.len_utf8();
            }
        } else {
            for expected in captured.chars() {
                let c = char_at(text, at)?;
                if !same(c, expected) {
                    return None;
                }
                at += c.len_utf8();
            }
        }
        Some(at)
    }

    /// Pops records down to `base` until a choice point resumes the machine: `Some((pc, pos))`,
    /// or `None` when the run that owns `base` has failed.
    fn backtrack(&mut self, base: usize) -> Result<Option<(usize, usize)>, Exhausted> {
        while self.stack.len() > base {
            self.tick()?;
            let Some(frame) = self.stack.pop() else {
                break;
            };
            match frame {
                Frame::Branch { pc, pos } => return Ok(Some((pc, pos))),
                Frame::Slot { slot, old } => self.slots[slot] = old,
                Frame::Counter { id, old } => self.counters[id] = old,
                Frame::IterStart { id, old } => self.iter_start[id] = old,
                Frame::StarGreedy {
                    pc,
                    pos,
                    limit,
                    back,
                } => {
                    let give_back = if back {
                        char_at(self.text, pos).map(|c| pos + c.len_utf8())
                    } else {
                        char_before(self.text, pos).map(|c| pos - c.len_utf8())
                    };
                    let Some(previous) = give_back else {
                        continue;
                    };
                    if previous != limit {
                        self.stack.push(Frame::StarGreedy {
                            pc,
                            pos: previous,
                            limit,
                            back,
                        });
                    }
                    return Ok(Some((pc, previous)));
                }
                Frame::StarLazy { pc, pos, count } => {
                    let Inst::Star {
                        unit, max, back, ..
                    } = self.prog.insts[pc]
                    else {
                        continue;
                    };
                    if max.is_some_and(|max| count >= max) {
                        continue;
                    }
                    if let Some(next) = self.step_unit(unit, pos, back) {
                        self.stack.push(Frame::StarLazy {
                            pc,
                            pos: next,
                            count: count + 1,
                        });
                        return Ok(Some((pc + 1, next)));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Runs from `pc` at `pos` until `Match` or `LookEnd` (`Some(end)`) or until every choice
    /// point above `base` has failed (`None`).
    fn run(
        &mut self,
        mut pc: usize,
        mut pos: usize,
        base: usize,
    ) -> Result<Option<usize>, Exhausted> {
        let prog = self.prog;
        loop {
            self.tick()?;
            let advanced = match prog.insts[pc] {
                Inst::Char(expected, back) => match self.step_unit(Unit::Char(expected), pos, back)
                {
                    Some(next) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    None => false,
                },
                Inst::Atom(index, back) => match self.step_unit(Unit::Atom(index), pos, back) {
                    Some(next) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    None => false,
                },
                Inst::Assert(assertion) => {
                    pc += 1;
                    self.assert(assertion, pos)
                }
                Inst::Split(first, second) => {
                    self.stack.push(Frame::Branch { pc: second, pos });
                    pc = first;
                    true
                }
                Inst::Jmp(target) => {
                    pc = target;
                    true
                }
                Inst::Save(slot) => {
                    self.set_slot(slot, pos);
                    pc += 1;
                    true
                }
                Inst::Clear(from, to) => {
                    for slot in from..to {
                        self.set_slot(slot, UNSET);
                    }
                    pc += 1;
                    true
                }
                Inst::BackRef(index, back) => match self.backref(index, pos, back) {
                    Some(next) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    None => false,
                },
                Inst::Look { negate, end } => {
                    let mark = self.stack.len();
                    let matched = self.run(pc + 1, pos, mark)?.is_some();
                    if matched {
                        if negate {
                            // Undo the body and fail.
                            while self.backtrack_undo(mark) {}
                            false
                        } else {
                            // Atomic: keep the body's undo records, drop its choice points.
                            self.drop_choices(mark);
                            pc = end + 1;
                            true
                        }
                    } else {
                        pc = end + 1;
                        negate
                    }
                }
                Inst::LookEnd | Inst::Match => return Ok(Some(pos)),
                Inst::LoopInit(id) => {
                    self.set_counter(id, 0);
                    pc += 1;
                    true
                }
                Inst::LoopTest {
                    id,
                    min,
                    max,
                    greedy,
                    exit,
                } => {
                    let count = self.counters[id];
                    if count < min {
                        pc += 1;
                    } else if max.is_some_and(|max| count >= max) {
                        pc = exit;
                    } else if greedy {
                        self.stack.push(Frame::Branch { pc: exit, pos });
                        pc += 1;
                    } else {
                        self.stack.push(Frame::Branch { pc: pc + 1, pos });
                        pc = exit;
                    }
                    true
                }
                Inst::LoopIter(id) => {
                    let old = self.iter_start[id];
                    self.stack.push(Frame::IterStart { id, old });
                    self.iter_start[id] = pos;
                    pc += 1;
                    true
                }
                Inst::LoopEnd { id, min, head } => {
                    let count = self.counters[id];
                    if count >= min && pos == self.iter_start[id] {
                        false
                    } else {
                        self.set_counter(id, count.saturating_add(1));
                        pc = head;
                        true
                    }
                }
                Inst::Star { .. } => match self.star(pc, pos)? {
                    Some(next) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    None => false,
                },
            };
            if advanced {
                continue;
            }
            match self.backtrack(base)? {
                Some((next_pc, next_pos)) => {
                    pc = next_pc;
                    pos = next_pos;
                }
                None => return Ok(None),
            }
        }
    }

    /// The `Star` instruction at `pc` entered at `pos`: takes the mandatory characters, then as
    /// many (greedy) or as few (lazy) more as the continuation needs. The position after them,
    /// or `None` when the mandatory ones are not there.
    fn star(&mut self, pc: usize, pos: usize) -> Result<Option<usize>, Exhausted> {
        let Inst::Star {
            unit,
            min,
            max,
            greedy,
            back,
        } = self.prog.insts[pc]
        else {
            return Ok(None);
        };
        let mut at = pos;
        for _ in 0..min {
            self.tick()?;
            match self.step_unit(unit, at, back) {
                Some(next) => at = next,
                None => return Ok(None),
            }
        }
        if greedy {
            let limit = at;
            let mut count = min;
            while max.is_none_or(|max| count < max) {
                self.tick()?;
                match self.step_unit(unit, at, back) {
                    Some(next) => {
                        at = next;
                        count += 1;
                    }
                    None => break,
                }
            }
            if at != limit {
                self.stack.push(Frame::StarGreedy {
                    pc: pc + 1,
                    pos: at,
                    limit,
                    back,
                });
            }
        } else {
            self.stack.push(Frame::StarLazy {
                pc,
                pos: at,
                count: min,
            });
        }
        Ok(Some(at))
    }

    /// Pops one record above `mark`, applying it if it is an undo record; false at `mark`.
    fn backtrack_undo(&mut self, mark: usize) -> bool {
        if self.stack.len() <= mark {
            return false;
        }
        match self.stack.pop() {
            Some(Frame::Slot { slot, old }) => self.slots[slot] = old,
            Some(Frame::Counter { id, old }) => self.counters[id] = old,
            Some(Frame::IterStart { id, old }) => self.iter_start[id] = old,
            Some(_) | None => {}
        }
        true
    }

    /// Removes the choice points above `mark`, keeping the undo records in order.
    fn drop_choices(&mut self, mark: usize) {
        let mut keep = mark;
        for index in mark..self.stack.len() {
            let frame = self.stack[index];
            if matches!(
                frame,
                Frame::Slot { .. } | Frame::Counter { .. } | Frame::IterStart { .. }
            ) {
                self.stack[keep] = frame;
                keep += 1;
            }
        }
        self.stack.truncate(keep);
    }
}

/// The capture spans of one match: index 0 is the whole match, `None` a group that did not take
/// part. Byte offsets into the searched text.
pub type Spans = Vec<Option<(usize, usize)>>;

impl Program {
    /// Number of capture groups, group 0 excluded.
    pub fn group_count(&self) -> usize {
        self.group_count
    }

    /// The budget of one search over `text`.
    pub fn step_budget(text: &str) -> u64 {
        let length = u64::try_from(text.len()).unwrap_or(u64::MAX);
        STEP_BUDGET_BASE.saturating_add(STEP_BUDGET_PER_BYTE.saturating_mul(length))
    }

    /// The first match at or after byte offset `start` (a character boundary not past the end),
    /// only at `start` itself when `sticky`. `RegexError::Engine` when the step budget runs out.
    pub fn exec(
        &self,
        text: &str,
        start: usize,
        sticky: bool,
    ) -> Result<Option<Spans>, RegexError> {
        let budget = Program::step_budget(text);
        let mut machine = Machine {
            prog: self,
            text,
            slots: vec![UNSET; 2 * (self.group_count + 1)],
            counters: vec![0; self.loop_count],
            iter_start: vec![0; self.loop_count],
            stack: Vec::new(),
            steps: budget,
        };
        let mut at = start;
        loop {
            if !sticky && let Some(first) = self.first {
                match text[at..].find(first) {
                    Some(offset) => at += offset,
                    None => return Ok(None),
                }
            }
            machine.slots.fill(UNSET);
            machine.stack.clear();
            match machine.run(0, at, 0) {
                Err(Exhausted) => {
                    return Err(RegexError::Engine {
                        message: format!("backtracking step budget of {budget} steps exhausted"),
                    });
                }
                Ok(Some(_)) => {
                    let spans = machine
                        .slots
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&[start, end]| {
                            (start != UNSET && end != UNSET).then_some((start, end))
                        })
                        .collect();
                    return Ok(Some(spans));
                }
                Ok(None) => {}
            }
            if sticky {
                return Ok(None);
            }
            match char_at(text, at) {
                Some(c) => at += c.len_utf8(),
                None => return Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pattern: &str, flags: &str, text: &str) -> Option<Vec<Option<String>>> {
        let flags = Flags::parse(flags).expect("test flags parse");
        let (program, _) = compile(pattern, &flags).expect("test pattern compiles");
        let spans = program
            .exec(text, 0, flags.sticky)
            .expect("within budget")?;
        Some(
            spans
                .into_iter()
                .map(|span| span.map(|(start, end)| text[start..end].to_owned()))
                .collect(),
        )
    }

    fn strings(items: &[Option<&str>]) -> Option<Vec<Option<String>>> {
        Some(items.iter().map(|item| item.map(str::to_owned)).collect())
    }

    #[test]
    fn repeat_resets_captures_and_stops_on_empty_iterations() {
        assert_eq!(run("(?:(a)|b)*", "", "ab"), strings(&[Some("ab"), None]));
        assert_eq!(run("(a*)*", "", "b"), strings(&[Some(""), None]));
        assert_eq!(run("(a*)+", "", "b"), strings(&[Some(""), Some("")]));
        assert_eq!(run("(?:a|())*?b", "", "b"), strings(&[Some("b"), None]));
    }

    #[test]
    fn lookbehind_matches_right_to_left() {
        assert_eq!(
            run("(?<=(\\d+)(\\d+))$", "", "1053"),
            strings(&[Some(""), Some("1"), Some("053")])
        );
        assert_eq!(
            run("(?<=\\1(a))b", "", "aab"),
            strings(&[Some("b"), Some("a")])
        );
    }

    #[test]
    fn folding_keeps_ascii_and_dotted_i_apart() {
        assert_eq!(fold('A'), 'a');
        assert_eq!(fold('\u{3A3}'), '\u{3C3}');
        assert_eq!(fold('\u{3C2}'), '\u{3C3}');
        assert_eq!(fold('\u{1E9E}'), '\u{DF}');
        assert_eq!(fold('\u{212A}'), 'k');
        assert_eq!(fold('\u{131}'), '\u{131}');
    }

    #[test]
    fn pathological_patterns_hit_the_budget() {
        let flags = Flags::default();
        let (program, _) = compile("(a*)*\\1b", &flags).expect("compiles");
        let text = "a".repeat(40);
        assert!(matches!(
            program.exec(&text, 0, false),
            Err(RegexError::Engine { .. })
        ));
    }
}

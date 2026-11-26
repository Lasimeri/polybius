//! Translation of JavaScript regular expression source into the dialect of the `regex` crate.
//!
//! No TypeScript file is ported here; this module replaces the engine behind `new RegExp(p, f)`.
//! The parser follows ECMAScript 2024 with Annex B (the web-compatibility grammar used without
//! the `u` flag) and writes the equivalent `regex` syntax. Where the two engines cannot agree
//! the function returns an error or the difference is listed below.
//!
//! # Supported
//!
//! Flags `d g i m s u y`; alternation, groups, non-capturing groups, named groups
//! (`(?<name>...)`, kept as plain numbered groups with a name table), greedy and lazy
//! quantifiers, `{n}` `{n,}` `{n,m}` (a `{` that does not start a valid quantifier is a literal
//! without `u`, as in Annex B); classes with ranges, `[^]` (anything) and `[]` (nothing);
//! `\d \D \w \W \s \S` with the JavaScript sets (`\d` and `\w` are ASCII only with or without `u`,
//! `\s` is the ECMAScript `WhiteSpace` and `LineTerminator` set including U+FEFF and excluding
//! U+0085); `\b \B` over the ASCII word set; `.` that excludes the four line terminators unless
//! the `s` flag is on; `^ $` with the `m` flag over `\n`, `\r` and `\r\n`;
//! `\t \n \v \f \r \0 \cX \xHH \uHHHH \u{H+}` (with `u`), surrogate pair escapes, legacy
//! octal escapes and identity escapes (without `u`), `\p{..}` and `\P{..}` (with `u`).
//!
//! # Errors
//!
//! Lookahead, lookbehind, backreferences (`\1`, `\k<name>`) and the `v` flag give
//! `RegexError::Unsupported`; the `regex` crate has no such constructs (`JsRegex::new` then
//! compiles the first three with [`crate::backtrack`]). Everything the ECMAScript grammar
//! rejects gives `RegexError::Syntax` with V8's message text.
//!
//! # Case-insensitive matching
//!
//! `i` follows ECMAScript `Canonicalize`. With `u` it is Unicode simple case folding, which is
//! the `regex` crate's `(?i)`. Without `u` a character canonicalizes to its uppercase when that
//! is one UTF-16 code unit, except that a non-ASCII character never canonicalizes to an ASCII
//! one (U+212A KELVIN SIGN does not match `k`, U+017F does not match `s`, U+0131 does not match
//! `i`), and astral characters only match themselves; the translator writes every literal and
//! class out as its equivalence class under that rule instead of using `(?i)`.
//!
//! # Known differences from JavaScript
//!
//! - The engine works on code points. Without the `u` flag JavaScript works on UTF-16 code
//!   units, so `.` matches half of an astral character and `/^.$/.test("\u{1F600}")` is false
//!   there; here it is true. A lone surrogate escape (`\uD800`) can never match a Rust string.
//! - `\b` and `\B` use the ASCII word set even with `iu`, where JavaScript also counts U+017F
//!   and U+212A as word characters.
//! - With `m`, `^` and `$` see `\n`, `\r` and `\r\n` as line breaks (CRLF is one break), not
//!   U+2028 and U+2029, and there is no empty line between the `\r` and the `\n` of a CRLF.
//! - Captures of an earlier iteration of a repeated group are not reset at the next iteration
//!   (`/(?:(a)|b)*/.exec("ab")` has group 1 undefined in JavaScript and "a" here), and a group
//!   that only matched empty in a `*` loop is reported as an empty match, not as undefined.
//! - A `\p{..}` property name is matched loosely (case, spaces and underscores are ignored).
//! - With `iu`, `\P{X}` folds the property and then negates it (the `regex` crate), where
//!   JavaScript negates and then folds: `/\P{Lu}/iu.test("A")` is true there and false here.
//!   Properties closed under case folding (`\P{L}`, `\P{Nd}`) and `[^\p{X}]` agree.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

pub use crate::js_regex::RegexError;

/// The ECMAScript `WhiteSpace` and `LineTerminator` code points as the body of a `regex` class.
const SPACE_CLASS: &str = "\\x{9}-\\x{D}\\x{20}\\x{A0}\\x{1680}\\x{2000}-\\x{200A}\\x{2028}\\x{2029}\
                           \\x{202F}\\x{205F}\\x{3000}\\x{FEFF}";

/// Matches nothing: a negated class that covers all of Unicode.
const NEVER: &str = "[^\\x{0}-\\x{10FFFF}]";

/// Matches any one code point.
const ANY: &str = "[\\x{0}-\\x{10FFFF}]";

/// `.` without the `s` flag.
const DOT: &str = "[^\\x{A}\\x{D}\\x{2028}\\x{2029}]";

/// Deepest group nesting the parser accepts before it reports an error instead of recursing.
const MAX_DEPTH: usize = 300;

/// The flags of a JavaScript regular expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    /// `d`: match indices (no effect on matching; accepted and reported by `flags()`).
    pub has_indices: bool,
    /// `g`: global.
    pub global: bool,
    /// `i`: ignore case.
    pub ignore_case: bool,
    /// `m`: multiline anchors.
    pub multiline: bool,
    /// `s`: `.` matches line terminators.
    pub dot_all: bool,
    /// `u`: Unicode mode (strict grammar, `\p`, `\u{..}`).
    pub unicode: bool,
    /// `y`: sticky.
    pub sticky: bool,
}

impl Flags {
    /// Parses a flag string such as `"gi"`. A repeated or unknown letter is
    /// `RegexError::InvalidFlags`; `v` (set notation) is `RegexError::Unsupported`.
    pub fn parse(flags: &str) -> Result<Flags, RegexError> {
        let mut parsed = Flags::default();
        for letter in flags.chars() {
            let slot = match letter {
                'd' => &mut parsed.has_indices,
                'g' => &mut parsed.global,
                'i' => &mut parsed.ignore_case,
                'm' => &mut parsed.multiline,
                's' => &mut parsed.dot_all,
                'u' => &mut parsed.unicode,
                'y' => &mut parsed.sticky,
                'v' => {
                    return Err(RegexError::Unsupported {
                        feature: "v flag (unicode sets)".to_owned(),
                    });
                }
                _ => {
                    return Err(RegexError::InvalidFlags {
                        flags: flags.to_owned(),
                    });
                }
            };
            if *slot {
                return Err(RegexError::InvalidFlags {
                    flags: flags.to_owned(),
                });
            }
            *slot = true;
        }
        Ok(parsed)
    }

    /// The flags in the canonical order of `RegExp.prototype.flags`: `dgimsuy`.
    pub fn canonical(&self) -> String {
        let mut out = String::with_capacity(7);
        for (on, letter) in [
            (self.has_indices, 'd'),
            (self.global, 'g'),
            (self.ignore_case, 'i'),
            (self.multiline, 'm'),
            (self.dot_all, 's'),
            (self.unicode, 'u'),
            (self.sticky, 'y'),
        ] {
            if on {
                out.push(letter);
            }
        }
        out
    }
}

/// The result of [`translate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    /// Source for `regex::Regex::new`.
    pub pattern: String,
    /// Number of capture groups, group 0 excluded.
    pub group_count: usize,
    /// `group_names[i]` is the name of capture group `i + 1`, if it has one.
    pub group_names: Vec<Option<String>>,
}

/// Why the parser stopped.
enum Fail {
    Syntax(&'static str),
    Unsupported(&'static str),
}

type Parsed<T> = Result<T, Fail>;

fn syntax<T>(message: &'static str) -> Parsed<T> {
    Err(Fail::Syntax(message))
}

/// What a term left in the output: whether a quantifier may follow it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Atom {
    Quantifiable,
    Assertion,
}

/// One member of a character class.
enum ClassAtom {
    /// A code point (possibly a surrogate, which can match nothing in a Rust string).
    Char(u32),
    /// A shorthand or property set already written as `regex` class syntax.
    Set(String),
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    unicode: bool,
    dot_all: bool,
    /// `i` without `u`: literals and classes are widened to their equivalence classes under the
    /// ECMAScript Canonicalize of non-Unicode mode (see [`canonicalize_non_unicode`]).
    fold_upper: bool,
    total_groups: usize,
    has_named_groups: bool,
    names: Vec<Option<String>>,
    out: String,
    depth: usize,
    /// Number of disjunctions opened so far (their ids).
    disjunction_count: usize,
    /// `(disjunction id, alternative index)` for every disjunction around the current position.
    alternative_path: Vec<(usize, usize)>,
    /// Each named group with the `alternative_path` it was opened at.
    group_paths: Vec<(String, Vec<(usize, usize)>)>,
}

/// Counts capture groups and finds out whether any is named, without parsing: a decimal escape
/// is a backreference only when its number does not exceed the group count, and `\k` means a
/// named reference only when the pattern has named groups.
pub(crate) fn prescan(chars: &[char]) -> (usize, bool) {
    let mut groups = 0usize;
    let mut named = false;
    let mut in_class = false;
    let mut index = 0usize;
    while index < chars.len() {
        match chars[index] {
            '\\' => index += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            '(' if !in_class => {
                if chars.get(index + 1) == Some(&'?') {
                    if chars.get(index + 2) == Some(&'<')
                        && !matches!(chars.get(index + 3), Some('=' | '!'))
                    {
                        groups += 1;
                        named = true;
                    }
                } else {
                    groups += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    (groups, named)
}

fn is_syntax_character(c: char) -> bool {
    matches!(
        c,
        '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
    )
}

fn push_hex(out: &mut String, code_point: u32) {
    // Writing to a String cannot fail.
    let _ = write!(out, "\\x{{{code_point:X}}}");
}

/// A literal code point outside a class, as a unit that a quantifier can follow.
fn push_literal(out: &mut String, code_point: u32) {
    match char::from_u32(code_point) {
        Some(c) if c.is_ascii_alphanumeric() || c == '_' => out.push(c),
        Some(_) => push_hex(out, code_point),
        // A lone surrogate: JavaScript strings can hold one, Rust strings cannot.
        None => out.push_str(NEVER),
    }
}

/// A code point range inside a class body, without the surrogates that no string can hold.
fn push_class_range(body: &mut String, low: u32, high: u32) {
    let mut emit = |from: u32, to: u32| {
        push_hex(body, from);
        if to > from {
            body.push('-');
            push_hex(body, to);
        }
    };
    if high < 0xD800 || low > 0xDFFF {
        emit(low, high);
        return;
    }
    if low < 0xD800 {
        emit(low, 0xD7FF);
    }
    if high > 0xDFFF {
        emit(0xE000, high);
    }
}

pub(crate) fn is_group_name_start(c: char) -> bool {
    c == '$' || c == '_' || c.is_alphabetic()
}

pub(crate) fn is_group_name_part(c: char) -> bool {
    c == '$' || c == '_' || c == '\u{200C}' || c == '\u{200D}' || c.is_alphanumeric()
}

/// ECMAScript `Canonicalize` without the `u` flag: the uppercase of the character when it is a
/// single UTF-16 code unit, except that a non-ASCII character never canonicalizes to an ASCII
/// one (so U+212A and U+017F keep themselves). An astral character is two code units to
/// JavaScript, and a surrogate has no case, so it canonicalizes to itself.
pub(crate) fn canonicalize_non_unicode(c: char) -> char {
    if u32::from(c) > 0xFFFF {
        return c;
    }
    let mut upper = c.to_uppercase();
    let (Some(single), None) = (upper.next(), upper.next()) else {
        return c;
    };
    if u32::from(single) > 0xFFFF || (!c.is_ascii() && single.is_ascii()) {
        return c;
    }
    single
}

/// The equivalence classes of [`canonicalize_non_unicode`] that have more than one member.
struct FoldTable {
    classes: Vec<Vec<u32>>,
    class_of: HashMap<u32, usize>,
}

fn fold_table() -> &'static FoldTable {
    static TABLE: OnceLock<FoldTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut by_canonical: HashMap<char, Vec<u32>> = HashMap::new();
        for c in (0u32..=0xFFFF).filter_map(char::from_u32) {
            by_canonical
                .entry(canonicalize_non_unicode(c))
                .or_default()
                .push(u32::from(c));
        }
        let mut classes: Vec<Vec<u32>> = by_canonical
            .into_values()
            .filter(|members| members.len() > 1)
            .collect();
        classes.sort_unstable();
        let mut class_of = HashMap::new();
        for (index, members) in classes.iter().enumerate() {
            for member in members {
                class_of.insert(*member, index);
            }
        }
        FoldTable { classes, class_of }
    })
}

/// Adds to a class body every character that canonicalizes like one of its members (the class
/// semantics of `i` without `u`: a character matches when some member has its canonical form).
fn widen_class_body(body: &mut String) {
    let Ok(class) = regex::Regex::new(&format!("\\A[{body}]\\z")) else {
        return;
    };
    let mut buffer = [0u8; 4];
    let mut added = String::new();
    for members in &fold_table().classes {
        let hits: Vec<bool> = members
            .iter()
            .map(|member| {
                char::from_u32(*member).is_some_and(|c| class.is_match(c.encode_utf8(&mut buffer)))
            })
            .collect();
        if hits.iter().any(|hit| *hit) && !hits.iter().all(|hit| *hit) {
            for (member, hit) in members.iter().zip(&hits) {
                if !hit {
                    push_class_range(&mut added, *member, *member);
                }
            }
        }
    }
    body.push_str(&added);
}

impl Parser {
    /// A literal code point outside a class; under `i` without `u`, the class of every
    /// character with the same canonical form.
    fn literal(&mut self, code_point: u32) {
        if self.fold_upper
            && let Some(index) = fold_table().class_of.get(&code_point)
        {
            self.out.push('[');
            for member in &fold_table().classes[*index] {
                push_class_range(&mut self.out, *member, *member);
            }
            self.out.push(']');
            return;
        }
        push_literal(&mut self.out, code_point);
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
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

    fn parse_disjunction(&mut self) -> Parsed<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return syntax("Regular expression too large");
        }
        let disjunction = self.disjunction_count;
        self.disjunction_count += 1;
        let mut alternative = 0usize;
        loop {
            self.alternative_path.push((disjunction, alternative));
            self.parse_alternative()?;
            self.alternative_path.pop();
            if self.eat('|') {
                self.out.push('|');
                alternative += 1;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(())
    }

    /// True when a group name already used may be used again at the current position: every
    /// earlier group of that name sits in a different alternative of some disjunction than the
    /// new one, so the two can never both take part in a match (ES2025 duplicate named groups).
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

    fn parse_alternative(&mut self) -> Parsed<()> {
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            self.parse_term()?;
        }
        Ok(())
    }

    fn parse_term(&mut self) -> Parsed<()> {
        let Some(c) = self.next() else {
            return Ok(());
        };
        let atom = match c {
            '^' => {
                self.out.push('^');
                Atom::Assertion
            }
            '$' => {
                self.out.push('$');
                Atom::Assertion
            }
            '(' => self.parse_group()?,
            '.' => {
                self.out.push_str(if self.dot_all { "(?s:.)" } else { DOT });
                Atom::Quantifiable
            }
            '[' => {
                self.parse_class()?;
                Atom::Quantifiable
            }
            '\\' => self.parse_atom_escape()?,
            '*' | '+' | '?' => return syntax("Nothing to repeat"),
            '{' => {
                if self.braced_quantifier_at(self.pos - 1).is_some() {
                    return syntax("Nothing to repeat");
                }
                if self.unicode {
                    return syntax("Incomplete quantifier");
                }
                self.literal(u32::from('{'));
                Atom::Quantifiable
            }
            '}' | ']' => {
                if self.unicode {
                    return syntax("Lone quantifier brackets");
                }
                self.literal(u32::from(c));
                Atom::Quantifiable
            }
            other => {
                self.literal(u32::from(other));
                Atom::Quantifiable
            }
        };
        match atom {
            Atom::Quantifiable => self.parse_quantifier(),
            Atom::Assertion if self.at_quantifier() => syntax("Nothing to repeat"),
            Atom::Assertion => Ok(()),
        }
    }

    /// `{n}`, `{n,}` or `{n,m}` starting at `at`: `(min, max, end position)`, `max` being
    /// `None` for the open form.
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

    fn at_quantifier(&self) -> bool {
        match self.peek() {
            Some('*' | '+' | '?') => true,
            Some('{') => self.braced_quantifier_at(self.pos).is_some(),
            _ => false,
        }
    }

    fn parse_quantifier(&mut self) -> Parsed<()> {
        match self.peek() {
            Some(symbol @ ('*' | '+' | '?')) => {
                self.pos += 1;
                self.out.push(symbol);
            }
            Some('{') => {
                let Some((min, max, end)) = self.braced_quantifier_at(self.pos) else {
                    return Ok(());
                };
                if max.is_some_and(|max| min > max) {
                    return syntax("numbers out of order in {} quantifier");
                }
                let clamp = |n: u64| n.min(u64::from(u32::MAX));
                let _ = match max {
                    Some(max) => write!(self.out, "{{{},{}}}", clamp(min), clamp(max)),
                    None => write!(self.out, "{{{},}}", clamp(min)),
                };
                self.pos = end;
            }
            _ => return Ok(()),
        }
        if self.eat('?') {
            self.out.push('?');
        }
        if self.at_quantifier() {
            return syntax("Nothing to repeat");
        }
        Ok(())
    }

    fn parse_group(&mut self) -> Parsed<Atom> {
        if self.eat('?') {
            match self.next() {
                Some(':') => {
                    self.out.push_str("(?:");
                }
                Some('=' | '!') => return Err(Fail::Unsupported("lookahead")),
                Some('<') => {
                    if matches!(self.peek(), Some('=' | '!')) {
                        return Err(Fail::Unsupported("lookbehind"));
                    }
                    let name = self.parse_group_name()?;
                    if !self.name_is_available(&name) {
                        return syntax("Duplicate capture group name");
                    }
                    self.group_paths
                        .push((name.clone(), self.alternative_path.clone()));
                    self.names.push(Some(name));
                    self.out.push('(');
                }
                _ => return syntax("Invalid group"),
            }
        } else {
            self.names.push(None);
            self.out.push('(');
        }
        self.parse_disjunction()?;
        if !self.eat(')') {
            return syntax("Unterminated group");
        }
        self.out.push(')');
        Ok(Atom::Quantifiable)
    }

    /// The name of a `(?<name>` group, with the closing `>` consumed.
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

    fn parse_atom_escape(&mut self) -> Parsed<Atom> {
        let Some(c) = self.next() else {
            return syntax("\\ at end of pattern");
        };
        match c {
            'd' => self.out.push_str("[0-9]"),
            'D' => self.out.push_str("[^0-9]"),
            'w' => self.out.push_str("[0-9A-Za-z_]"),
            'W' => self.out.push_str("[^0-9A-Za-z_]"),
            's' => {
                self.out.push('[');
                self.out.push_str(SPACE_CLASS);
                self.out.push(']');
            }
            'S' => {
                self.out.push_str("[^");
                self.out.push_str(SPACE_CLASS);
                self.out.push(']');
            }
            'b' => {
                self.out.push_str("(?-u:\\b)");
                return Ok(Atom::Assertion);
            }
            'B' => {
                self.out.push_str("(?-u:\\B)");
                return Ok(Atom::Assertion);
            }
            '1'..='9' => self.decimal_escape(c)?,
            'p' | 'P' if self.unicode => {
                let set = self.parse_property(c == 'P')?;
                self.out.push_str(&set);
            }
            'k' if self.unicode || self.has_named_groups => {
                // `\k<name>`: a backreference when well formed, an error otherwise (V8: a
                // missing `<` is an invalid reference, a bad name after it an invalid name).
                if !self.eat('<') {
                    return syntax("Invalid named reference");
                }
                self.parse_group_name()?;
                return Err(Fail::Unsupported("backreference"));
            }
            _ => {
                let code_point = self.char_escape(c, false)?;
                self.literal(code_point);
            }
        }
        Ok(Atom::Quantifiable)
    }

    /// `\1`..`\9...` outside a class: a backreference when the number is at most the group
    /// count, otherwise (without `u`) a legacy octal escape or the digit itself.
    fn decimal_escape(&mut self, first: char) -> Parsed<()> {
        let mut value = u64::from(first.to_digit(10).unwrap_or(0));
        let mut end = self.pos;
        while let Some(digit) = self.chars.get(end).and_then(|c| c.to_digit(10)) {
            value = value.saturating_mul(10).saturating_add(u64::from(digit));
            end += 1;
        }
        if usize::try_from(value).is_ok_and(|n| n <= self.total_groups) {
            return Err(Fail::Unsupported("backreference"));
        }
        if self.unicode {
            return syntax("Invalid escape");
        }
        let digit = first.to_digit(10).unwrap_or(0);
        if digit >= 8 {
            self.literal(u32::from(first));
        } else {
            let code_point = self.read_octal(digit);
            self.literal(code_point);
        }
        Ok(())
    }

    /// The rest of a legacy octal escape whose first digit `first` is already consumed.
    fn read_octal(&mut self, first: u32) -> u32 {
        let mut value = first;
        for _ in 0..2 {
            match self.peek().and_then(|c| c.to_digit(8)) {
                Some(digit) if value * 8 + digit <= 255 => {
                    value = value * 8 + digit;
                    self.pos += 1;
                }
                _ => break,
            }
        }
        value
    }

    /// The hexadecimal number spelled by the `count` characters at `at`, if they all are digits.
    fn hex_at(&self, at: usize, count: usize) -> Option<u32> {
        let mut value = 0u32;
        for offset in 0..count {
            value = value * 16 + self.chars.get(at + offset)?.to_digit(16)?;
        }
        Some(value)
    }

    /// The hexadecimal number spelled by the next `count` characters, without consuming them.
    fn peek_hex(&self, count: usize) -> Option<u32> {
        self.hex_at(self.pos, count)
    }

    /// The code point of the character escape whose letter `c` was just consumed (the letter
    /// escapes, `\0`, octal, `\c`, `\x`, `\u` and the identity escapes).
    fn char_escape(&mut self, c: char, in_class: bool) -> Parsed<u32> {
        Ok(match c {
            'f' => 0x0C,
            'n' => 0x0A,
            'r' => 0x0D,
            't' => 0x09,
            'v' => 0x0B,
            '0' => {
                if self.peek().is_some_and(|next| next.is_ascii_digit()) {
                    if self.unicode {
                        return syntax("Invalid decimal escape");
                    }
                    self.read_octal(0)
                } else {
                    0
                }
            }
            '1'..='7' if in_class => {
                if self.unicode {
                    return syntax("Invalid class escape");
                }
                self.read_octal(c.to_digit(8).unwrap_or(0))
            }
            '8' | '9' if in_class && self.unicode => return syntax("Invalid class escape"),
            'c' => match self.peek() {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    self.pos += 1;
                    u32::from(letter) % 32
                }
                Some(other)
                    if in_class && !self.unicode && (other.is_ascii_digit() || other == '_') =>
                {
                    self.pos += 1;
                    u32::from(other) % 32
                }
                _ if self.unicode => return syntax("Invalid unicode escape"),
                // Annex B: a `\c` that is not a control escape is a backslash and a `c`.
                _ => {
                    self.pos -= 1;
                    u32::from('\\')
                }
            },
            'x' => match self.peek_hex(2) {
                Some(value) => {
                    self.pos += 2;
                    value
                }
                None if self.unicode => return syntax("Invalid escape"),
                None => u32::from('x'),
            },
            'u' => self.unicode_escape()?,
            other if self.unicode => {
                if is_syntax_character(other) || other == '/' || (in_class && other == '-') {
                    u32::from(other)
                } else {
                    return syntax("Invalid escape");
                }
            }
            other => u32::from(other),
        })
    }

    /// The rest of `\u` (the `u` consumed): `XXXX`, a surrogate pair `XXXX\uXXXX` joined into
    /// one code point, or with the `u` flag `{X...}`.
    fn unicode_escape(&mut self) -> Parsed<u32> {
        if self.unicode && self.peek() == Some('{') {
            let mut end = self.pos + 1;
            let mut value = 0u32;
            let mut count = 0usize;
            while let Some(digit) = self.chars.get(end).and_then(|c| c.to_digit(16)) {
                value = value.saturating_mul(16).saturating_add(digit);
                if value > 0x10FFFF {
                    return syntax("Invalid Unicode escape");
                }
                end += 1;
                count += 1;
            }
            if count == 0 || self.chars.get(end) != Some(&'}') {
                return syntax("Invalid Unicode escape");
            }
            self.pos = end + 1;
            return Ok(value);
        }
        let Some(unit) = self.peek_hex(4) else {
            return if self.unicode {
                syntax("Invalid Unicode escape")
            } else {
                Ok(u32::from('u'))
            };
        };
        self.pos += 4;
        if (0xD800..0xDC00).contains(&unit)
            && self.peek() == Some('\\')
            && self.peek_at(1) == Some('u')
            && let Some(low) = self.hex_at(self.pos + 2, 4)
            && (0xDC00..0xE000).contains(&low)
        {
            self.pos += 6;
            return Ok(0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00));
        }
        Ok(unit)
    }

    /// `{Name}` or `{Name=Value}` after `\p` or `\P`, as `regex` class syntax.
    fn parse_property(&mut self, negated: bool) -> Parsed<String> {
        if !self.eat('{') {
            return syntax("Invalid property name");
        }
        let mut name = String::new();
        loop {
            match self.next() {
                Some('}') => break,
                Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '=' => name.push(c),
                _ => return syntax("Invalid property name"),
            }
        }
        let escape = format!("\\{}{{{}}}", if negated { 'P' } else { 'p' }, name);
        if name.is_empty() || regex::Regex::new(&escape).is_err() {
            return syntax("Invalid property name");
        }
        Ok(escape)
    }

    fn parse_class(&mut self) -> Parsed<()> {
        let negated = self.eat('^');
        let mut body = String::new();
        loop {
            let Some(c) = self.next() else {
                return syntax("Unterminated character class");
            };
            if c == ']' {
                break;
            }
            let first = self.class_atom(c)?;
            let is_range =
                self.peek() == Some('-') && self.peek_at(1).is_some_and(|next| next != ']');
            if !is_range {
                Self::push_class_atom(&mut body, &first);
                continue;
            }
            self.pos += 1;
            let Some(second_start) = self.next() else {
                return syntax("Unterminated character class");
            };
            let second = self.class_atom(second_start)?;
            match (&first, &second) {
                (ClassAtom::Char(low), ClassAtom::Char(high)) => {
                    if low > high {
                        return syntax("Range out of order in character class");
                    }
                    push_class_range(&mut body, *low, *high);
                }
                _ if self.unicode => return syntax("Invalid character class"),
                _ => {
                    Self::push_class_atom(&mut body, &first);
                    push_class_range(&mut body, u32::from('-'), u32::from('-'));
                    Self::push_class_atom(&mut body, &second);
                }
            }
        }
        if self.fold_upper && !body.is_empty() {
            widen_class_body(&mut body);
        }
        if body.is_empty() {
            self.out.push_str(if negated { ANY } else { NEVER });
        } else {
            self.out.push('[');
            if negated {
                self.out.push('^');
            }
            self.out.push_str(&body);
            self.out.push(']');
        }
        Ok(())
    }

    fn push_class_atom(body: &mut String, atom: &ClassAtom) {
        match atom {
            ClassAtom::Char(code_point) => push_class_range(body, *code_point, *code_point),
            ClassAtom::Set(text) => body.push_str(text),
        }
    }

    /// One class member whose first character `c` was just consumed.
    fn class_atom(&mut self, c: char) -> Parsed<ClassAtom> {
        if c != '\\' {
            return Ok(ClassAtom::Char(u32::from(c)));
        }
        let Some(escaped) = self.next() else {
            return syntax("\\ at end of pattern");
        };
        Ok(match escaped {
            'd' => ClassAtom::Set("0-9".to_owned()),
            'D' => ClassAtom::Set("[^0-9]".to_owned()),
            'w' => ClassAtom::Set("0-9A-Za-z_".to_owned()),
            'W' => ClassAtom::Set("[^0-9A-Za-z_]".to_owned()),
            's' => ClassAtom::Set(SPACE_CLASS.to_owned()),
            'S' => ClassAtom::Set(format!("[^{SPACE_CLASS}]")),
            'b' => ClassAtom::Char(0x08),
            'B' if self.unicode => return syntax("Invalid escape"),
            'B' => ClassAtom::Char(u32::from('B')),
            'p' | 'P' if self.unicode => ClassAtom::Set(self.parse_property(escaped == 'P')?),
            other => ClassAtom::Char(self.char_escape(other, true)?),
        })
    }
}

/// Translates JavaScript pattern text and flags into `regex` syntax.
pub fn translate(source: &str, flags: &Flags) -> Result<Translation, RegexError> {
    let chars: Vec<char> = source.chars().collect();
    let (total_groups, has_named_groups) = prescan(&chars);
    let mut parser = Parser {
        chars,
        pos: 0,
        unicode: flags.unicode,
        dot_all: flags.dot_all,
        fold_upper: flags.ignore_case && !flags.unicode,
        total_groups,
        has_named_groups,
        names: Vec::new(),
        out: String::new(),
        depth: 0,
        disjunction_count: 0,
        alternative_path: Vec::new(),
        group_paths: Vec::new(),
    };
    let mut result = parser.parse_disjunction();
    if result.is_ok() && parser.pos < parser.chars.len() {
        result = syntax("Unmatched ')'");
    }
    match result {
        Err(Fail::Syntax(message)) => {
            return Err(RegexError::Syntax {
                pattern: source.to_owned(),
                flags: flags.canonical(),
                message: message.to_owned(),
            });
        }
        Err(Fail::Unsupported(feature)) => {
            return Err(RegexError::Unsupported {
                feature: feature.to_owned(),
            });
        }
        Ok(()) => {}
    }
    let mut pattern = String::with_capacity(parser.out.len() + 8);
    let mut inline = String::new();
    // With `u` the `regex` crate's simple case folding is the ECMAScript rule; without `u` the
    // literals and classes were already widened to their Canonicalize equivalence classes.
    if flags.ignore_case && flags.unicode {
        inline.push('i');
    }
    if flags.multiline {
        inline.push_str("mR");
    }
    if !inline.is_empty() {
        pattern.push_str("(?");
        pattern.push_str(&inline);
        pattern.push(')');
    }
    if parser.out.is_empty() {
        pattern.push_str("(?:)");
    } else {
        pattern.push_str(&parser.out);
    }
    Ok(Translation {
        pattern,
        group_count: parser.names.len(),
        group_names: parser.names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(text: &str) -> Flags {
        Flags::parse(text).unwrap_or_default()
    }

    fn translated(pattern: &str, flag_text: &str) -> Result<Translation, RegexError> {
        translate(pattern, &flags(flag_text))
    }

    fn message(pattern: &str, flag_text: &str) -> String {
        match translated(pattern, flag_text) {
            Err(RegexError::Syntax { message, .. }) => message,
            Err(other) => format!("other error: {other}"),
            Ok(done) => format!("translated to {}", done.pattern),
        }
    }

    fn unsupported(pattern: &str, flag_text: &str) -> String {
        match translated(pattern, flag_text) {
            Err(RegexError::Unsupported { feature }) => feature,
            Err(other) => format!("other error: {other}"),
            Ok(done) => format!("translated to {}", done.pattern),
        }
    }

    #[test]
    fn flags_parse_and_print_canonically() {
        assert_eq!(flags("").canonical(), "");
        assert_eq!(flags("yg").canonical(), "gy");
        assert_eq!(flags("mi").canonical(), "im");
        assert_eq!(flags("suimgy").canonical(), "gimsuy");
        assert_eq!(flags("dgimsuy").canonical(), "dgimsuy");
        assert!(matches!(
            Flags::parse("gg"),
            Err(RegexError::InvalidFlags { .. })
        ));
        assert!(matches!(
            Flags::parse("x"),
            Err(RegexError::InvalidFlags { .. })
        ));
        assert!(matches!(
            Flags::parse("G"),
            Err(RegexError::InvalidFlags { .. })
        ));
        assert!(matches!(
            Flags::parse("v"),
            Err(RegexError::Unsupported { .. })
        ));
        let parsed = flags("gimsuy");
        assert!(parsed.global && parsed.ignore_case && parsed.multiline);
        assert!(parsed.dot_all && parsed.unicode && parsed.sticky && !parsed.has_indices);
    }

    #[test]
    fn unsupported_features_name_the_feature() {
        assert_eq!(unsupported("(?=a)", ""), "lookahead");
        assert_eq!(unsupported("a(?!b)", ""), "lookahead");
        assert_eq!(unsupported("(?<=a)b", ""), "lookbehind");
        assert_eq!(unsupported("(?<!a)b", ""), "lookbehind");
        assert_eq!(unsupported("(a)\\1", ""), "backreference");
        assert_eq!(unsupported("(?<n>a)\\k<n>", ""), "backreference");
        assert_eq!(unsupported("\\k<n>(?<n>a)", ""), "backreference");
        assert_eq!(unsupported("(a)(b)\\2", ""), "backreference");
        assert_eq!(unsupported("(a)\\1", "u"), "backreference");
        match Flags::parse("v") {
            Err(RegexError::Unsupported { feature }) => assert!(feature.contains("v flag")),
            other => panic!("expected Unsupported for the v flag, got {other:?}"),
        }
    }

    #[test]
    fn syntax_errors_use_v8_messages() {
        let vectors: &[(&str, &str, &str)] = &[
            ("(", "", "Unterminated group"),
            ("(?:", "", "Unterminated group"),
            (")", "", "Unmatched ')'"),
            ("a)", "", "Unmatched ')'"),
            ("[", "", "Unterminated character class"),
            ("[", "u", "Unterminated character class"),
            ("a**", "", "Nothing to repeat"),
            ("*a", "", "Nothing to repeat"),
            ("+", "", "Nothing to repeat"),
            ("?", "", "Nothing to repeat"),
            ("{1}", "", "Nothing to repeat"),
            ("x{1}{2}", "", "Nothing to repeat"),
            ("a|*", "", "Nothing to repeat"),
            ("^*", "", "Nothing to repeat"),
            ("$+", "", "Nothing to repeat"),
            ("\\b+", "", "Nothing to repeat"),
            ("\\B*", "", "Nothing to repeat"),
            ("a++", "", "Nothing to repeat"),
            ("a+?+", "", "Nothing to repeat"),
            ("a{2,1}", "", "numbers out of order in {} quantifier"),
            ("\\", "", "\\ at end of pattern"),
            ("[\\", "", "\\ at end of pattern"),
            ("(?<n>a)(?<n>b)", "", "Duplicate capture group name"),
            ("(?<1a>x)", "", "Invalid capture group name"),
            ("(?<a", "", "Invalid capture group name"),
            ("(?<>a)", "", "Invalid capture group name"),
            ("[b-a]", "", "Range out of order in character class"),
            ("[a--]", "", "Range out of order in character class"),
            (
                "[\\u{1F600}-\\u{1F5FF}]",
                "u",
                "Range out of order in character class",
            ),
            ("\\u{110000}", "u", "Invalid Unicode escape"),
            ("\\u{}", "u", "Invalid Unicode escape"),
            ("\\u12", "u", "Invalid Unicode escape"),
            ("\\p{Foo}", "u", "Invalid property name"),
            ("\\p", "u", "Invalid property name"),
            ("\\p{L", "u", "Invalid property name"),
            ("(?", "", "Invalid group"),
            ("(?i)a", "", "Invalid group"),
            ("(?P<n>a)", "", "Invalid group"),
            ("\\-", "u", "Invalid escape"),
            ("\\a", "u", "Invalid escape"),
            ("\\x4", "u", "Invalid escape"),
            ("\\c", "u", "Invalid unicode escape"),
            ("\\00", "u", "Invalid decimal escape"),
            ("a{", "u", "Incomplete quantifier"),
            ("a{,3}", "u", "Incomplete quantifier"),
            ("}", "u", "Lone quantifier brackets"),
            ("]", "u", "Lone quantifier brackets"),
            ("[\\d-\\w]", "u", "Invalid character class"),
            ("[\\d-x]", "u", "Invalid character class"),
            ("(?<n>a)\\k", "", "Invalid named reference"),
            ("\\k", "u", "Invalid named reference"),
            ("\\1", "u", "Invalid escape"),
            ("[\\1]", "u", "Invalid class escape"),
            ("[\\B]", "u", "Invalid escape"),
        ];
        for (pattern, flag_text, expected) in vectors {
            assert_eq!(
                &message(pattern, flag_text),
                expected,
                "/{pattern}/{flag_text}"
            );
        }
    }

    #[test]
    fn syntax_error_carries_pattern_and_flags() {
        match translated("a**", "gi") {
            Err(RegexError::Syntax {
                pattern,
                flags,
                message,
            }) => {
                assert_eq!(pattern, "a**");
                assert_eq!(flags, "gi");
                assert_eq!(message, "Nothing to repeat");
            }
            other => panic!("expected a syntax error, got {other:?}"),
        }
    }

    #[test]
    fn pattern_text_that_is_valid_without_u_is_accepted() {
        for pattern in [
            "a{",
            "a{,3}",
            "x{1",
            "{",
            "}",
            "]",
            "\\-",
            "\\a",
            "\\_",
            "\\/",
            "\\k",
            "\\k<n>",
            "\\p{L}",
            "\\u{1F600}",
            "[\\d-x]",
            "[a-\\d]",
            "[\\w-a]",
            "[a-]",
            "[-a]",
            "[\\b]",
            "[]",
            "[^]",
            "\\x4",
            "\\xg1",
            "\\u12",
            "\\c",
            "\\c1",
            "\\1",
            "\\8",
            "\\9",
            "\\08",
            "\\400",
            "\\377",
            "(?<a>.)\\2",
            "\\P",
            "(?:)",
            "a|",
            "|a",
            "()",
            "\\00",
        ] {
            assert!(
                translated(pattern, "").is_ok(),
                "/{pattern}/ should translate: {}",
                message(pattern, "")
            );
        }
    }

    #[test]
    fn group_names_and_counts() {
        let done = translated("(a)(?<year>\\d{4})-(?:x)(?<m>\\d\\d)(b)", "")
            .map(|t| (t.group_count, t.group_names));
        let expected = (
            4,
            vec![None, Some("year".to_owned()), Some("m".to_owned()), None],
        );
        assert_eq!(done.ok(), Some(expected));
        let named = translated("(?<$a_1>x)(?<\u{e9}t\u{e9}>y)", "")
            .map(|t| t.group_names)
            .unwrap_or_default();
        assert_eq!(
            named,
            vec![Some("$a_1".to_owned()), Some("\u{e9}t\u{e9}".to_owned())]
        );
        // A parenthesis inside a class or after a backslash is not a group.
        assert_eq!(
            translated("[(]\\(", "").map(|t| t.group_count).ok(),
            Some(0)
        );
    }

    #[test]
    fn translation_shapes() {
        let vectors: &[(&str, &str, &str)] = &[
            ("", "", "(?:)"),
            ("abc", "", "abc"),
            ("a.b", "", "a[^\\x{A}\\x{D}\\x{2028}\\x{2029}]b"),
            ("a.b", "s", "a(?s:.)b"),
            ("^a$", "", "^a$"),
            ("^a$", "m", "(?mR)^a$"),
            ("a", "i", "[\\x{41}\\x{61}]"),
            ("a", "iu", "(?i)a"),
            ("a", "im", "(?mR)[\\x{41}\\x{61}]"),
            ("[k-l]", "i", "[\\x{6B}-\\x{6C}\\x{4B}\\x{4C}]"),
            ("\\bx\\B", "", "(?-u:\\b)x(?-u:\\B)"),
            ("\\d\\D", "", "[0-9][^0-9]"),
            ("\\w\\W", "", "[0-9A-Za-z_][^0-9A-Za-z_]"),
            ("a{2,3}?", "", "a{2,3}?"),
            ("a{3}", "", "a{3,3}"),
            ("a{3,}", "", "a{3,}"),
            ("a+?", "", "a+?"),
            ("a-b", "", "a\\x{2D}b"),
            ("\\.", "", "\\x{2E}"),
            ("\\u00e9", "", "\\x{E9}"),
            ("\\u{1F600}", "u", "\\x{1F600}"),
            ("\\ud83d\\ude00", "", "\\x{1F600}"),
            ("\\ud83d", "", "[^\\x{0}-\\x{10FFFF}]"),
            ("[]", "", "[^\\x{0}-\\x{10FFFF}]"),
            ("[^]", "", "[\\x{0}-\\x{10FFFF}]"),
            ("[a-c]", "", "[\\x{61}-\\x{63}]"),
            ("[^a-c\\d]", "", "[^\\x{61}-\\x{63}0-9]"),
            ("[\\W]", "", "[[^0-9A-Za-z_]]"),
            (
                "[&&~~||]",
                "",
                "[\\x{26}\\x{26}\\x{7E}\\x{7E}\\x{7C}\\x{7C}]",
            ),
            ("[\\ud800-\\udfff]", "", "[^\\x{0}-\\x{10FFFF}]"),
            ("[\\ud7ff-\\ue000]", "", "[\\x{D7FF}\\x{E000}]"),
            ("(?<n>a)", "", "(a)"),
            ("\\p{Lu}", "u", "\\p{Lu}"),
            ("[\\p{L}\\d]", "u", "[\\p{L}0-9]"),
            ("\\012", "", "\\x{A}"),
            ("\\0", "", "\\x{0}"),
            ("\\cJ", "", "\\x{A}"),
            ("\\c", "", "\\x{5C}c"),
        ];
        for (pattern, flag_text, expected) in vectors {
            let got = translated(pattern, flag_text)
                .map(|t| t.pattern)
                .unwrap_or_else(|e| e.to_string());
            assert_eq!(&got, expected, "/{pattern}/{flag_text}");
        }
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_stack_overflow() {
        let deep = format!("{}a{}", "(".repeat(5000), ")".repeat(5000));
        assert_eq!(message(&deep, ""), "Regular expression too large");
    }
}

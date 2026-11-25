//! YAML: the port's replacement for the npm package `yaml` (2.9.0) as ZCodium uses it: `parse`,
//! `stringify` (also with `{ lineWidth: 0 }`), `parseDocument` with `get`, `set`, `delete` and
//! `toString` (the memory front matter stamping), and the front matter split that the callers
//! each spell as a regular expression.
//!
//! Architecture follows the library: text becomes a tree of [`Node`]s that keep scalar style,
//! comments and blank-line markers; [`Document::to_value`] projects the tree to a
//! `serde_json::Value` with the YAML 1.2 core schema; the stringifier works on the same tree, so
//! a document edited in place prints with its comments and styles, and a plain `Value` prints
//! with the library's default styles, quoting rules and 80 column folding.
//!
//! Differences from `yaml` 2.9.0:
//! - Not ported: `%TAG` handle expansion, custom schemas and tags, the YAML 1.1 schema, `merge`
//!   keys, the `!!binary`, `!!set`, `!!omap`, `!!pairs` and `!!timestamp` tags (they resolve
//!   like an unknown tag: the value keeps its plain type), `keepSourceTokens`, `parseAllDocuments`
//!   (a second document is the `MULTIPLE_DOCS` error, as in `parse`), `visit`, `Scalar.range`.
//! - Numbers follow JavaScript: every number is an `f64` first, and an integral value that is
//!   exactly representable becomes an integer `Value`. `.nan` and `.inf` have no `Value` and
//!   become `null`.
//! - Mapping keys that are not strings are turned into strings the way `yaml` turns them into
//!   JavaScript object keys (`1` is `"1"`, `~` is `""`, a flow collection is its flow text).
//! - Error positions count UTF-16 units like the library. Only the first error of a document is
//!   reproduced faithfully for the common failures; a document with several faults can name a
//!   different first fault than the library.

use std::collections::HashMap;
use std::fmt;

use serde_json::{Map, Number, Value};

// ---------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------

/// A YAML error or warning, shaped like the library's `YAMLParseError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlError {
    /// `"YAMLParseError"`, `"YAMLWarning"` or `"ReferenceError"`.
    pub name: &'static str,
    /// The library's error code (`BLOCK_AS_IMPLICIT_KEY`, `DUPLICATE_KEY`, ...); empty for a
    /// `ReferenceError`.
    pub code: &'static str,
    /// The message as `Error.message` shows it: text, ` at line L, column C` and the code frame.
    pub message: String,
    /// The message without position and code frame.
    pub text: String,
    /// Start and end of the fault as UTF-16 offsets into the source (`pos`).
    pub pos: (usize, usize),
    /// Line and column (both 1-based) of the start of the fault; zero for a `ReferenceError`.
    pub line: usize,
    /// Column of the start of the fault.
    pub col: usize,
}

impl fmt::Display for YamlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for YamlError {}

// ---------------------------------------------------------------------------------------------
// Node model
// ---------------------------------------------------------------------------------------------

/// How a scalar is written (the library's `Scalar.type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarStyle {
    /// No quotes.
    Plain,
    /// `'...'`.
    QuoteSingle,
    /// `"..."`.
    QuoteDouble,
    /// `|` block scalar.
    BlockLiteral,
    /// `>` block scalar.
    BlockFolded,
}

/// The value of a scalar after core schema resolution.
#[derive(Debug, Clone, PartialEq)]
pub enum ScalarValue {
    /// `null`, `~` or an empty value.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number (every YAML number is read as a JavaScript number).
    Num(f64),
    /// A string.
    Str(String),
}

/// A number format that the library keeps for stringification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumFormat {
    /// `0x1f`.
    Hex,
    /// `0o17`.
    Oct,
    /// `1e3`.
    Exp,
}

/// A scalar node.
#[derive(Debug, Clone, PartialEq)]
pub struct Scalar {
    /// The resolved value.
    pub value: ScalarValue,
    /// The style the scalar was written in; `None` for a value built from data.
    pub style: Option<ScalarStyle>,
    /// The source text of a null or boolean, which stringification reproduces.
    pub source: Option<String>,
    /// The number format, for hex, octal and exponent forms.
    pub format: Option<NumFormat>,
    /// Digits to keep after the decimal point (`1.50` prints as `1.50`).
    pub min_fraction_digits: usize,
}

/// A mapping node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapNode {
    /// The key and value pairs in source order.
    pub items: Vec<Pair>,
    /// Written as `{ ... }`.
    pub flow: bool,
}

/// A sequence node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeqNode {
    /// The items in source order.
    pub items: Vec<Node>,
    /// Written as `[ ... ]`.
    pub flow: bool,
}

/// One key and its value; the value is `None` for an explicit key without `:` (`? a`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// The key.
    pub key: Node,
    /// The value.
    pub value: Option<Node>,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A scalar.
    Scalar(Scalar),
    /// A mapping.
    Map(MapNode),
    /// A sequence.
    Seq(SeqNode),
    /// An alias (`*name`).
    Alias(String),
}

/// A node with its comments, anchor and tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The content.
    pub kind: Kind,
    /// Comment lines before the node (text without the leading `#`).
    pub comment_before: Option<String>,
    /// The comment after the node on its line, or after the last entry of a collection.
    pub comment: Option<String>,
    /// A blank line precedes the node.
    pub space_before: bool,
    /// The explicit tag, in the library's long form (`tag:yaml.org,2002:str`) or `!local`.
    pub tag: Option<String>,
    /// The anchor name.
    pub anchor: Option<String>,
}

impl Node {
    fn new(kind: Kind) -> Node {
        Node {
            kind,
            comment_before: None,
            comment: None,
            space_before: false,
            tag: None,
            anchor: None,
        }
    }

    /// A scalar node for a string value, without a style (the stringifier picks one).
    pub fn string(text: &str) -> Node {
        Node::from_scalar_value(ScalarValue::Str(text.to_string()))
    }

    fn from_scalar_value(value: ScalarValue) -> Node {
        Node::new(Kind::Scalar(Scalar {
            value,
            style: None,
            source: None,
            format: None,
            min_fraction_digits: 0,
        }))
    }

    /// The node the library's `createNode` builds for a JSON value.
    pub fn from_value(value: &Value) -> Node {
        match value {
            Value::Null => Node::from_scalar_value(ScalarValue::Null),
            Value::Bool(b) => Node::from_scalar_value(ScalarValue::Bool(*b)),
            Value::Number(n) => {
                Node::from_scalar_value(ScalarValue::Num(n.as_f64().unwrap_or(0.0)))
            }
            Value::String(s) => Node::string(s),
            Value::Array(items) => Node::new(Kind::Seq(SeqNode {
                items: items.iter().map(Node::from_value).collect(),
                flow: false,
            })),
            Value::Object(map) => Node::new(Kind::Map(MapNode {
                items: map
                    .iter()
                    .map(|(k, v)| Pair {
                        key: Node::string(k),
                        value: Some(Node::from_value(v)),
                    })
                    .collect(),
                flow: false,
            })),
        }
    }

    /// The string value of a scalar node, if it is one.
    pub fn as_str(&self) -> Option<&str> {
        match &self.kind {
            Kind::Scalar(Scalar {
                value: ScalarValue::Str(s),
                ..
            }) => Some(s),
            _ => None,
        }
    }

    /// True for a mapping node.
    pub fn is_map(&self) -> bool {
        matches!(self.kind, Kind::Map(_))
    }

    /// The value node of the first pair whose key is the string `key` (`YAMLMap.get(key, true)`).
    pub fn map_get(&self, key: &str) -> Option<&Node> {
        let Kind::Map(map) = &self.kind else {
            return None;
        };
        map.items
            .iter()
            .find(|p| p.key.as_str() == Some(key))
            .and_then(|p| p.value.as_ref())
    }

    /// Sets `key` to `value`: replaces the value of an existing pair (keeping a scalar's node
    /// when both are scalars is what the library does for equal kinds) or appends a pair.
    /// Returns false when this node is not a mapping.
    pub fn map_set(&mut self, key: &str, value: &Value) -> bool {
        let Kind::Map(map) = &mut self.kind else {
            return false;
        };
        let node = Node::from_value(value);
        match map.items.iter_mut().find(|p| p.key.as_str() == Some(key)) {
            Some(pair) => match (&mut pair.value, &node.kind) {
                (
                    Some(Node {
                        kind: Kind::Scalar(old),
                        ..
                    }),
                    Kind::Scalar(new),
                ) => {
                    old.value = new.value.clone();
                    old.source = None;
                    old.format = None;
                    old.min_fraction_digits = 0;
                }
                (slot, _) => *slot = Some(node),
            },
            None => map.items.push(Pair {
                key: Node::string(key),
                value: Some(node),
            }),
        }
        true
    }

    /// Mutable access to the value node of the first pair whose key is the string `key`.
    pub fn map_get_mut(&mut self, key: &str) -> Option<&mut Node> {
        let Kind::Map(map) = &mut self.kind else {
            return None;
        };
        map.items
            .iter_mut()
            .find(|p| p.key.as_str() == Some(key))
            .and_then(|p| p.value.as_mut())
    }

    /// Removes the pair for `key`. Returns true when one was removed.
    pub fn map_delete(&mut self, key: &str) -> bool {
        let Kind::Map(map) = &mut self.kind else {
            return false;
        };
        match map.items.iter().position(|p| p.key.as_str() == Some(key)) {
            Some(index) => {
                map.items.remove(index);
                true
            }
            None => false,
        }
    }

    /// Inserts a pair at the front of a mapping (`items.unshift(createPair(key, value))`).
    pub fn map_insert_front(&mut self, key: &str, value: &Value) -> bool {
        let Kind::Map(map) = &mut self.kind else {
            return false;
        };
        map.items.insert(
            0,
            Pair {
                key: Node::string(key),
                value: Some(Node::from_value(value)),
            },
        );
        true
    }
}

// ---------------------------------------------------------------------------------------------
// JavaScript number text
// ---------------------------------------------------------------------------------------------

/// The shortest round-trip digits of a finite non-zero `f64` and the decimal exponent of its
/// first digit.
fn shortest_digits(x: f64) -> (Vec<u8>, i32) {
    let text = format!("{:e}", x.abs());
    let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exp.parse().unwrap_or(0))
}

/// `Number.prototype.toString()` for a finite value.
pub(crate) fn js_number_to_string(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    let (digits, exp) = shortest_digits(x);
    let k = digits.len() as i32;
    let n = exp + 1;
    let digit_text = |from: usize, to: usize| -> String {
        digits[from..to].iter().map(|&d| char::from(d)).collect()
    };
    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digit_text(0, digits.len()));
        out.push_str(&"0".repeat((n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digit_text(0, n as usize));
        out.push('.');
        out.push_str(&digit_text(n as usize, digits.len()));
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-n) as usize));
        out.push_str(&digit_text(0, digits.len()));
    } else {
        out.push_str(&exponent_form(&digits, n - 1));
    }
    out
}

/// `digits` as `d.ddde+x`.
fn exponent_form(digits: &[u8], exp: i32) -> String {
    let mut out = String::new();
    out.push(char::from(digits[0]));
    if digits.len() > 1 {
        out.push('.');
        out.extend(digits[1..].iter().map(|&d| char::from(d)));
    }
    out.push('e');
    out.push(if exp < 0 { '-' } else { '+' });
    out.push_str(&exp.abs().to_string());
    out
}

/// `Number.prototype.toExponential()` without an argument.
fn js_to_exponential(x: f64) -> String {
    if x == 0.0 {
        return "0e+0".to_string();
    }
    let (digits, exp) = shortest_digits(x);
    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    out.push_str(&exponent_form(&digits, exp));
    out
}

/// The library's `stringifyNumber`.
fn stringify_number(value: f64, format: Option<NumFormat>, min_fraction_digits: usize) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            ".nan".into()
        } else if value < 0.0 {
            "-.inf".into()
        } else {
            ".inf".into()
        };
    }
    let mut n = if value == 0.0 && value.is_sign_negative() {
        "-0".to_string()
    } else {
        js_number_to_string(value)
    };
    if format.is_none() && min_fraction_digits > 0 && !n.contains('e') {
        let mut dot = n.find('.');
        if dot.is_none() {
            dot = Some(n.len());
            n.push('.');
        }
        let have = n.len() - dot.unwrap_or(0) - 1;
        for _ in have..min_fraction_digits {
            n.push('0');
        }
    }
    n
}

// ---------------------------------------------------------------------------------------------
// Core schema scalar resolution
// ---------------------------------------------------------------------------------------------

fn is_digits(text: &str, radix: u32) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_digit(radix) && c.is_ascii())
}

/// `0x1F` style digits to a number, as `parseInt` does (exact below 2^53, rounded above).
fn parse_radix(digits: &str, radix: u32) -> f64 {
    digits.chars().fold(0.0, |acc, c| {
        acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
    })
}

/// Resolves a plain scalar's text with the core schema.
fn resolve_plain(text: &str) -> Scalar {
    let scalar = |value: ScalarValue| Scalar {
        value,
        style: Some(ScalarStyle::Plain),
        source: Some(text.to_string()),
        format: None,
        min_fraction_digits: 0,
    };
    if matches!(text, "" | "~" | "null" | "Null" | "NULL") {
        return Scalar {
            source: Some(text.to_string()),
            ..scalar(ScalarValue::Null)
        };
    }
    if matches!(text, "true" | "True" | "TRUE" | "false" | "False" | "FALSE") {
        let value = text.starts_with(['t', 'T']);
        return Scalar {
            source: Some(text.to_string()),
            ..scalar(ScalarValue::Bool(value))
        };
    }
    if let Some(rest) = text.strip_prefix("0o").filter(|r| is_digits(r, 8)) {
        return Scalar {
            format: Some(NumFormat::Oct),
            ..scalar(ScalarValue::Num(parse_radix(rest, 8)))
        };
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if is_digits(unsigned, 10) {
        let magnitude: f64 = unsigned.parse().unwrap_or(f64::NAN);
        let value = if text.starts_with('-') {
            -magnitude
        } else {
            magnitude
        };
        return scalar(ScalarValue::Num(value));
    }
    if let Some(rest) = text.strip_prefix("0x").filter(|r| is_digits(r, 16)) {
        return Scalar {
            format: Some(NumFormat::Hex),
            ..scalar(ScalarValue::Num(parse_radix(rest, 16)))
        };
    }
    match text {
        ".nan" | ".NaN" | ".NAN" => return scalar(ScalarValue::Num(f64::NAN)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return scalar(ScalarValue::Num(f64::INFINITY));
        }
        "-.inf" | "-.Inf" | "-.INF" => return scalar(ScalarValue::Num(f64::NEG_INFINITY)),
        _ => {}
    }
    if let Some((exp_form, is_float)) = float_shape(unsigned) {
        let value: f64 = format!("{}{unsigned}", if text.starts_with('-') { "-" } else { "" })
            .parse()
            .unwrap_or(f64::NAN);
        let mut resolved = scalar(ScalarValue::Num(value));
        if exp_form {
            resolved.format = Some(NumFormat::Exp);
        } else if is_float
            && let Some(dot) = text.find('.')
            && text.ends_with('0')
        {
            resolved.min_fraction_digits = text.len() - dot - 1;
        }
        return resolved;
    }
    scalar(ScalarValue::Str(text.to_string()))
}

/// Recognises the float forms of the core schema on text without its sign. Returns whether it
/// has an exponent, and whether it is a plain float.
fn float_shape(text: &str) -> Option<(bool, bool)> {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some((int, frac)) => {
            (int.is_empty() && is_digits(frac, 10))
                || (is_digits(int, 10) && (frac.is_empty() || is_digits(frac, 10)))
        }
        None => exponent.is_some() && is_digits(mantissa, 10),
    };
    if !mantissa_ok {
        return None;
    }
    match exponent {
        Some(exp) => {
            let digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
            is_digits(digits, 10).then_some((true, false))
        }
        None => text.contains('.').then_some((false, true)),
    }
}

// ---------------------------------------------------------------------------------------------
// Stringify: options and context
// ---------------------------------------------------------------------------------------------

/// Options of [`stringify_with`] and [`Document::to_string_with`] (the library's `ToStringOptions`
/// that ZCodium can reach).
#[derive(Debug, Clone)]
pub struct StringifyOptions {
    /// Spaces per indentation level.
    pub indent: usize,
    /// Fold lines at this width; 0 disables folding.
    pub line_width: usize,
    /// Do not fold below this content width.
    pub min_content_width: usize,
    /// Indent sequences inside mappings.
    pub indent_seq: bool,
    /// Prefer single quotes for strings that need quoting (`None`: the library default).
    pub single_quote: Option<bool>,
    /// Use block scalars for multi-line strings.
    pub block_quote: bool,
    /// Spaces inside flow collection brackets.
    pub flow_collection_padding: bool,
    /// The text of a null value.
    pub null_str: String,
}

impl Default for StringifyOptions {
    fn default() -> Self {
        StringifyOptions {
            indent: 2,
            line_width: 80,
            min_content_width: 20,
            indent_seq: true,
            single_quote: None,
            block_quote: true,
            flow_collection_padding: true,
            null_str: "null".to_string(),
        }
    }
}

#[derive(Clone)]
struct Ctx<'o> {
    opts: &'o StringifyOptions,
    indent: String,
    indent_step: String,
    in_flow: Option<bool>,
    implicit_key: bool,
    indent_at_start: Option<usize>,
    all_null_values: bool,
    actual_string: bool,
    force_block_indent: bool,
}

/// The two callbacks that jsdiff-style `onComment` and `onChompKeep` stand for.
#[derive(Default)]
struct Flags {
    comment_done: bool,
    chomp_keep: bool,
}

// ---------------------------------------------------------------------------------------------
// Stringify: comments
// ---------------------------------------------------------------------------------------------

/// `stringifyComment`: every line gets a `#`; an empty line stays empty.
fn comment_string(text: &str) -> String {
    text.split('\n')
        .map(|line| match line {
            "" => String::new(),
            " " => "#".to_string(),
            other => format!("#{other}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `indentComment`.
fn indent_comment(comment: &str, indent: &str) -> String {
    if !comment.is_empty() && comment.chars().all(|c| c == '\n') {
        return comment[1..].to_string();
    }
    if indent.is_empty() {
        return comment.to_string();
    }
    comment
        .split('\n')
        .map(|line| {
            if line.chars().all(|c| c == ' ') {
                line.to_string()
            } else {
                format!("{indent}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `lineComment`.
fn line_comment(text: &str, indent: &str, comment: &str) -> String {
    if text.ends_with('\n') {
        indent_comment(comment, indent)
    } else if comment.contains('\n') {
        format!("\n{}", indent_comment(comment, indent))
    } else {
        format!("{}{comment}", if text.ends_with(' ') { "" } else { " " })
    }
}

// ---------------------------------------------------------------------------------------------
// Stringify: folding
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    Flow,
    Block,
    Quoted,
}

struct FoldOptions {
    indent_at_start: Option<usize>,
    line_width: usize,
    min_content_width: usize,
}

fn fold_options(ctx: &Ctx<'_>, is_block: bool) -> FoldOptions {
    FoldOptions {
        indent_at_start: if is_block {
            Some(ctx.indent.chars().count())
        } else {
            ctx.indent_at_start
        },
        line_width: ctx.opts.line_width,
        min_content_width: ctx.opts.min_content_width,
    }
}

/// Index just before the last newline of a run of more-indented lines (`consumeMoreIndentedLines`).
fn consume_more_indented_lines(text: &[u16], mut i: isize, indent: isize) -> isize {
    let at = |index: isize| -> Option<u16> {
        usize::try_from(index)
            .ok()
            .and_then(|ix| text.get(ix))
            .copied()
    };
    let mut end = i;
    let mut start = i + 1;
    let mut ch = at(start);
    while ch == Some(b' ' as u16) || ch == Some(b'\t' as u16) {
        if i < start + indent {
            i += 1;
            ch = at(i);
        } else {
            loop {
                i += 1;
                ch = at(i);
                if ch.is_none() || ch == Some(b'\n' as u16) {
                    break;
                }
            }
            end = i;
            start = i + 1;
            ch = at(start);
        }
    }
    end
}

/// `foldFlowLines`: keeps lines within the line width by splitting at spaces. Works on UTF-16
/// units because the library measures widths in them. `overflow` is set when a line could not
/// be kept within the width.
fn fold_flow_lines(
    text: &str,
    indent: &str,
    mode: Fold,
    options: &FoldOptions,
    overflow_out: Option<&mut bool>,
) -> String {
    let line_width = options.line_width as isize;
    if line_width <= 0 {
        return text.to_string();
    }
    let mut min_content_width = options.min_content_width as isize;
    if line_width < min_content_width {
        min_content_width = 0;
    }
    let indent_len = indent.encode_utf16().count() as isize;
    let end_step = (1 + min_content_width).max(1 + line_width - indent_len);
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() as isize <= end_step {
        return text.to_string();
    }
    let at = |index: isize| -> Option<u16> {
        usize::try_from(index)
            .ok()
            .and_then(|ix| units.get(ix))
            .copied()
    };
    let (space, newline, tab, backslash) = (b' ' as u16, b'\n' as u16, b'\t' as u16, b'\\' as u16);
    let mut folds: Vec<isize> = Vec::new();
    let mut escaped_folds: HashMap<isize, bool> = HashMap::new();
    let mut end = line_width - indent_len;
    if let Some(at_start) = options.indent_at_start {
        if at_start as isize > line_width - 2.max(min_content_width) {
            folds.push(0);
        } else {
            end = line_width - at_start as isize;
        }
    }
    let mut split: Option<isize> = None;
    let mut prev: Option<u16> = None;
    let mut overflow = false;
    let mut i: isize = -1;
    let (mut esc_start, mut esc_end): (isize, isize) = (-1, -1);
    if mode == Fold::Block {
        i = consume_more_indented_lines(&units, i, indent_len);
        if i != -1 {
            end = i + end_step;
        }
    }
    loop {
        i += 1;
        let Some(mut ch) = at(i) else { break };
        if mode == Fold::Quoted && ch == backslash {
            esc_start = i;
            match at(i + 1) {
                Some(c) if c == b'x' as u16 => i += 3,
                Some(c) if c == b'u' as u16 => i += 5,
                Some(c) if c == b'U' as u16 => i += 9,
                _ => i += 1,
            }
            esc_end = i;
        }
        if ch == newline {
            if mode == Fold::Block {
                i = consume_more_indented_lines(&units, i, indent_len);
            }
            end = i + indent_len + end_step;
            split = None;
        } else {
            if ch == space
                && let Some(p) = prev
                && p != space
                && p != newline
                && p != tab
            {
                let next = at(i + 1);
                if next.is_some_and(|n| n != space && n != newline && n != tab) {
                    split = Some(i);
                }
            }
            if i >= end {
                if let Some(s) = split {
                    folds.push(s);
                    end = s + end_step;
                    split = None;
                } else if mode == Fold::Quoted {
                    while prev == Some(space) || prev == Some(tab) {
                        prev = Some(ch);
                        i += 1;
                        match at(i) {
                            Some(c) => ch = c,
                            None => {
                                ch = 0;
                            }
                        }
                        overflow = true;
                    }
                    let j = if i > esc_end + 1 {
                        i - 2
                    } else {
                        esc_start - 1
                    };
                    if escaped_folds.contains_key(&j) {
                        return text.to_string();
                    }
                    folds.push(j);
                    escaped_folds.insert(j, true);
                    end = j + end_step;
                    split = None;
                } else {
                    overflow = true;
                }
            }
        }
        prev = Some(ch);
    }
    if overflow && let Some(flag) = overflow_out {
        *flag = true;
    }
    if folds.is_empty() {
        return text.to_string();
    }
    let slice = |from: isize, to: isize| -> String {
        let from = from.max(0) as usize;
        let to = (to.max(0) as usize).min(units.len());
        if from >= to {
            String::new()
        } else {
            String::from_utf16_lossy(&units[from..to])
        }
    };
    let mut res = slice(0, folds[0]);
    for (n, &fold) in folds.iter().enumerate() {
        let end = folds
            .get(n + 1)
            .copied()
            .filter(|&f| f != 0)
            .unwrap_or(units.len() as isize);
        if fold == 0 {
            res = format!("\n{indent}{}", slice(0, end));
        } else {
            if mode == Fold::Quoted && escaped_folds.contains_key(&fold) {
                let c = at(fold).map_or(String::new(), |u| String::from_utf16_lossy(&[u]));
                res.push_str(&format!("{c}\\"));
            }
            res.push_str(&format!("\n{indent}{}", slice(fold + 1, end)));
        }
    }
    res
}

// ---------------------------------------------------------------------------------------------
// Stringify: strings
// ---------------------------------------------------------------------------------------------

struct StrItem<'a> {
    value: &'a str,
    style: Option<ScalarStyle>,
    comment: Option<&'a str>,
}

/// `/^(%|---|\.\.\.)/m`
fn contains_document_marker(text: &str) -> bool {
    text.split('\n')
        .any(|line| line.starts_with('%') || line.starts_with("---") || line.starts_with("..."))
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `lineLengthOverLimit`.
fn line_length_over_limit(text: &str, line_width: usize, indent_length: usize) -> bool {
    if line_width == 0 {
        return false;
    }
    let limit = line_width as isize - indent_length as isize;
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len() as isize;
    if len <= limit {
        return false;
    }
    let mut start: isize = 0;
    for (i, &u) in units.iter().enumerate() {
        let i = i as isize;
        if u == b'\n' as u16 {
            if i - start > limit {
                return true;
            }
            start = i + 1;
            if len - start <= limit {
                return false;
            }
        }
    }
    true
}

/// `JSON.stringify(string)`.
pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn double_quoted_string(value: &str, ctx: &Ctx<'_>) -> String {
    let json: Vec<char> = json_string(value).chars().collect();
    let implicit_key = ctx.implicit_key;
    let min_multi_line_length = 40usize;
    let indent = if !ctx.indent.is_empty() {
        ctx.indent.clone()
    } else if contains_document_marker(value) {
        "  ".to_string()
    } else {
        String::new()
    };
    let at = |i: usize| -> Option<char> { json.get(i).copied() };
    let slice = |from: usize, to: usize| -> String {
        json[from.min(json.len())..to.min(json.len())]
            .iter()
            .collect()
    };
    let json_len_units: usize = json.iter().map(|c| c.len_utf16()).sum();
    let mut out = String::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while let Some(mut ch) = at(i) {
        if ch == ' ' && at(i + 1) == Some('\\') && at(i + 2) == Some('n') {
            out.push_str(&slice(start, i));
            out.push_str("\\ ");
            i += 1;
            start = i;
            ch = '\\';
        }
        if ch == '\\' {
            match at(i + 1) {
                Some('u') => {
                    out.push_str(&slice(start, i));
                    let code: String = json[(i + 2).min(json.len())..(i + 6).min(json.len())]
                        .iter()
                        .collect();
                    match code.as_str() {
                        "0000" => out.push_str("\\0"),
                        "0007" => out.push_str("\\a"),
                        "000b" => out.push_str("\\v"),
                        "001b" => out.push_str("\\e"),
                        "0085" => out.push_str("\\N"),
                        "00a0" => out.push_str("\\_"),
                        "2028" => out.push_str("\\L"),
                        "2029" => out.push_str("\\P"),
                        other => match other.strip_prefix("00") {
                            Some(low) => out.push_str(&format!("\\x{low}")),
                            None => out.push_str(&slice(i, i + 6)),
                        },
                    }
                    i += 5;
                    start = i + 1;
                }
                Some('n') => {
                    if implicit_key
                        || at(i + 2) == Some('"')
                        || json_len_units < min_multi_line_length
                    {
                        i += 1;
                    } else {
                        out.push_str(&slice(start, i));
                        out.push_str("\n\n");
                        while at(i + 2) == Some('\\')
                            && at(i + 3) == Some('n')
                            && at(i + 4) != Some('"')
                        {
                            out.push('\n');
                            i += 2;
                        }
                        out.push_str(&indent);
                        if at(i + 2) == Some(' ') {
                            out.push('\\');
                        }
                        i += 1;
                        start = i + 1;
                    }
                }
                _ => i += 1,
            }
        }
        i += 1;
    }
    let text = if start > 0 {
        format!("{out}{}", slice(start, json.len()))
    } else {
        json.iter().collect()
    };
    if implicit_key {
        text
    } else {
        fold_flow_lines(
            &text,
            &indent,
            Fold::Quoted,
            &fold_options(ctx, false),
            None,
        )
    }
}

/// `/[ \t]\n|\n[ \t]/.test(value)`
fn has_space_around_newline(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.windows(2).any(|w| {
        ((w[0] == ' ' || w[0] == '\t') && w[1] == '\n')
            || (w[0] == '\n' && (w[1] == ' ' || w[1] == '\t'))
    })
}

/// Replaces every run of newlines by the run followed by `suffix` (`.replace(/\n+/g, "$&" + suffix)`).
fn after_newline_runs(text: &str, suffix: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars.peek() == Some(&'\n') {
                out.push('\n');
                chars.next();
            }
            out.push_str(suffix);
        }
    }
    out
}

fn single_quoted_string(value: &str, ctx: &Ctx<'_>) -> String {
    if ctx.opts.single_quote == Some(false)
        || (ctx.implicit_key && value.contains('\n'))
        || has_space_around_newline(value)
    {
        return double_quoted_string(value, ctx);
    }
    let indent = if !ctx.indent.is_empty() {
        ctx.indent.clone()
    } else if contains_document_marker(value) {
        "  ".to_string()
    } else {
        String::new()
    };
    let escaped = value.replace('\'', "''");
    let res = format!("'{}'", after_newline_runs(&escaped, &format!("\n{indent}")));
    if ctx.implicit_key {
        res
    } else {
        fold_flow_lines(&res, &indent, Fold::Flow, &fold_options(ctx, false), None)
    }
}

fn quoted_string(value: &str, ctx: &Ctx<'_>) -> String {
    let use_single = match ctx.opts.single_quote {
        Some(false) => false,
        single => {
            let has_double = value.contains('"');
            let has_single = value.contains('\'');
            if has_double && !has_single {
                true
            } else if has_single && !has_double {
                false
            } else {
                single == Some(true)
            }
        }
    };
    if use_single {
        single_quoted_string(value, ctx)
    } else {
        double_quoted_string(value, ctx)
    }
}

/// The `(^|(?<!\n))\n+(?!\n|$)` replacement: each run of newlines that is followed by more
/// text gets `indent` appended.
fn indent_end_newlines(end: &str, indent: &str) -> String {
    let chars: Vec<char> = end.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\n' {
            let mut j = i;
            while j < chars.len() && chars[j] == '\n' {
                j += 1;
            }
            out.extend(&chars[i..j]);
            if j < chars.len() {
                out.push_str(indent);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// `.replace(/(?:^|\n)([\t ].*)(?:([\n\t ]*)\n(?![\n\t ]))?/g, '$1$2')`: more-indented lines
/// are not folded, so the newline in front of them goes.
fn unfold_more_indented(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let is_ws = |ch: char| ch == '\n' || ch == '\t' || ch == ' ';
    let mut out = String::new();
    let mut pos = 0usize;
    let mut scan = 0usize;
    while scan <= c.len() {
        // A match starts with `^` (only at index 0) or with a newline, then a tab or space.
        let line_start = if scan == 0 && c.first().is_some_and(|&x| x == '\t' || x == ' ') {
            Some(0)
        } else if scan < c.len()
            && c[scan] == '\n'
            && c.get(scan + 1).is_some_and(|&x| x == '\t' || x == ' ')
        {
            Some(scan + 1)
        } else {
            None
        };
        let Some(q) = line_start else {
            scan += 1;
            continue;
        };
        out.extend(&c[pos..scan]);
        let mut e = q;
        while e < c.len() && c[e] != '\n' {
            e += 1;
        }
        let mut consumed_to = e;
        let mut group2: &[char] = &[];
        let mut run = 0;
        while e + run < c.len() && is_ws(c[e + run]) {
            run += 1;
        }
        let mut t = run as isize;
        while t >= 0 {
            let k = e + t as usize;
            if c.get(k) == Some(&'\n') && !c.get(k + 1).is_some_and(|&x| is_ws(x)) {
                group2 = &c[e..k];
                consumed_to = k + 1;
                break;
            }
            t -= 1;
        }
        out.extend(&c[q..e]);
        out.extend(group2);
        pos = consumed_to;
        scan = consumed_to.max(scan + 1);
    }
    out.extend(&c[pos.min(c.len())..]);
    out
}

fn block_string(item: &StrItem<'_>, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let block_quote = ctx.opts.block_quote;
    let line_width = ctx.opts.line_width;
    let mut value = item.value.to_string();
    let trailing_blank_line = {
        // /\n[\t ]+$/
        let trimmed = value.trim_end_matches([' ', '\t']);
        trimmed.len() < value.len() && trimmed.ends_with('\n')
    };
    if !block_quote || trailing_blank_line {
        return quoted_string(item.value, ctx);
    }
    let indent = if !ctx.indent.is_empty() {
        ctx.indent.clone()
    } else if ctx.force_block_indent || contains_document_marker(&value) {
        "  ".to_string()
    } else {
        String::new()
    };
    let literal = match item.style {
        Some(ScalarStyle::BlockFolded) => false,
        Some(ScalarStyle::BlockLiteral) => true,
        _ => !line_length_over_limit(&value, line_width, indent.chars().count()),
    };
    if value.is_empty() {
        return if literal { "|\n".into() } else { ">\n".into() };
    }
    let end_start = value
        .char_indices()
        .rev()
        .find(|&(_, ch)| ch != '\n' && ch != '\t' && ch != ' ')
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    let mut end = value[end_start..].to_string();
    let end_nl_pos = end.find('\n');
    let chomp = match end_nl_pos {
        None => "-",
        Some(pos) if value == end || pos != end.len() - 1 => {
            flags.chomp_keep = true;
            "+"
        }
        Some(_) => "",
    };
    if !end.is_empty() {
        value.truncate(value.len() - end.len());
        if end.ends_with('\n') {
            end.pop();
        }
        end = indent_end_newlines(&end, &indent);
    }
    let mut start_with_space = false;
    let mut start_end = 0usize;
    let mut start_nl_pos: Option<usize> = None;
    for (i, ch) in value.char_indices() {
        start_end = i;
        if ch == ' ' {
            start_with_space = true;
        } else if ch == '\n' {
            start_nl_pos = Some(i);
        } else {
            break;
        }
        start_end = i + 1;
    }
    let start_len = match start_nl_pos {
        Some(nl) if nl < start_end => nl + 1,
        _ => start_end,
    };
    let mut start = value[..start_len].to_string();
    if !start.is_empty() {
        value = value[start_len..].to_string();
        start = after_newline_runs(&start, &indent);
    }
    let indent_size = if indent.is_empty() { "1" } else { "2" };
    let mut header = format!("{}{chomp}", if start_with_space { indent_size } else { "" });
    if let Some(comment) = item.comment {
        let flat = comment.replace("\r\n", " ").replace(['\r', '\n'], " ");
        header.push(' ');
        header.push_str(&comment_string(&flat));
        flags.comment_done = true;
    }
    if !literal {
        let doubled = after_newline_runs_prefix(&value);
        let unfolded = unfold_more_indented(&doubled);
        let folded_value = after_newline_runs(&unfolded, &indent);
        let mut literal_fallback = false;
        let fold_opts = fold_options(ctx, true);
        let folded_style = item.style == Some(ScalarStyle::BlockFolded);
        let body = fold_flow_lines(
            &format!("{start}{folded_value}{end}"),
            &indent,
            Fold::Block,
            &fold_opts,
            if folded_style || !block_quote {
                None
            } else {
                Some(&mut literal_fallback)
            },
        );
        if !literal_fallback {
            return format!(">{header}\n{indent}{body}");
        }
    }
    let value = after_newline_runs(&value, &indent);
    format!("|{header}\n{indent}{start}{value}{end}")
}

/// `.replace(/\n+/g, '\n$&')`: a newline is put in front of every run of newlines.
fn after_newline_runs_prefix(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            out.push('\n');
            out.push('\n');
            while chars.peek() == Some(&'\n') {
                out.push('\n');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The plain-scalar restrictions of the library's regular expression.
fn plain_forbidden(value: &str) -> bool {
    let c: Vec<char> = value.chars().collect();
    if let Some(&first) = c.first()
        && "\n\t ,[]{}#&*!|>'\"%@`".contains(first)
    {
        return true;
    }
    if value == "?" || value == "-" {
        return true;
    }
    if c.len() >= 2 && (c[0] == '?' || c[0] == '-') && (c[1] == ' ' || c[1] == '\t') {
        return true;
    }
    for w in c.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a == '\n' || a == ':') && (b == ' ' || b == '\t') {
            return true;
        }
        if (a == ' ' || a == '\t') && b == '\n' {
            return true;
        }
        if (a == '\n' || a == '\t' || a == ' ') && b == '#' {
            return true;
        }
    }
    c.last()
        .is_some_and(|&l| matches!(l, '\n' | '\t' | ' ' | ':'))
}

fn plain_string(item: &StrItem<'_>, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let value = item.value;
    if (ctx.implicit_key && value.contains('\n'))
        || (ctx.in_flow == Some(true) && value.contains(['[', ']', '{', '}', ',']))
    {
        return quoted_string(value, ctx);
    }
    if plain_forbidden(value) {
        return if ctx.implicit_key || ctx.in_flow == Some(true) || !value.contains('\n') {
            quoted_string(value, ctx)
        } else {
            block_string(item, ctx, flags)
        };
    }
    if !ctx.implicit_key
        && ctx.in_flow != Some(true)
        && item.style != Some(ScalarStyle::Plain)
        && value.contains('\n')
    {
        return block_string(item, ctx, flags);
    }
    if contains_document_marker(value) {
        if ctx.indent.is_empty() {
            ctx.force_block_indent = true;
            return block_string(item, ctx, flags);
        } else if ctx.implicit_key && ctx.indent == ctx.indent_step {
            return quoted_string(value, ctx);
        }
    }
    let text = after_newline_runs(value, &format!("\n{}", ctx.indent));
    if ctx.actual_string && !matches!(resolve_plain(&text).value, ScalarValue::Str(_)) {
        return quoted_string(value, ctx);
    }
    if ctx.implicit_key {
        text
    } else {
        fold_flow_lines(
            &text,
            &ctx.indent.clone(),
            Fold::Flow,
            &fold_options(ctx, false),
            None,
        )
    }
}

/// `/[\x00-\x08\x0b-\x1f\x7f-\x9f\u{D800}-\u{DFFF}]/u`
fn needs_double_quotes(value: &str) -> bool {
    value
        .chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}'))
}

fn stringify_string(item: &StrItem<'_>, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let mut style = item.style;
    if style != Some(ScalarStyle::QuoteDouble) && needs_double_quotes(item.value) {
        style = Some(ScalarStyle::QuoteDouble);
    }
    let attempt =
        |kind: Option<ScalarStyle>, ctx: &mut Ctx<'_>, flags: &mut Flags| -> Option<String> {
            let typed = StrItem {
                value: item.value,
                style,
                comment: item.comment,
            };
            match kind {
                Some(ScalarStyle::BlockFolded | ScalarStyle::BlockLiteral) => {
                    Some(if ctx.implicit_key || ctx.in_flow == Some(true) {
                        quoted_string(item.value, ctx)
                    } else {
                        block_string(&typed, ctx, flags)
                    })
                }
                Some(ScalarStyle::QuoteDouble) => Some(double_quoted_string(item.value, ctx)),
                Some(ScalarStyle::QuoteSingle) => Some(single_quoted_string(item.value, ctx)),
                Some(ScalarStyle::Plain) => Some(plain_string(&typed, ctx, flags)),
                None => None,
            }
        };
    match attempt(style, ctx, flags) {
        Some(text) => text,
        None => attempt(Some(ScalarStyle::Plain), ctx, flags).unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------------------------
// Stringify: nodes
// ---------------------------------------------------------------------------------------------

fn tag_string(tag: &str) -> String {
    match tag.strip_prefix("tag:yaml.org,2002:") {
        Some(rest) => format!("!!{rest}"),
        None => tag.to_string(),
    }
}

fn anchor_is_valid(anchor: &str) -> bool {
    !anchor.is_empty()
        && !anchor.contains(|c: char| matches!(c, '\u{0}'..=' ' | '[' | ']' | '{' | '}' | ','))
}

fn is_collection(node: &Node) -> bool {
    matches!(node.kind, Kind::Map(_) | Kind::Seq(_))
}

/// `hasAllNullValues(false)`
fn map_has_all_null_values(map: &MapNode) -> bool {
    map.items.iter().all(|p| p.value.is_none())
}

fn stringify_scalar(node: &Node, scalar: &Scalar, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    match &scalar.value {
        ScalarValue::Null => match &scalar.source {
            Some(source) if matches!(source.as_str(), "" | "~" | "null" | "Null" | "NULL") => {
                source.clone()
            }
            _ => ctx.opts.null_str.clone(),
        },
        ScalarValue::Bool(value) => match &scalar.source {
            Some(source)
                if matches!(
                    source.as_str(),
                    "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
                ) && source.starts_with(['t', 'T']) == *value =>
            {
                source.clone()
            }
            _ => {
                if *value {
                    "true".into()
                } else {
                    "false".into()
                }
            }
        },
        ScalarValue::Num(value) => match scalar.format {
            Some(NumFormat::Hex) if *value >= 0.0 && value.fract() == 0.0 => {
                format!("0x{}", radix_text(*value, 16))
            }
            Some(NumFormat::Oct) if *value >= 0.0 && value.fract() == 0.0 => {
                format!("0o{}", radix_text(*value, 8))
            }
            Some(NumFormat::Exp) if value.is_finite() => js_to_exponential(*value),
            Some(_) => stringify_number(*value, None, 0),
            None => stringify_number(*value, None, scalar.min_fraction_digits),
        },
        ScalarValue::Str(text) => {
            let mut inner = ctx.clone();
            inner.actual_string = true;
            let item = StrItem {
                value: text,
                style: scalar.style,
                comment: node.comment.as_deref(),
            };
            let out = stringify_string(&item, &mut inner, flags);
            ctx.force_block_indent = inner.force_block_indent;
            out
        }
    }
}

/// `value.toString(radix)` for a non-negative integral number.
fn radix_text(value: f64, radix: u32) -> String {
    let mut n = value;
    if n == 0.0 {
        return "0".into();
    }
    let mut digits: Vec<char> = Vec::new();
    while n >= 1.0 {
        let d = (n % f64::from(radix)) as u32;
        digits.push(char::from_digit(d, radix).unwrap_or('0'));
        n = (n / f64::from(radix)).floor();
    }
    digits.iter().rev().collect()
}

fn stringify_props(node: &Node, ctx: &Ctx<'_>) -> String {
    let _ = ctx;
    let mut props: Vec<String> = Vec::new();
    if let Some(anchor) = &node.anchor
        && anchor_is_valid(anchor)
    {
        props.push(format!("&{anchor}"));
    }
    if let Some(tag) = &node.tag {
        props.push(tag_string(tag));
    }
    props.join(" ")
}

fn stringify_node(node: &Node, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    if let Kind::Alias(source) = &node.kind {
        return if ctx.implicit_key {
            format!("*{source} ")
        } else {
            format!("*{source}")
        };
    }
    let props = stringify_props(node, ctx);
    if !props.is_empty() {
        ctx.indent_at_start = Some(ctx.indent_at_start.unwrap_or(0) + props.chars().count() + 1);
    }
    let text = match &node.kind {
        Kind::Scalar(scalar) => stringify_scalar(node, scalar, ctx, flags),
        Kind::Map(map) => stringify_map(node, map, ctx, flags),
        Kind::Seq(seq) => stringify_seq(node, seq, ctx, flags),
        Kind::Alias(_) => String::new(),
    };
    if props.is_empty() {
        return text;
    }
    if matches!(node.kind, Kind::Scalar(_)) || text.starts_with('{') || text.starts_with('[') {
        format!("{props} {text}")
    } else {
        format!("{props}\n{}{text}", ctx.indent)
    }
}

fn stringify_map(node: &Node, map: &MapNode, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let mut inner = ctx.clone();
    if !inner.all_null_values && map_has_all_null_values(map) {
        inner.all_null_values = true;
    }
    let items: Vec<Item<'_>> = map.items.iter().map(Item::Pair).collect();
    let item_indent = inner.indent.clone();
    let out = stringify_collection(
        node,
        &items,
        map.flow,
        &mut inner,
        CollectionParts {
            block_item_prefix: "",
            start: "{",
            end: "}",
            item_indent,
        },
        flags,
    );
    ctx.force_block_indent = inner.force_block_indent;
    out
}

fn stringify_seq(node: &Node, seq: &SeqNode, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let mut inner = ctx.clone();
    let items: Vec<Item<'_>> = seq.items.iter().map(Item::Node).collect();
    let item_indent = format!("{}  ", inner.indent);
    let out = stringify_collection(
        node,
        &items,
        seq.flow,
        &mut inner,
        CollectionParts {
            block_item_prefix: "- ",
            start: "[",
            end: "]",
            item_indent,
        },
        flags,
    );
    ctx.force_block_indent = inner.force_block_indent;
    out
}

enum Item<'a> {
    Node(&'a Node),
    Pair(&'a Pair),
}

struct CollectionParts {
    block_item_prefix: &'static str,
    start: &'static str,
    end: &'static str,
    item_indent: String,
}

fn stringify_collection(
    node: &Node,
    items: &[Item<'_>],
    flow: bool,
    ctx: &mut Ctx<'_>,
    parts: CollectionParts,
    flags: &mut Flags,
) -> String {
    if ctx.in_flow.unwrap_or(flow) {
        stringify_flow_collection(items, ctx, parts)
    } else {
        stringify_block_collection(node, items, ctx, parts, flags)
    }
}

fn add_comment_before(
    ctx: &Ctx<'_>,
    lines: &mut Vec<String>,
    comment: Option<&str>,
    chomp_keep: bool,
) {
    let Some(mut comment) = comment.map(str::to_string) else {
        return;
    };
    if chomp_keep {
        comment = comment.trim_start_matches('\n').to_string();
    }
    if !comment.is_empty() {
        let ic = indent_comment(&comment_string(&comment), &ctx.indent);
        lines.push(ic.trim_start().to_string());
    }
}

fn stringify_block_collection(
    node: &Node,
    items: &[Item<'_>],
    ctx: &mut Ctx<'_>,
    parts: CollectionParts,
    flags: &mut Flags,
) -> String {
    let indent = ctx.indent.clone();
    let mut item_ctx = ctx.clone();
    item_ctx.indent = parts.item_indent.clone();
    let mut chomp_keep = false;
    let mut lines: Vec<String> = Vec::new();
    for item in items {
        let mut comment: Option<String> = None;
        match item {
            Item::Node(n) => {
                if !chomp_keep && n.space_before {
                    lines.push(String::new());
                }
                add_comment_before(ctx, &mut lines, n.comment_before.as_deref(), chomp_keep);
                comment = n.comment.clone();
            }
            Item::Pair(p) => {
                if !chomp_keep && p.key.space_before {
                    lines.push(String::new());
                }
                add_comment_before(ctx, &mut lines, p.key.comment_before.as_deref(), chomp_keep);
            }
        }
        chomp_keep = false;
        let mut item_flags = Flags::default();
        let mut text = match item {
            Item::Node(n) => stringify_node(n, &mut item_ctx, &mut item_flags),
            Item::Pair(p) => stringify_pair(p, &mut item_ctx, &mut item_flags),
        };
        if item_flags.comment_done {
            comment = None;
        }
        if item_flags.chomp_keep {
            chomp_keep = true;
        }
        if let Some(c) = &comment {
            text.push_str(&line_comment(&text, &parts.item_indent, &comment_string(c)));
        }
        if chomp_keep && comment.is_some() {
            chomp_keep = false;
        }
        lines.push(format!("{}{text}", parts.block_item_prefix));
    }
    ctx.force_block_indent = item_ctx.force_block_indent;
    let mut text: String;
    if lines.is_empty() {
        text = format!("{}{}", parts.start, parts.end);
    } else {
        text = lines[0].clone();
        for line in &lines[1..] {
            if line.is_empty() {
                text.push('\n');
            } else {
                text.push_str(&format!("\n{indent}{line}"));
            }
        }
    }
    if let Some(comment) = &node.comment {
        text.push('\n');
        text.push_str(&indent_comment(&comment_string(comment), &indent));
        flags.comment_done = true;
    } else if chomp_keep {
        flags.chomp_keep = true;
    }
    text
}

fn stringify_flow_collection(
    items: &[Item<'_>],
    ctx: &mut Ctx<'_>,
    parts: CollectionParts,
) -> String {
    let indent = ctx.indent.clone();
    let indent_step = ctx.indent_step.clone();
    let padding = if ctx.opts.flow_collection_padding {
        " "
    } else {
        ""
    };
    let item_indent = format!("{}{indent_step}", parts.item_indent);
    let mut item_ctx = ctx.clone();
    item_ctx.indent = item_indent.clone();
    item_ctx.in_flow = Some(true);
    let mut req_newline = false;
    let mut lines_at_value = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let mut comment: Option<String> = None;
        match item {
            Item::Node(n) => {
                if n.space_before {
                    lines.push(String::new());
                }
                add_comment_before(ctx, &mut lines, n.comment_before.as_deref(), false);
                comment = n.comment.clone();
            }
            Item::Pair(p) => {
                if p.key.space_before {
                    lines.push(String::new());
                }
                add_comment_before(ctx, &mut lines, p.key.comment_before.as_deref(), false);
                if p.key.comment.is_some() {
                    req_newline = true;
                }
                match &p.value {
                    Some(v) => {
                        if v.comment.is_some() {
                            comment = v.comment.clone();
                        }
                        if v.comment_before.is_some() {
                            req_newline = true;
                        }
                    }
                    None => {
                        if p.key.comment.is_some() {
                            comment = p.key.comment.clone();
                        }
                    }
                }
            }
        }
        if comment.is_some() {
            req_newline = true;
        }
        let mut item_flags = Flags::default();
        let mut text = match item {
            Item::Node(n) => stringify_node(n, &mut item_ctx, &mut item_flags),
            Item::Pair(p) => stringify_pair(p, &mut item_ctx, &mut item_flags),
        };
        if item_flags.comment_done {
            comment = None;
        }
        req_newline = req_newline || lines.len() > lines_at_value || text.contains('\n');
        if index + 1 < items.len() {
            text.push(',');
        }
        if let Some(c) = &comment {
            text.push_str(&line_comment(&text, &item_indent, &comment_string(c)));
        }
        lines.push(text);
        lines_at_value = lines.len();
    }
    ctx.force_block_indent = item_ctx.force_block_indent;
    if lines.is_empty() {
        return format!("{}{}", parts.start, parts.end);
    }
    if !req_newline {
        let len: usize = lines.iter().map(|l| utf16_len(l) + 2).sum::<usize>() + 2;
        req_newline = ctx.opts.line_width > 0 && len > ctx.opts.line_width;
    }
    if req_newline {
        let mut text = parts.start.to_string();
        for line in &lines {
            if line.is_empty() {
                text.push('\n');
            } else {
                text.push_str(&format!("\n{indent_step}{indent}{line}"));
            }
        }
        format!("{text}\n{indent}{}", parts.end)
    } else {
        format!(
            "{}{padding}{}{padding}{}",
            parts.start,
            lines.join(" "),
            parts.end
        )
    }
}

fn stringify_pair(pair: &Pair, ctx: &mut Ctx<'_>, flags: &mut Flags) -> String {
    let mut ctx = ctx.clone();
    let indent = ctx.indent.clone();
    let indent_step = ctx.indent_step.clone();
    let all_null_values = ctx.all_null_values;
    let key = &pair.key;
    let mut key_comment = key.comment.clone();
    let key_is_block_scalar = matches!(
        &key.kind,
        Kind::Scalar(Scalar {
            style: Some(ScalarStyle::BlockFolded | ScalarStyle::BlockLiteral),
            ..
        })
    );
    let mut explicit_key = is_collection(key)
        || key_is_block_scalar
        || (key_comment.is_some() && pair.value.is_none() && ctx.in_flow != Some(true));
    ctx.all_null_values = false;
    ctx.implicit_key = !explicit_key && !all_null_values;
    ctx.indent = format!("{indent}{indent_step}");
    let mut key_flags = Flags::default();
    let mut text = stringify_node(key, &mut ctx, &mut key_flags);
    let key_comment_done = key_flags.comment_done;
    let mut chomp_keep = key_flags.chomp_keep;
    if !explicit_key && ctx.in_flow != Some(true) && utf16_len(&text) > 1024 {
        explicit_key = true;
    }
    if ctx.in_flow == Some(true) {
        if all_null_values || pair.value.is_none() {
            if key_comment_done {
                flags.comment_done = true;
            }
            return if text.is_empty() {
                "?".into()
            } else if explicit_key {
                format!("? {text}")
            } else {
                text
            };
        }
    } else if all_null_values || (pair.value.is_none() && explicit_key) {
        text = format!("? {text}");
        if let (Some(kc), false) = (&key_comment, key_comment_done) {
            text.push_str(&line_comment(&text, &ctx.indent, &comment_string(kc)));
        } else if chomp_keep {
            flags.chomp_keep = true;
        }
        return text;
    }
    if key_comment_done {
        key_comment = None;
    }
    if explicit_key {
        if let Some(kc) = &key_comment {
            text.push_str(&line_comment(&text, &ctx.indent, &comment_string(kc)));
        }
        text = format!("? {text}\n{indent}:");
    } else {
        text.push(':');
        if let Some(kc) = &key_comment {
            text.push_str(&line_comment(&text, &ctx.indent, &comment_string(kc)));
        }
    }
    let (mut vsb, mut vcb, mut value_comment) = (false, None::<String>, None::<String>);
    let value = pair.value.as_ref();
    if let Some(v) = value {
        vsb = v.space_before;
        vcb = v.comment_before.clone();
        value_comment = v.comment.clone();
    }
    ctx.implicit_key = false;
    if !explicit_key
        && key_comment.is_none()
        && let Some(Node {
            kind: Kind::Scalar(_),
            ..
        }) = value
    {
        ctx.indent_at_start = Some(utf16_len(&text) + 1);
    }
    chomp_keep = false;
    if !ctx.opts.indent_seq
        && indent_step.len() >= 2
        && ctx.in_flow != Some(true)
        && !explicit_key
        && let Some(Node {
            kind: Kind::Seq(seq),
            tag: None,
            anchor: None,
            ..
        }) = value
        && !seq.flow
    {
        ctx.indent = ctx.indent[2..].to_string();
    }
    let mut value_flags = Flags::default();
    let value_str = match value {
        Some(v) => stringify_node(v, &mut ctx, &mut value_flags),
        None => stringify_null_value(&mut ctx),
    };
    let value_comment_done = value_flags.comment_done;
    if value_flags.chomp_keep {
        chomp_keep = true;
    }
    let mut ws = " ".to_string();
    if key_comment.is_some() || vsb || vcb.is_some() {
        ws = if vsb { "\n".to_string() } else { String::new() };
        if let Some(vcb) = &vcb {
            let cs = comment_string(vcb);
            ws.push_str(&format!("\n{}", indent_comment(&cs, &ctx.indent)));
        }
        if value_str.is_empty() && ctx.in_flow != Some(true) {
            if ws == "\n" && value_comment.is_some() {
                ws = "\n\n".to_string();
            }
        } else {
            ws.push_str(&format!("\n{}", ctx.indent));
        }
    } else if !explicit_key && let Some(v) = value.filter(|v| is_collection(v)) {
        let nl0 = value_str.find('\n');
        let has_newline = nl0.is_some();
        let v_flow = match &v.kind {
            Kind::Map(m) => m.flow,
            Kind::Seq(s) => s.flow,
            _ => false,
        };
        let empty = match &v.kind {
            Kind::Map(m) => m.items.is_empty(),
            Kind::Seq(s) => s.items.is_empty(),
            _ => false,
        };
        let flow = ctx.in_flow.unwrap_or(v_flow || empty);
        if has_newline || !flow {
            let mut has_props_line = false;
            let vs0 = value_str.chars().next();
            if let (true, Some(nl)) = (has_newline, nl0)
                && (vs0 == Some('&') || vs0 == Some('!'))
            {
                let mut sp0 = value_str.find(' ');
                if vs0 == Some('&')
                    && let Some(sp) = sp0
                    && sp < nl
                    && value_str[sp + 1..].starts_with('!')
                {
                    sp0 = value_str[sp + 1..].find(' ').map(|x| x + sp + 1);
                }
                if sp0.is_none_or(|sp| nl < sp) {
                    has_props_line = true;
                }
            }
            if !has_props_line {
                ws = format!("\n{}", ctx.indent);
            }
        }
    } else if value_str.is_empty() || value_str.starts_with('\n') {
        ws = String::new();
    }
    text.push_str(&ws);
    text.push_str(&value_str);
    if ctx.in_flow == Some(true) {
        if value_comment_done {
            flags.comment_done = true;
        }
    } else if let (Some(vc), false) = (&value_comment, value_comment_done) {
        text.push_str(&line_comment(&text, &ctx.indent, &comment_string(vc)));
    } else if chomp_keep {
        flags.chomp_keep = true;
    }
    text
}

/// A missing value (`value == null`): prints as an empty scalar.
fn stringify_null_value(ctx: &mut Ctx<'_>) -> String {
    let _ = ctx;
    String::new()
}

fn new_ctx(opts: &StringifyOptions) -> Ctx<'_> {
    Ctx {
        opts,
        indent: String::new(),
        indent_step: " ".repeat(opts.indent),
        in_flow: None,
        implicit_key: false,
        indent_at_start: None,
        all_null_values: false,
        actual_string: false,
        force_block_indent: false,
    }
}

/// `stringifyDocument` for a document without directives.
fn stringify_document(doc: &Document, opts: &StringifyOptions) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut ctx = new_ctx(opts);
    if let Some(cb) = &doc.comment_before {
        lines.push(indent_comment(&comment_string(cb), ""));
        lines.push(String::new());
    }
    let mut chomp_keep = false;
    let mut content_comment: Option<String> = None;
    match &doc.contents {
        Some(contents) => {
            if let Some(cb) = &contents.comment_before {
                lines.push(indent_comment(&comment_string(cb), ""));
            }
            ctx.force_block_indent = doc.comment.is_some();
            content_comment = contents.comment.clone();
            let mut flags = Flags::default();
            let mut body = stringify_node(contents, &mut ctx, &mut flags);
            if flags.comment_done {
                content_comment = None;
            }
            if flags.chomp_keep && content_comment.is_none() {
                chomp_keep = true;
            }
            if let Some(cc) = &content_comment {
                body.push_str(&line_comment(&body, "", &comment_string(cc)));
            }
            lines.push(body);
        }
        None => lines.push(stringify_node(
            &Node::from_scalar_value(ScalarValue::Null),
            &mut ctx,
            &mut Flags::default(),
        )),
    }
    if let Some(dc) = &doc.comment {
        let mut dc = dc.clone();
        if chomp_keep {
            dc = dc.trim_start_matches('\n').to_string();
        }
        if !dc.is_empty() {
            if (!chomp_keep || content_comment.is_some())
                && lines.last().is_some_and(|l| !l.is_empty())
            {
                lines.push(String::new());
            }
            lines.push(indent_comment(&comment_string(&dc), ""));
        }
    }
    format!("{}\n", lines.join("\n"))
}

/// Stringifies a JSON value with the library's default options (`YAML.stringify(value)`).
pub fn stringify(value: &Value) -> String {
    stringify_with(value, &StringifyOptions::default())
}

/// Stringifies a JSON value (`YAML.stringify(value, options)`).
pub fn stringify_with(value: &Value, options: &StringifyOptions) -> String {
    let doc = Document {
        contents: Some(Node::from_value(value)),
        comment_before: None,
        comment: None,
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    stringify_document(&doc, options)
}

// ---------------------------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------------------------

/// A fault found while parsing, with byte offsets into the source.
struct Fault {
    code: &'static str,
    text: String,
    start: usize,
    end: usize,
}

type Res<T> = Result<T, Fault>;

fn fail<T>(code: &'static str, text: &str, start: usize, end: usize) -> Res<T> {
    Err(Fault {
        code,
        text: text.to_string(),
        start,
        end,
    })
}

/// What introduced the node that is being parsed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Intro {
    Root,
    MapValue,
    SeqItem,
    ExplicitKey,
    ExplicitValue,
}

enum GapItem {
    Blank,
    Comment(String),
}

/// What lies between two tokens: comments, blank lines and the next content.
struct Gap {
    newline: bool,
    eol_comment: Option<String>,
    own: Vec<GapItem>,
    content: Option<usize>,
    first_line_end: usize,
    tab: Option<usize>,
}

/// Comment and blank-line information for the next node (the library's `resolveProps`).
#[derive(Default, Clone)]
struct Carry {
    comment: Option<String>,
    space: bool,
}

#[derive(Default)]
struct Props {
    anchor: Option<String>,
    tag: Option<String>,
    start: Option<usize>,
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    i: usize,
    carry: Carry,
    warnings: Vec<Fault>,
}

fn comment_text(raw: &str) -> String {
    let text = raw.strip_suffix('\r').unwrap_or(raw);
    if text.is_empty() {
        " ".to_string()
    } else {
        text.to_string()
    }
}

/// `resolveProps`: the comment and blank-line marker that precede a node.
fn carry_from(own: &[GapItem], eol: Option<String>, after_indicator: bool) -> Carry {
    let mut comment = eol.unwrap_or_default();
    let mut sep = String::new();
    let mut space = false;
    let mut at_newline = true;
    if after_indicator {
        sep.push('\n');
    }
    for item in own {
        match item {
            GapItem::Blank => {
                if at_newline {
                    if comment.is_empty() {
                        space = true;
                    } else {
                        comment.push('\n');
                    }
                }
                at_newline = true;
            }
            GapItem::Comment(text) => {
                if comment.is_empty() {
                    comment = text.clone();
                } else {
                    comment.push_str(&sep);
                    comment.push_str(text);
                }
                sep.clear();
                sep.push('\n');
                at_newline = true;
            }
        }
    }
    Carry {
        comment: if comment.is_empty() {
            None
        } else {
            Some(comment)
        },
        space,
    }
}

fn is_flow_indicator(c: u8) -> bool {
    matches!(c, b',' | b'[' | b']' | b'{' | b'}')
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Parser<'a> {
        Parser {
            src,
            b: src.as_bytes(),
            i: 0,
            carry: Carry::default(),
            warnings: Vec::new(),
        }
    }

    fn at(&self, k: usize) -> Option<u8> {
        self.b.get(k).copied()
    }

    fn is_ws(&self, k: usize) -> bool {
        matches!(self.at(k), Some(b' ' | b'\t'))
    }

    fn is_eol(&self, k: usize) -> bool {
        match self.at(k) {
            None | Some(b'\n') => true,
            Some(b'\r') => self.at(k + 1) == Some(b'\n'),
            _ => false,
        }
    }

    fn line_start(&self, pos: usize) -> usize {
        self.b[..pos.min(self.b.len())]
            .iter()
            .rposition(|&c| c == b'\n')
            .map_or(0, |p| p + 1)
    }

    fn col(&self, pos: usize) -> usize {
        pos - self.line_start(pos)
    }

    /// End of the text of the line holding `pos` (before `\r\n` or `\n`).
    fn text_end(&self, pos: usize) -> usize {
        let mut p = pos;
        while p < self.b.len() && self.b[p] != b'\n' {
            p += 1;
        }
        if p > pos && self.b[p - 1] == b'\r' && p < self.b.len() {
            p - 1
        } else {
            p
        }
    }

    fn after_newline(&self, p: usize) -> usize {
        match self.at(p) {
            Some(b'\r') => p + 2,
            Some(b'\n') => p + 1,
            _ => p,
        }
    }

    /// True when `pos` is followed by whitespace, a line end or the end of the text.
    fn blank_after(&self, pos: usize) -> bool {
        self.at(pos)
            .is_none_or(|c| c == b' ' || c == b'\t' || self.is_eol(pos))
    }

    fn doc_marker_at(&self, pos: usize) -> Option<&'static str> {
        if self.col(pos) != 0 {
            return None;
        }
        let rest = &self.b[pos..];
        ["---", "..."]
            .into_iter()
            .find(|marker| rest.starts_with(marker.as_bytes()) && self.blank_after(pos + 3))
    }

    fn is_indicator(&self, pos: usize, ch: u8) -> bool {
        self.at(pos) == Some(ch) && self.blank_after(pos + 1)
    }

    /// Skips white space, comments and line breaks up to the next content.
    fn skip_gap(&mut self) -> Res<Gap> {
        let mut gap = Gap {
            newline: false,
            eol_comment: None,
            own: Vec::new(),
            content: None,
            first_line_end: self.i,
            tab: None,
        };
        let mut p = self.i;
        while self.is_ws(p) {
            p += 1;
        }
        if self.at(p) == Some(b'#') {
            if p == self.i
                && p > 0
                && self
                    .at(p - 1)
                    .is_some_and(|c| c != b'\n' && c != b' ' && c != b'\t')
            {
                return fail(
                    "MISSING_CHAR",
                    "Comments must be separated from other tokens by white space characters",
                    p,
                    p + 1,
                );
            }
            let end = self.text_end(p);
            gap.eol_comment = Some(comment_text(&self.src[p + 1..end]));
            p = end;
        }
        if !self.is_eol(p) {
            gap.content = Some(p);
            gap.first_line_end = p;
            self.i = p;
            return Ok(gap);
        }
        gap.first_line_end = p;
        if self.at(p).is_none() {
            self.i = p;
            return Ok(gap);
        }
        gap.newline = true;
        loop {
            p = self.after_newline(p);
            if p >= self.b.len() {
                self.i = self.b.len();
                return Ok(gap);
            }
            let mut q = p;
            let mut tab = None;
            while self.is_ws(q) {
                if self.at(q) == Some(b'\t') && tab.is_none() {
                    tab = Some(q);
                }
                q += 1;
            }
            if self.is_eol(q) {
                gap.own.push(GapItem::Blank);
                if self.at(q).is_none() {
                    self.i = q;
                    return Ok(gap);
                }
                p = q;
                continue;
            }
            if self.at(q) == Some(b'#') {
                let end = self.text_end(q);
                gap.own
                    .push(GapItem::Comment(comment_text(&self.src[q + 1..end])));
                p = end;
                continue;
            }
            gap.content = Some(q);
            gap.tab = tab;
            self.i = q;
            return Ok(gap);
        }
    }

    /// Reads a comment that follows the current token on its line, if any.
    fn take_eol_comment(&mut self) -> Res<Option<String>> {
        let mut p = self.i;
        while self.is_ws(p) {
            p += 1;
        }
        if self.at(p) == Some(b'#') {
            if p == self.i && p > 0 {
                return fail(
                    "MISSING_CHAR",
                    "Comments must be separated from other tokens by white space characters",
                    p,
                    p + 1,
                );
            }
            let end = self.text_end(p);
            let text = comment_text(&self.src[p + 1..end]);
            self.i = end;
            return Ok(Some(text));
        }
        Ok(None)
    }

    fn take_carry(&mut self) -> Carry {
        std::mem::take(&mut self.carry)
    }

    // ----- properties -----

    fn parse_props(&mut self, flow: bool) -> Res<Props> {
        let mut props = Props::default();
        loop {
            let p = self.i;
            match self.at(p) {
                Some(b'&') => {
                    if props.anchor.is_some() {
                        return fail(
                            "MULTIPLE_ANCHORS",
                            "A node can have at most one anchor",
                            p,
                            p + 1,
                        );
                    }
                    let end = self.prop_end(p + 1, true);
                    if end == p + 1 {
                        return fail("BAD_ALIAS", "Alias cannot be an empty string", p, p + 1);
                    }
                    props.anchor = Some(self.src[p + 1..end].to_string());
                    props.start.get_or_insert(p);
                    self.i = end;
                }
                Some(b'!') => {
                    if props.tag.is_some() {
                        return fail("MULTIPLE_TAGS", "A node can have at most one tag", p, p + 1);
                    }
                    let mut end = self.prop_end(p + 1, flow);
                    if let Some(quote) = self.src[p..end].find('"') {
                        end = p + quote;
                    }
                    let raw = &self.src[p..end];
                    let tag = if let Some(rest) = raw.strip_prefix("!!") {
                        format!("tag:yaml.org,2002:{rest}")
                    } else if raw.starts_with("!<") && raw.ends_with('>') && raw.len() >= 3 {
                        raw[2..raw.len() - 1].to_string()
                    } else {
                        raw.to_string()
                    };
                    props.tag = Some(tag);
                    props.start.get_or_insert(p);
                    self.i = end;
                }
                _ => break,
            }
            if !self.is_ws(self.i)
                && !self.is_eol(self.i)
                && !(flow && self.at(self.i).is_some_and(is_flow_indicator))
            {
                return fail(
                    "MISSING_CHAR",
                    "Tags and anchors must be separated from the next token by white space",
                    self.i,
                    self.i + 1,
                );
            }
            while self.is_ws(self.i) {
                self.i += 1;
            }
        }
        Ok(props)
    }

    fn prop_end(&self, from: usize, flow: bool) -> usize {
        let mut p = from;
        while let Some(c) = self.at(p) {
            if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || (flow && is_flow_indicator(c))
            {
                break;
            }
            p += 1;
        }
        p
    }

    // ----- scalars -----

    /// Applies an explicit tag to a resolved scalar; unresolved tags become warnings.
    fn tag_scalar(&mut self, mut scalar: Scalar, text: &str, tag: &str, at: usize) -> Scalar {
        let resolved = resolve_plain(text);
        let kind_ok = match tag {
            "tag:yaml.org,2002:str" | "!" => {
                scalar.value = ScalarValue::Str(text.to_string());
                true
            }
            "tag:yaml.org,2002:null" => matches!(resolved.value, ScalarValue::Null),
            "tag:yaml.org,2002:bool" => matches!(resolved.value, ScalarValue::Bool(_)),
            "tag:yaml.org,2002:int" => {
                matches!(resolved.value, ScalarValue::Num(n) if n.is_finite())
                    && float_shape_free(text)
            }
            "tag:yaml.org,2002:float" => {
                matches!(resolved.value, ScalarValue::Num(_)) && !float_shape_free(text)
                    || is_special_float(text)
            }
            _ => false,
        };
        if kind_ok {
            if tag != "tag:yaml.org,2002:str" && tag != "!" {
                scalar.value = resolved.value;
                scalar.source = resolved.source;
                scalar.format = resolved.format;
                scalar.min_fraction_digits = resolved.min_fraction_digits;
            }
        } else {
            scalar.value = ScalarValue::Str(text.to_string());
            self.warnings.push(Fault {
                code: "TAG_RESOLVE_FAILED",
                text: format!("Unresolved tag: {tag}"),
                start: at,
                end: at + 1,
            });
        }
        scalar
    }

    /// Scans one line of a plain scalar from `from`; returns the end of its last non-blank
    /// character.
    fn scan_plain_line(&self, from: usize, flow: bool) -> usize {
        let mut p = from;
        let mut last = from;
        while let Some(c) = self.at(p) {
            if self.is_eol(p) {
                break;
            }
            if c == b':' {
                let next = self.at(p + 1);
                if next.is_none_or(|n| n == b' ' || n == b'\t' || n == b'\n' || n == b'\r')
                    || (flow && next.is_some_and(is_flow_indicator))
                {
                    break;
                }
            }
            if flow && is_flow_indicator(c) {
                break;
            }
            if c == b'#' && p > from && matches!(self.at(p - 1), Some(b' ' | b'\t')) {
                break;
            }
            if c != b' ' && c != b'\t' {
                last = p + 1;
            }
            p += 1;
        }
        last
    }

    /// Parses a plain scalar (self.i at its first character). Returns the folded text and
    /// whether it spans lines.
    fn scan_plain(&mut self, parent_indent: isize, flow: bool) -> (String, bool) {
        let start = self.i;
        let mut end = self.scan_plain_line(start, flow);
        let mut out = self.src[start..end].to_string();
        let mut multiline = false;
        self.i = end;
        'outer: loop {
            let mut p = end;
            while self.is_ws(p) {
                p += 1;
            }
            if !self.is_eol(p) || self.at(p).is_none() {
                break;
            }
            let mut blanks = 0usize;
            let mut q = p;
            loop {
                q = self.after_newline(q);
                if q >= self.b.len() {
                    break 'outer;
                }
                let mut r = q;
                while self.is_ws(r) {
                    r += 1;
                }
                if self.is_eol(r) {
                    if self.at(r).is_none() {
                        break 'outer;
                    }
                    blanks += 1;
                    q = r;
                    continue;
                }
                if self.at(r) == Some(b'#') || self.doc_marker_at(r).is_some() {
                    break 'outer;
                }
                if !flow && (r - q) as isize <= parent_indent {
                    break 'outer;
                }
                let e = self.scan_plain_line(r, flow);
                if e == r {
                    break 'outer;
                }
                if blanks > 0 {
                    out.push_str(&"\n".repeat(blanks));
                } else {
                    out.push(' ');
                }
                out.push_str(&self.src[r..e]);
                multiline = true;
                end = e;
                self.i = e;
                continue 'outer;
            }
        }
        (out, multiline)
    }

    fn scan_quoted(&mut self, quote: u8) -> Res<(String, bool)> {
        let open = self.i;
        let mut p = open + 1;
        let mut out = String::new();
        let mut keep = 0usize;
        let mut multiline = false;
        loop {
            let Some(c) = self.at(p) else {
                let end = self.b.len();
                let text = if quote == b'"' {
                    "Missing closing \"quote"
                } else {
                    "Missing closing 'quote"
                };
                return fail("MISSING_CHAR", text, end, end + 1);
            };
            if c == quote {
                if quote == b'\'' && self.at(p + 1) == Some(b'\'') {
                    out.push('\'');
                    keep = out.len();
                    p += 2;
                    continue;
                }
                self.i = p + 1;
                return Ok((out, multiline));
            }
            if c == b'\\' && quote == b'"' {
                let Some(next) = self.at(p + 1) else {
                    let end = self.b.len();
                    return fail("MISSING_CHAR", "Missing closing \"quote", end, end + 1);
                };
                if next == b'\n' || (next == b'\r' && self.at(p + 2) == Some(b'\n')) {
                    p = self.after_newline(p + 1);
                    while self.is_ws(p) {
                        p += 1;
                    }
                    multiline = true;
                    continue;
                }
                let simple = match next {
                    b'0' => Some('\0'),
                    b'a' => Some('\u{7}'),
                    b'b' => Some('\u{8}'),
                    b't' | b'\t' => Some('\t'),
                    b'n' => Some('\n'),
                    b'v' => Some('\u{b}'),
                    b'f' => Some('\u{c}'),
                    b'r' => Some('\r'),
                    b'e' => Some('\u{1b}'),
                    b' ' => Some(' '),
                    b'"' => Some('"'),
                    b'/' => Some('/'),
                    b'\\' => Some('\\'),
                    b'N' => Some('\u{85}'),
                    b'_' => Some('\u{a0}'),
                    b'L' => Some('\u{2028}'),
                    b'P' => Some('\u{2029}'),
                    _ => None,
                };
                if let Some(ch) = simple {
                    out.push(ch);
                    keep = out.len();
                    p += 2;
                    continue;
                }
                let digits = match next {
                    b'x' => 2,
                    b'u' => 4,
                    b'U' => 8,
                    _ => 0,
                };
                let hex = self
                    .src
                    .get(p + 2..p + 2 + digits)
                    .filter(|h| digits > 0 && h.chars().all(|d| d.is_ascii_hexdigit()));
                let ch = hex
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .and_then(char::from_u32);
                match ch {
                    Some(ch) => {
                        out.push(ch);
                        keep = out.len();
                        p += 2 + digits;
                        continue;
                    }
                    None => {
                        let bad = self.src[p..].chars().take(2).collect::<String>();
                        return fail(
                            "BAD_DQ_ESCAPE",
                            &format!("Invalid escape sequence {bad}"),
                            p,
                            p + 1,
                        );
                    }
                }
            }
            if c == b'\n' || (c == b'\r' && self.at(p + 1) == Some(b'\n')) {
                while out.len() > keep && out.ends_with([' ', '\t']) {
                    out.pop();
                }
                multiline = true;
                let mut blanks = 0usize;
                p = self.after_newline(p);
                loop {
                    while self.is_ws(p) {
                        p += 1;
                    }
                    if self.is_eol(p) && self.at(p).is_some() {
                        blanks += 1;
                        p = self.after_newline(p);
                    } else {
                        break;
                    }
                }
                if blanks > 0 {
                    out.push_str(&"\n".repeat(blanks));
                } else {
                    out.push(' ');
                }
                keep = out.len();
                continue;
            }
            let ch_len = self.src[p..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&self.src[p..p + ch_len]);
            p += ch_len;
        }
    }

    /// Parses a block scalar; self.i at `|` or `>`. `parent_indent` is the indentation of the
    /// enclosing collection.
    fn parse_block_scalar(
        &mut self,
        parent_indent: isize,
    ) -> Res<(String, ScalarStyle, Option<String>)> {
        let literal = self.b[self.i] == b'|';
        let style = if literal {
            ScalarStyle::BlockLiteral
        } else {
            ScalarStyle::BlockFolded
        };
        let mut p = self.i + 1;
        let mut explicit: Option<usize> = None;
        let mut chomp = '\0';
        for _ in 0..2 {
            match self.at(p) {
                Some(d @ b'1'..=b'9') if explicit.is_none() => {
                    explicit = Some(usize::from(d - b'0'));
                    p += 1;
                }
                Some(b'+') if chomp == '\0' => {
                    chomp = '+';
                    p += 1;
                }
                Some(b'-') if chomp == '\0' => {
                    chomp = '-';
                    p += 1;
                }
                _ => break,
            }
        }
        while self.is_ws(p) {
            p += 1;
        }
        let mut comment = None;
        if self.at(p) == Some(b'#') {
            let end = self.text_end(p);
            comment = Some(comment_text(&self.src[p + 1..end]));
            p = end;
        } else if !self.is_eol(p) {
            return fail(
                "UNEXPECTED_TOKEN",
                "Block scalar header includes extra characters",
                p,
                p + 1,
            );
        }
        let mut lines: Vec<(usize, usize)> = Vec::new();
        let mut cursor = self.after_newline(p);
        let base = parent_indent.max(0) as usize;
        let mut content_indent = explicit.map(|d| if parent_indent < 0 { d } else { base + d });
        let mut text_end_pos = cursor.min(self.b.len());
        let mut leading_blank_max = 0usize;
        let mut end_of_scalar = cursor.min(self.b.len());
        // Leading blank lines do not fix the indentation; the first content line does.
        while cursor < self.b.len() {
            let mut q = cursor;
            while self.at(q) == Some(b' ') {
                q += 1;
            }
            let indent = q - cursor;
            let blank = {
                let mut r = q;
                while self.is_ws(r) {
                    r += 1;
                }
                self.is_eol(r)
            };
            if blank {
                if content_indent.is_none() {
                    leading_blank_max = leading_blank_max.max(self.text_end(cursor) - cursor);
                }
                let line_end = self.text_end(cursor);
                lines.push((cursor, line_end));
                end_of_scalar = self.after_newline(self.line_break_pos(cursor));
                cursor = end_of_scalar;
                text_end_pos = cursor;
                continue;
            }
            let required = match content_indent {
                Some(ci) => ci,
                None => {
                    if (indent as isize) <= parent_indent {
                        break;
                    }
                    if leading_blank_max > indent {
                        return fail(
                            "MISSING_CHAR",
                            "Block scalars with more-indented leading empty lines must use an \
                             explicit indentation indicator",
                            q,
                            q + 1,
                        );
                    }
                    content_indent = Some(indent);
                    indent
                }
            };
            if indent < required
                || (parent_indent < 0 && indent == 0 && self.doc_marker_at(cursor).is_some())
            {
                break;
            }
            let line_end = self.text_end(cursor);
            lines.push((cursor, line_end));
            end_of_scalar = self.after_newline(self.line_break_pos(cursor));
            cursor = end_of_scalar;
            text_end_pos = cursor;
        }
        let indent = content_indent.unwrap_or(0);
        let mut rows: Vec<String> = Vec::new();
        let blank_line = |text: &str| text.chars().all(|c| c == ' ' || c == '\t');
        for (index, &(from, to)) in lines.iter().enumerate() {
            let line = &self.src[from..to];
            let cut = line
                .char_indices()
                .nth(indent)
                .map_or(line.len(), |(i, _)| i);
            // A last line without a line break that is only indentation is not a line.
            let unterminated_tail = index + 1 == lines.len()
                && to == self.b.len()
                && blank_line(line)
                && line.chars().count() <= indent;
            if unterminated_tail {
                continue;
            }
            let text = if content_indent.is_none()
                || !(line.chars().take(indent).all(|c| c == ' ') && line.chars().count() >= indent)
            {
                ""
            } else {
                &line[cut..]
            };
            rows.push(text.to_string());
        }
        let mut trailing = 0usize;
        while rows.last().is_some_and(|r| r.is_empty()) {
            rows.pop();
            trailing += 1;
        }
        let body = if literal {
            rows.join("\n")
        } else {
            fold_block_rows(&rows)
        };
        let has_content = !rows.is_empty();
        let value = match chomp {
            '-' => body,
            '+' => {
                let mut v = body;
                if has_content {
                    v.push('\n');
                }
                v.push_str(&"\n".repeat(trailing));
                v
            }
            _ => {
                let mut v = body;
                if has_content {
                    v.push('\n');
                }
                v
            }
        };
        self.i = if lines.is_empty() {
            p
        } else {
            end_of_scalar.min(self.b.len())
        };
        if !lines.is_empty() {
            // Stay on the line break that ended the scalar so the caller sees the next line.
            let mut back = self.i;
            if back > 0 && self.b[back - 1] == b'\n' {
                back -= 1;
                if back > 0 && self.b[back - 1] == b'\r' {
                    back -= 1;
                }
            }
            self.i = back;
        }
        let _ = text_end_pos;
        Ok((value, style, comment))
    }

    /// True when the text after a `-` indicator on its line is the start of a block mapping
    /// (an implicit key followed by `:`).
    fn item_is_mapping(&self, from: usize) -> bool {
        let mut p = from;
        while self.is_ws(p) {
            p += 1;
        }
        if let Some(q @ (b'"' | b'\'')) = self.at(p) {
            p += 1;
            while self.at(p).is_some_and(|c| c != q) && !self.is_eol(p) {
                p += 1;
            }
            p += 1;
        }
        while !self.is_eol(p) {
            if self.at(p) == Some(b'#') && p > 0 && self.is_ws(p - 1) {
                return false;
            }
            if self.at(p) == Some(b':') && self.blank_after(p + 1) {
                return true;
            }
            p += 1;
        }
        false
    }

    fn line_break_pos(&self, from: usize) -> usize {
        let mut p = from;
        while p < self.b.len() && self.b[p] != b'\n' {
            p += 1;
        }
        p
    }

    // ----- nodes -----

    fn empty_node(&mut self, comment: Option<String>) -> Node {
        let carry = self.take_carry();
        let mut node = Node::from_scalar_value(ScalarValue::Null);
        if let Kind::Scalar(s) = &mut node.kind {
            s.source = Some(String::new());
            s.style = Some(ScalarStyle::Plain);
        }
        node.comment = comment;
        node.comment_before = carry.comment;
        node.space_before = carry.space;
        node
    }

    fn apply_props(&mut self, node: &mut Node, props: &Props, at: usize) {
        node.anchor = props.anchor.clone();
        if let Some(tag) = &props.tag {
            node.tag = Some(tag.clone());
            match &mut node.kind {
                Kind::Scalar(scalar) => {
                    let text = match (&scalar.value, scalar.style) {
                        (ScalarValue::Str(s), Some(ScalarStyle::Plain) | None) => {
                            scalar.source.clone().unwrap_or_else(|| s.clone())
                        }
                        (ScalarValue::Str(s), _) => s.clone(),
                        _ => scalar.source.clone().unwrap_or_default(),
                    };
                    let original = scalar.clone();
                    let source_text = self.scalar_source_text(&original, &text);
                    *scalar = self.tag_scalar(original, &source_text, tag, at);
                }
                Kind::Map(_) if tag == "tag:yaml.org,2002:map" => {}
                Kind::Seq(_) if tag == "tag:yaml.org,2002:seq" => {}
                Kind::Map(_) | Kind::Seq(_) => {
                    self.warnings.push(Fault {
                        code: "TAG_RESOLVE_FAILED",
                        text: format!("Unresolved tag: {tag}"),
                        start: at,
                        end: at + 1,
                    });
                }
                Kind::Alias(_) => {}
            }
        }
    }

    /// The text a scalar was written as, for tag resolution.
    fn scalar_source_text(&self, scalar: &Scalar, fallback: &str) -> String {
        match &scalar.value {
            ScalarValue::Str(s) => s.clone(),
            ScalarValue::Null | ScalarValue::Bool(_) => scalar.source.clone().unwrap_or_default(),
            ScalarValue::Num(_) => scalar
                .source
                .clone()
                .unwrap_or_else(|| fallback.to_string()),
        }
    }

    /// Parses a node of a block context. `parent_indent` is the indentation of the enclosing
    /// collection; the node must be indented deeper (or be a sequence at the same indentation
    /// as a mapping key).
    fn parse_block_value(&mut self, parent_indent: isize, intro: Intro) -> Res<Option<Node>> {
        let indicator_end = self.i;
        let gap = self.skip_gap()?;
        let Some(content) = gap.content else {
            let node = self.empty_node(gap.eol_comment.clone());
            return Ok(Some(node)).map(|n| n.filter(|_| intro != Intro::Root));
        };
        let same_line = !gap.newline;
        let mut content = content;
        let mut gap = gap;
        if !same_line {
            let c = self.col(content) as isize;
            let seq_ok =
                intro == Intro::MapValue && c == parent_indent && self.is_indicator(content, b'-');
            if self.doc_marker_at(content).is_some() || (c <= parent_indent && !seq_ok) {
                self.i = gap.first_line_end;
                let node = self.empty_node(gap.eol_comment.clone());
                return Ok(Some(node));
            }
            if let Some(tab) = gap.tab {
                return fail(
                    "TAB_AS_INDENT",
                    "Tabs are not allowed as indentation",
                    tab,
                    tab + 1,
                );
            }
            self.carry = carry_from(&gap.own, gap.eol_comment.clone(), true);
        } else {
            self.carry = Carry::default();
        }
        let _ = indicator_end;
        // Properties may sit on their own line, with the node below.
        let mut props = self.parse_props(false)?;
        if props.start.is_some() && (self.is_eol(self.i) || self.at(self.i) == Some(b'#')) {
            let gap2 = self.skip_gap()?;
            let Some(content2) = gap2.content else {
                let mut node = self.empty_node(None);
                self.apply_props(&mut node, &props, props.start.unwrap_or(0));
                return Ok(Some(node));
            };
            let c = self.col(content2) as isize;
            let seq_ok =
                intro == Intro::MapValue && c == parent_indent && self.is_indicator(content2, b'-');
            if self.doc_marker_at(content2).is_some() || (c <= parent_indent && !seq_ok) {
                self.i = gap2.first_line_end;
                let mut node = self.empty_node(None);
                self.apply_props(&mut node, &props, props.start.unwrap_or(0));
                return Ok(Some(node));
            }
            if let Some(tab) = gap2.tab {
                return fail(
                    "TAB_AS_INDENT",
                    "Tabs are not allowed as indentation",
                    tab,
                    tab + 1,
                );
            }
            let more = self.parse_props(false)?;
            if more.anchor.is_some() && props.anchor.is_none() {
                props.anchor = more.anchor;
            }
            if more.tag.is_some() && props.tag.is_none() {
                props.tag = more.tag;
            }
            content = self.i;
            gap = gap2;
            let _ = &gap;
            return self.parse_block_content(parent_indent, intro, false, props, content, true);
        }
        content = self.i.max(content);
        self.parse_block_content(parent_indent, intro, same_line, props, content, false)
    }

    /// Parses what starts at `self.i` once properties are read. `props_on_own_line` tells that
    /// the properties belong to the node and not to a key.
    fn parse_block_content(
        &mut self,
        parent_indent: isize,
        intro: Intro,
        same_line: bool,
        props: Props,
        _content: usize,
        props_on_own_line: bool,
    ) -> Res<Option<Node>> {
        let p = self.i;
        let ch = self.at(p);
        let start_col_pos = props.start.unwrap_or(p);
        let compact_ok = intro != Intro::MapValue;
        let key_props_here = props.start.is_some() && !props_on_own_line;
        // Block collections and block scalars.
        if ch == Some(b'-') && self.blank_after(p + 1) {
            if same_line && !compact_ok {
                return fail(
                    "UNEXPECTED_TOKEN",
                    "Unexpected block-seq-ind on same line with key",
                    p,
                    p + 1,
                );
            }
            let indent = self.col(p);
            let mut node = self.parse_block_seq(indent as isize)?;
            let carry = self.take_carry();
            node.comment_before = carry.comment.or(node.comment_before.take());
            node.space_before = carry.space || node.space_before;
            self.apply_props(&mut node, &props, start_col_pos);
            return Ok(Some(node));
        }
        if (ch == Some(b'?') && self.blank_after(p + 1))
            || (ch == Some(b':') && self.blank_after(p + 1))
        {
            if same_line && intro == Intro::MapValue {
                return fail(
                    "BLOCK_AS_IMPLICIT_KEY",
                    "Nested mappings are not allowed in compact mappings",
                    p,
                    p + 1,
                );
            }
            let indent = self.col(start_col_pos.min(p));
            let mut node = self.parse_block_map(indent as isize, None)?;
            let carry = self.take_carry();
            node.comment_before = carry.comment.or(node.comment_before.take());
            node.space_before = carry.space || node.space_before;
            self.apply_props(&mut node, &props, start_col_pos);
            return Ok(Some(node));
        }
        if ch == Some(b'|') || ch == Some(b'>') {
            let (text, style, comment) = self.parse_block_scalar(parent_indent)?;
            let carry = self.take_carry();
            let mut node = Node::from_scalar_value(ScalarValue::Str(text));
            if let Kind::Scalar(s) = &mut node.kind {
                s.style = Some(style);
            }
            node.comment = comment;
            node.comment_before = carry.comment;
            node.space_before = carry.space;
            self.apply_props(&mut node, &props, start_col_pos);
            return Ok(Some(node));
        }
        // A scalar, alias or flow collection, which may be the key of a block mapping.
        let cand_start = p;
        let (mut node, multiline, json_like) = self.parse_candidate(parent_indent, false)?;
        let after = self.i;
        let mut q = after;
        while self.is_ws(q) {
            q += 1;
        }
        let is_key = self.at(q) == Some(b':') && (self.blank_after(q + 1) || json_like && false);
        if is_key {
            if same_line && intro == Intro::MapValue {
                return fail(
                    "BLOCK_AS_IMPLICIT_KEY",
                    "Nested mappings are not allowed in compact mappings",
                    cand_start,
                    cand_start + 1,
                );
            }
            if multiline {
                return fail(
                    "MULTILINE_IMPLICIT_KEY",
                    "Implicit keys need to be on a single line",
                    cand_start,
                    self.i,
                );
            }
            let indent = self.col(start_col_pos);
            if key_props_here {
                let tag_pos = start_col_pos;
                self.apply_props(&mut node, &props, tag_pos);
            }
            let carry = self.take_carry();
            let mut map = self.parse_block_map(indent as isize, Some(node))?;
            map.comment_before = carry.comment.or(map.comment_before.take());
            map.space_before = carry.space || map.space_before;
            if !key_props_here {
                self.apply_props(&mut map, &props, start_col_pos);
            }
            return Ok(Some(map));
        }
        let carry = self.take_carry();
        node.comment_before = carry.comment;
        node.space_before = carry.space;
        self.apply_props(&mut node, &props, start_col_pos);
        // Whatever follows on the line must be a comment.
        if let Some(comment) = self.take_eol_comment()? {
            node.comment = Some(comment);
        } else {
            let mut r = self.i;
            while self.is_ws(r) {
                r += 1;
            }
            if !self.is_eol(r) {
                return self.unexpected_token(r);
            }
        }
        Ok(Some(node))
    }

    fn unexpected_token<T>(&self, at: usize) -> Res<T> {
        match self.at(at) {
            Some(b']') => fail(
                "UNEXPECTED_TOKEN",
                "Unexpected flow-seq-end token in YAML stream: \"]\"",
                at,
                at + 1,
            ),
            Some(b'}') => fail(
                "UNEXPECTED_TOKEN",
                "Unexpected flow-map-end token in YAML stream: \"}\"",
                at,
                at + 1,
            ),
            _ => {
                let end = self.scan_plain_line(at, false).max(at + 1);
                fail("UNEXPECTED_TOKEN", "Unexpected scalar at node end", at, end)
            }
        }
    }

    /// Parses a flow collection, quoted scalar, alias or plain scalar. Returns the node,
    /// whether it spans several lines and whether it is a JSON-like (quoted or flow) node.
    fn parse_candidate(&mut self, parent_indent: isize, flow: bool) -> Res<(Node, bool, bool)> {
        let p = self.i;
        match self.at(p) {
            Some(b'[' | b'{') => {
                let before_line = self.line_start(p);
                let node = self.parse_flow_collection(parent_indent)?;
                let multiline = self.line_start(self.i.saturating_sub(1)) != before_line;
                Ok((node, multiline, true))
            }
            Some(q @ (b'"' | b'\'')) => {
                let (text, multiline) = self.scan_quoted(q)?;
                let mut node = Node::from_scalar_value(ScalarValue::Str(text));
                if let Kind::Scalar(s) = &mut node.kind {
                    s.style = Some(if q == b'"' {
                        ScalarStyle::QuoteDouble
                    } else {
                        ScalarStyle::QuoteSingle
                    });
                }
                Ok((node, multiline, true))
            }
            Some(b'*') => {
                let end = self.prop_end(p + 1, flow);
                let name = self.src[p + 1..end].to_string();
                self.i = end;
                Ok((Node::new(Kind::Alias(name)), false, false))
            }
            Some(b'@' | b'`' | b'%') => {
                let c = char::from(self.b[p]);
                fail(
                    "BAD_SCALAR_START",
                    &format!("Plain value cannot start with reserved character {c}"),
                    p,
                    p + 1,
                )
            }
            Some(b',') if !flow => {
                let c = char::from(self.b[p]);
                fail(
                    "BAD_SCALAR_START",
                    &format!("Plain value cannot start with reserved character {c}"),
                    p,
                    p + 1,
                )
            }
            Some(b']') | Some(b'}') if !flow => self.unexpected_token(p),
            _ => {
                let (text, multiline) = self.scan_plain(parent_indent, flow);
                let scalar = resolve_plain(&text);
                Ok((Node::new(Kind::Scalar(scalar)), multiline, false))
            }
        }
    }

    // ----- block collections -----

    fn parse_block_seq(&mut self, indent: isize) -> Res<Node> {
        let mut items: Vec<Node> = Vec::new();
        let mut first = true;
        loop {
            let p = self.i;
            let entry_carry = if first {
                Carry::default()
            } else {
                self.take_carry()
            };
            self.i = p + 1;
            let outer = self.take_carry();
            self.carry = if first { outer } else { entry_carry };
            let item = self.parse_block_value(indent, Intro::SeqItem)?;
            let node = match item {
                Some(n) => n,
                None => self.empty_node(None),
            };
            items.push(node);
            first = false;
            let gap = self.skip_gap()?;
            let Some(content) = gap.content else { break };
            let c = self.col(content) as isize;
            if self.doc_marker_at(content).is_some() || c < indent {
                self.i = gap.first_line_end;
                break;
            }
            if c == indent && self.is_indicator(content, b'-') {
                if let Some(tab) = gap.tab {
                    return fail(
                        "TAB_AS_INDENT",
                        "Tabs are not allowed as indentation",
                        tab,
                        tab + 1,
                    );
                }
                self.carry = carry_from(&gap.own, gap.eol_comment.clone(), false);
                self.i = content;
                continue;
            }
            if c > indent {
                let line = self.line_start(content);
                return fail(
                    "BAD_INDENT",
                    "All sequence items must start at the same column",
                    line,
                    line + 1,
                );
            }
            // Same indentation but not an item: the parent mapping continues.
            self.i = gap.first_line_end;
            break;
        }
        Ok(Node::new(Kind::Seq(SeqNode { items, flow: false })))
    }

    fn parse_block_map(&mut self, indent: isize, first_key: Option<Node>) -> Res<Node> {
        let mut items: Vec<Pair> = Vec::new();
        let mut pending = first_key;
        let mut first = true;
        loop {
            let entry_carry = if first {
                Carry::default()
            } else {
                self.take_carry()
            };
            let entry_start = self.i;
            let pair = self.parse_map_entry(indent, pending.take(), entry_carry, entry_start)?;
            if let Some(dup) = items.iter().find(|p| same_key(&p.key, &pair.key)) {
                let _ = dup;
                return fail(
                    "DUPLICATE_KEY",
                    "Map keys must be unique",
                    entry_start,
                    entry_start + 1,
                );
            }
            items.push(pair);
            first = false;
            let gap = self.skip_gap()?;
            let Some(content) = gap.content else { break };
            let c = self.col(content) as isize;
            if self.doc_marker_at(content).is_some() || c < indent {
                self.i = gap.first_line_end;
                break;
            }
            if c == indent {
                if let Some(tab) = gap.tab {
                    return fail(
                        "TAB_AS_INDENT",
                        "Tabs are not allowed as indentation",
                        tab,
                        tab + 1,
                    );
                }
                self.carry = carry_from(&gap.own, gap.eol_comment.clone(), false);
                self.i = content;
                continue;
            }
            let line = self.line_start(content);
            return fail(
                "BAD_INDENT",
                "All mapping items must start at the same column",
                line,
                line + 1,
            );
        }
        Ok(Node::new(Kind::Map(MapNode { items, flow: false })))
    }

    fn parse_map_entry(
        &mut self,
        indent: isize,
        first_key: Option<Node>,
        entry_carry: Carry,
        entry_start: usize,
    ) -> Res<Pair> {
        let p = self.i;
        // An explicit key.
        if first_key.is_none() && self.is_indicator(p, b'?') {
            self.i = p + 1;
            self.carry = Carry::default();
            let mut key = self
                .parse_block_value(indent, Intro::ExplicitKey)?
                .unwrap_or_else(|| self.empty_node(None));
            key.comment_before = entry_carry.comment.or(key.comment_before.take());
            key.space_before = entry_carry.space || key.space_before;
            let save = self.i;
            let gap = self.skip_gap()?;
            if let Some(content) = gap.content
                && self.col(content) as isize == indent
                && self.is_indicator(content, b':')
            {
                self.i = content + 1;
                self.carry = Carry::default();
                let value = self.parse_block_value(indent, Intro::ExplicitValue)?;
                return Ok(Pair { key, value });
            }
            self.i = save;
            return Ok(Pair { key, value: None });
        }
        // An empty implicit key.
        if first_key.is_none() && self.is_indicator(p, b':') {
            let mut key = self.empty_node(None);
            key.comment_before = entry_carry.comment;
            key.space_before = entry_carry.space;
            self.i = p + 1;
            self.carry = Carry::default();
            let value = self.parse_block_value(indent, Intro::MapValue)?;
            return Ok(Pair { key, value });
        }
        let key = match first_key {
            Some(key) => key,
            None => {
                if self.is_indicator(p, b'-') {
                    let line = self.line_start(p);
                    if self.item_is_mapping(p + 1) {
                        return fail(
                            "BLOCK_AS_IMPLICIT_KEY",
                            "A block sequence may not be used as an implicit map key",
                            line,
                            line + 1,
                        );
                    }
                    return fail(
                        "MULTILINE_IMPLICIT_KEY",
                        "Implicit keys need to be on a single line",
                        line,
                        line + 1,
                    );
                }
                let props = self.parse_props(false)?;
                let (mut node, multiline, _) = self.parse_candidate(indent - 1, false)?;
                let mut q = self.i;
                while self.is_ws(q) {
                    q += 1;
                }
                if self.at(q) != Some(b':') || !self.blank_after(q + 1) {
                    return fail(
                        "MISSING_CHAR",
                        "Implicit map keys need to be followed by map values",
                        p,
                        self.i.max(p + 1),
                    );
                }
                if multiline {
                    return fail(
                        "MULTILINE_IMPLICIT_KEY",
                        "Implicit keys need to be on a single line",
                        p,
                        self.i,
                    );
                }
                self.apply_props(&mut node, &props, props.start.unwrap_or(p));
                node.comment_before = entry_carry.comment;
                node.space_before = entry_carry.space;
                node
            }
        };
        let _ = entry_start;
        let mut q = self.i;
        while self.is_ws(q) {
            q += 1;
        }
        self.i = q + 1;
        self.carry = Carry::default();
        let value = self.parse_block_value(indent, Intro::MapValue)?;
        Ok(Pair { key, value })
    }

    // ----- flow collections -----

    /// Skips white space, line breaks and comments inside a flow collection.
    fn flow_skip(&mut self, parent_indent: isize, open: u8) -> Res<()> {
        loop {
            while self.is_ws(self.i) {
                self.i += 1;
            }
            match self.at(self.i) {
                Some(b'#')
                    if self.i == 0 || self.is_ws(self.i - 1) || self.b[self.i - 1] == b'\n' =>
                {
                    self.i = self.text_end(self.i);
                }
                Some(b'#') => {
                    return fail(
                        "MISSING_CHAR",
                        "Comments must be separated from other tokens by white space characters",
                        self.i,
                        self.i + 1,
                    );
                }
                Some(b'\n') => {
                    self.i += 1;
                    self.check_flow_indent(parent_indent, open)?;
                }
                Some(b'\r') if self.at(self.i + 1) == Some(b'\n') => {
                    self.i += 2;
                    self.check_flow_indent(parent_indent, open)?;
                }
                _ => return Ok(()),
            }
        }
    }

    /// At the start of a line inside a flow collection: the next content must be indented
    /// deeper than the enclosing block collection.
    fn check_flow_indent(&mut self, parent_indent: isize, open: u8) -> Res<()> {
        let mut q = self.i;
        while self.is_ws(q) {
            q += 1;
        }
        if self.is_eol(q) && self.at(q).is_some() || self.at(q) == Some(b'#') {
            return Ok(());
        }
        let within = parent_indent < 0 || ((q - self.i) as isize) > parent_indent;
        let at_end = self.at(q).is_none();
        if within && !at_end {
            return Ok(());
        }
        let (name, close) = if open == b'[' {
            ("sequence", "]")
        } else {
            ("map", "}")
        };
        let msg = format!(
            "Flow {name} in block collection must be sufficiently indented and end with a {close}"
        );
        if at_end {
            return fail("BAD_INDENT", &msg, self.b.len(), self.b.len() + 1);
        }
        fail("BAD_INDENT", &msg, q, q + 1)
    }

    fn parse_flow_collection(&mut self, parent_indent: isize) -> Result<Node, Fault> {
        let open = self.b[self.i];
        let (close, name, is_seq) = if open == b'[' {
            (b']', "sequence", true)
        } else {
            (b'}', "map", false)
        };
        self.i += 1;
        let mut seq_items: Vec<Node> = Vec::new();
        let mut map_items: Vec<Pair> = Vec::new();
        loop {
            self.flow_skip_gap(parent_indent, open)?;
            let Some(c) = self.at(self.i) else {
                let msg = format!(
                    "Flow {name} in block collection must be sufficiently indented and end with a {}",
                    char::from(close)
                );
                return fail("BAD_INDENT", &msg, self.b.len(), self.b.len() + 1);
            };
            if c == close {
                self.i += 1;
                break;
            }
            if c == b',' {
                return fail(
                    "UNEXPECTED_TOKEN",
                    &format!("Unexpected , in flow {name}"),
                    self.i,
                    self.i + 1,
                );
            }
            let entry_start = self.i;
            let explicit = self.is_indicator(self.i, b'?')
                || (self.at(self.i) == Some(b'?')
                    && self.at(self.i + 1).is_some_and(is_flow_indicator));
            if explicit {
                self.i += 1;
                self.flow_skip_gap(parent_indent, open)?;
            }
            let (key, json_like) = self.parse_flow_node(parent_indent, open, true)?;
            self.flow_skip_gap(parent_indent, open)?;
            let mut value: Option<Node> = None;
            let mut paired = explicit && false;
            if self.at(self.i) == Some(b':')
                && (json_like
                    || self.blank_after(self.i + 1)
                    || self.at(self.i + 1).is_some_and(is_flow_indicator))
            {
                paired = true;
                self.i += 1;
                self.flow_skip_gap(parent_indent, open)?;
                if self.at(self.i).is_some_and(|c| c == b',' || c == close) {
                    value = Some(self.empty_node(None));
                } else {
                    let value_start = self.i;
                    let node = self.parse_flow_node(parent_indent, open, false)?.0;
                    self.flow_skip_gap(parent_indent, open)?;
                    if self.at(self.i) == Some(b':')
                        && (self.blank_after(self.i + 1)
                            || self.at(self.i + 1).is_some_and(is_flow_indicator))
                    {
                        return fail(
                            "BLOCK_IN_FLOW",
                            "Block collections are not allowed within flow collections",
                            value_start,
                            value_start + 1,
                        );
                    }
                    value = Some(node);
                }
            } else if explicit {
                paired = true;
            }
            if is_seq && !paired && !explicit {
                seq_items.push(key);
            } else {
                let pair = Pair { key, value };
                if !is_seq
                    && let Some(_dup) = map_items.iter().find(|p| same_key(&p.key, &pair.key))
                {
                    return fail(
                        "DUPLICATE_KEY",
                        "Map keys must be unique",
                        entry_start,
                        entry_start + 1,
                    );
                }
                if is_seq {
                    let single = Node::new(Kind::Map(MapNode {
                        items: vec![pair],
                        flow: true,
                    }));
                    seq_items.push(single);
                } else {
                    map_items.push(pair);
                }
            }
            self.flow_skip_gap(parent_indent, open)?;
            match self.at(self.i) {
                Some(b',') => self.i += 1,
                Some(c) if c == close => {}
                None => {}
                Some(_) => {
                    let msg = format!(
                        "Missing , or {} between flow {name} items",
                        char::from(close)
                    );
                    return fail("MISSING_CHAR", &msg, self.i, self.i + 1);
                }
            }
        }
        let node = if is_seq {
            Node::new(Kind::Seq(SeqNode {
                items: seq_items,
                flow: true,
            }))
        } else {
            Node::new(Kind::Map(MapNode {
                items: map_items,
                flow: true,
            }))
        };
        Ok(node)
    }

    fn flow_skip_gap(&mut self, parent_indent: isize, open: u8) -> Res<()> {
        self.flow_skip(parent_indent, open)
    }

    /// A node inside a flow collection. Returns it and whether it is JSON-like.
    fn parse_flow_node(
        &mut self,
        parent_indent: isize,
        open: u8,
        as_key: bool,
    ) -> Res<(Node, bool)> {
        let _ = as_key;
        let at = self.i;
        let props = self.parse_props(true)?;
        self.flow_skip(parent_indent, open)?;
        let p = self.i;
        let empty = self
            .at(p)
            .is_none_or(|c| c == b',' || c == b']' || c == b'}')
            || (self.at(p) == Some(b':')
                && (self.blank_after(p + 1) || self.at(p + 1).is_some_and(is_flow_indicator)));
        if empty {
            let mut node = self.empty_node(None);
            self.apply_props(&mut node, &props, props.start.unwrap_or(at));
            return Ok((node, false));
        }
        if self.at(p) == Some(b'-')
            && (self.blank_after(p + 1) || self.at(p + 1).is_some_and(is_flow_indicator))
        {
            return fail(
                "BLOCK_IN_FLOW",
                "Block collections are not allowed within flow collections",
                p,
                p + 1,
            );
        }
        let (mut node, _, json_like) = self.parse_candidate(parent_indent, true)?;
        self.apply_props(&mut node, &props, props.start.unwrap_or(p));
        Ok((node, json_like))
    }
}

/// True when two keys are the same scalar value (the library's `uniqueKeys` check).
fn same_key(a: &Node, b: &Node) -> bool {
    match (&a.kind, &b.kind) {
        (Kind::Scalar(x), Kind::Scalar(y)) => x.value == y.value,
        _ => false,
    }
}

fn float_shape_free(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    is_digits(unsigned, 10) || text.starts_with("0x") || text.starts_with("0o")
}

fn is_special_float(text: &str) -> bool {
    matches!(
        text,
        ".nan"
            | ".NaN"
            | ".NAN"
            | ".inf"
            | ".Inf"
            | ".INF"
            | "+.inf"
            | "+.Inf"
            | "+.INF"
            | "-.inf"
            | "-.Inf"
            | "-.INF"
    )
}

/// Folds the lines of a `>` block scalar.
fn fold_block_rows(rows: &[String]) -> String {
    let more_indented = |row: &str| row.starts_with([' ', '\t']);
    let mut out = String::new();
    let mut prev_content: Option<&str> = None;
    let mut blanks = 0usize;
    for row in rows {
        if row.is_empty() {
            blanks += 1;
            continue;
        }
        match prev_content {
            None => out.push_str(&"\n".repeat(blanks)),
            Some(prev) => {
                let literal_break = more_indented(prev) || more_indented(row);
                if literal_break {
                    out.push_str(&"\n".repeat(blanks + 1));
                } else if blanks == 0 {
                    out.push(' ');
                } else {
                    out.push_str(&"\n".repeat(blanks));
                }
            }
        }
        out.push_str(row);
        prev_content = Some(row);
        blanks = 0;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Errors with positions
// ---------------------------------------------------------------------------------------------

fn utf16_offset(src: &str, byte: usize) -> usize {
    let mut at = byte.min(src.len());
    while !src.is_char_boundary(at) {
        at -= 1;
    }
    src[..at].encode_utf16().count() + byte.saturating_sub(src.len())
}

fn make_error(src: &str, name: &'static str, fault: &Fault) -> YamlError {
    let units: Vec<u16> = src.encode_utf16().collect();
    let mut line_starts: Vec<usize> = vec![0];
    for (i, &u) in units.iter().enumerate() {
        if u == b'\n' as u16 {
            line_starts.push(i + 1);
        }
    }
    let line_pos = |offset: usize| -> (usize, usize) {
        let index = line_starts
            .partition_point(|&s| s <= offset)
            .saturating_sub(1);
        (index + 1, offset - line_starts[index] + 1)
    };
    let start = utf16_offset(src, fault.start);
    let end = utf16_offset(src, fault.end);
    let (line, col) = line_pos(start);
    let mut message = format!("{} at line {line}, column {col}", fault.text);
    let slice = |from: usize, to: usize| -> Vec<u16> {
        units[from.min(units.len())..to.min(units.len())].to_vec()
    };
    let line_from = line_starts[line - 1];
    let line_to = line_starts.get(line).copied().unwrap_or(units.len());
    let mut line_units = slice(line_from, line_to);
    while line_units
        .last()
        .is_some_and(|&u| u == b'\n' as u16 || u == b'\r' as u16)
    {
        line_units.pop();
    }
    let mut ci = col - 1;
    let ellipsis: u16 = 0x2026;
    if ci >= 60 && line_units.len() > 80 {
        let trim_start = (ci - 39).min(line_units.len() - 79);
        let mut trimmed = vec![ellipsis];
        trimmed.extend_from_slice(&line_units[trim_start..]);
        line_units = trimmed;
        ci -= trim_start - 1;
    }
    if line_units.len() > 80 {
        line_units.truncate(79);
        line_units.push(ellipsis);
    }
    if line > 1 && line_units.iter().take(ci).all(|&u| u == b' ' as u16) {
        let mut prev = slice(line_starts[line - 2], line_starts[line - 1]);
        if prev.len() > 80 {
            prev.truncate(79);
            prev.push(ellipsis);
            prev.push(b'\n' as u16);
        }
        prev.extend_from_slice(&line_units);
        line_units = prev;
    }
    if line_units.iter().any(|&u| u != b' ' as u16) {
        let mut count = 1;
        let (end_line, end_col) = line_pos(end);
        if end_line == line && end_col > col {
            count = (end_col - col).min(80usize.saturating_sub(ci)).max(1);
        }
        message.push_str(&format!(
            ":\n\n{}\n{}{}\n",
            String::from_utf16_lossy(&line_units),
            " ".repeat(ci),
            "^".repeat(count)
        ));
    }
    YamlError {
        name,
        code: fault.code,
        message,
        text: fault.text.clone(),
        pos: (start, end),
        line,
        col,
    }
}

// ---------------------------------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------------------------------

const MULTIPLE_DOCS_TEXT: &str =
    "Source contains multiple documents; please use YAML.parseAllDocuments()";

struct DocParse {
    contents: Option<Node>,
    comment_before: Option<String>,
    comment: Option<String>,
    warnings: Vec<Fault>,
}

fn parse_document_inner(src: &str) -> Res<DocParse> {
    let mut parser = Parser::new(src);
    if src.starts_with('\u{feff}') {
        parser.i = '\u{feff}'.len_utf8();
    }
    let mut doc_comment_before: Option<String> = None;
    let mut saw_directive = false;
    let mut gap = parser.skip_gap()?;
    loop {
        match gap.content {
            Some(content) if parser.at(content) == Some(b'%') && parser.col(content) == 0 => {
                let end = parser.text_end(content);
                let line = &src[content..end];
                if !(line.starts_with("%YAML") || line.starts_with("%TAG")) {
                    let name = line.split_whitespace().next().unwrap_or(line);
                    parser.warnings.push(Fault {
                        code: "BAD_DIRECTIVE",
                        text: format!("Unknown directive {name}"),
                        start: content,
                        end: content + name.len().max(1),
                    });
                }
                saw_directive = true;
                parser.i = end;
                gap = parser.skip_gap()?;
            }
            _ => break,
        }
    }
    if let Some(content) = gap.content {
        let line = parser.line_start(content);
        if let Some(offset) = src[line..content].find('\t')
            && parser.doc_marker_at(content).is_none()
            && !gap.newline
        {
            let at = line + offset;
            return fail(
                "TAB_AS_INDENT",
                "Tabs are not allowed as indentation",
                at,
                at + 1,
            );
        }
    }
    let marker = gap
        .content
        .filter(|&c| parser.doc_marker_at(c) == Some("---"));
    if saw_directive && marker.is_none() {
        let end = parser.text_end(gap.content.unwrap_or(src.len()).min(src.len()));
        let at = if gap.content.is_some() {
            parser.line_start(gap.content.unwrap_or(0))
        } else {
            src.len()
        };
        let _ = end;
        return fail(
            "MISSING_CHAR",
            "Missing directives-end indicator line",
            at.max(src.len().min(at)),
            at + 1,
        );
    }
    let own_before = carry_from(&gap.own, gap.eol_comment.clone(), false);
    if let Some(m) = marker {
        doc_comment_before = own_before.comment.clone();
        parser.i = m + 3;
        parser.carry = Carry::default();
    } else {
        parser.i = gap.content.unwrap_or(src.len());
        parser.carry = own_before;
    }
    let (contents, comment) = if marker.is_none() && gap.content.is_none() {
        (None, None)
    } else {
        let root = if marker.is_some() {
            parser.parse_block_value(-1, Intro::Root)?
        } else {
            parser.i = gap.content.unwrap_or(src.len());
            let carry = parser.take_carry();
            parser.carry = carry;
            parser.parse_block_value_at(-1, Intro::Root)?
        };
        let tail = parser.skip_gap()?;
        let mut comment = None;
        if !tail.own.is_empty() || tail.eol_comment.is_some() {
            let carry = carry_from(&tail.own, tail.eol_comment.clone(), false);
            comment = carry.comment;
        }
        if let Some(content) = tail.content {
            match parser.doc_marker_at(content) {
                Some("---") => {
                    return fail(
                        "MULTIPLE_DOCS",
                        MULTIPLE_DOCS_TEXT,
                        content,
                        src.len().max(content + 1),
                    );
                }
                Some(_) => {
                    parser.i = content + 3;
                    let after = parser.skip_gap()?;
                    if let Some(next) = after.content {
                        return fail(
                            "MULTIPLE_DOCS",
                            MULTIPLE_DOCS_TEXT,
                            next,
                            src.len().max(next + 1),
                        );
                    }
                }
                None => return parser.unexpected_token(content),
            }
        }
        (root, comment)
    };
    Ok(DocParse {
        contents,
        comment_before: doc_comment_before,
        comment,
        warnings: parser.warnings,
    })
}

impl Parser<'_> {
    /// Like `parse_block_value`, but the content starts exactly at `self.i` on a fresh line
    /// (the gap before it has been consumed already).
    fn parse_block_value_at(&mut self, parent_indent: isize, intro: Intro) -> Res<Option<Node>> {
        let props = self.parse_props(false)?;
        if props.start.is_some() && (self.is_eol(self.i) || self.at(self.i) == Some(b'#')) {
            let gap = self.skip_gap()?;
            let Some(content) = gap.content else {
                let mut node = self.empty_node(None);
                self.apply_props(&mut node, &props, props.start.unwrap_or(0));
                return Ok(Some(node));
            };
            self.i = content;
            let more = self.parse_props(false)?;
            let mut merged = props;
            if more.anchor.is_some() && merged.anchor.is_none() {
                merged.anchor = more.anchor;
            }
            if more.tag.is_some() && merged.tag.is_none() {
                merged.tag = more.tag;
            }
            return self.parse_block_content(parent_indent, intro, false, merged, content, true);
        }
        let content = self.i;
        self.parse_block_content(parent_indent, intro, false, props, content, false)
    }
}

/// Parses `src` into a document; errors and warnings are in the result.
pub fn parse_document(src: &str) -> Document {
    match parse_document_inner(src) {
        Ok(parsed) => Document {
            contents: parsed.contents,
            comment_before: parsed.comment_before,
            comment: parsed.comment,
            errors: Vec::new(),
            warnings: parsed
                .warnings
                .iter()
                .map(|w| make_error(src, "YAMLWarning", w))
                .collect(),
        },
        Err(fault) => Document {
            contents: None,
            comment_before: None,
            comment: None,
            errors: vec![make_error(src, "YAMLParseError", &fault)],
            warnings: Vec::new(),
        },
    }
}

/// Parses `src` as one YAML document and returns its value (`YAML.parse(src)`). The first
/// error of the document is returned as the failure.
pub fn parse(src: &str) -> Result<Value, YamlError> {
    let doc = parse_document(src);
    if let Some(error) = doc.errors.first() {
        return Err(error.clone());
    }
    doc.to_value()
}

// ---------------------------------------------------------------------------------------------
// Value projection
// ---------------------------------------------------------------------------------------------

struct AnchorData<'n> {
    node: &'n Node,
    value: Value,
    count: usize,
    alias_count: usize,
}

struct Projector<'n> {
    anchors: HashMap<String, AnchorData<'n>>,
}

fn number_value(x: f64) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    if x.fract() == 0.0 && x.abs() <= 9_007_199_254_740_992.0 && !(x == 0.0 && x.is_sign_negative())
    {
        return Value::Number(Number::from(x as i64));
    }
    Number::from_f64(x).map_or(Value::Null, Value::Number)
}

fn reference_error(text: &str) -> YamlError {
    YamlError {
        name: "ReferenceError",
        code: "",
        message: text.to_string(),
        text: text.to_string(),
        pos: (0, 0),
        line: 0,
        col: 0,
    }
}

fn alias_count_of(node: &Node, anchors: &HashMap<String, AnchorData<'_>>) -> usize {
    match &node.kind {
        Kind::Alias(name) => anchors.get(name).map_or(0, |a| a.count * a.alias_count),
        Kind::Map(map) => map
            .items
            .iter()
            .map(|p| {
                let key = alias_count_of(&p.key, anchors);
                let value = p.value.as_ref().map_or(0, |v| alias_count_of(v, anchors));
                key.max(value)
            })
            .max()
            .unwrap_or(0),
        Kind::Seq(seq) => seq
            .items
            .iter()
            .map(|n| alias_count_of(n, anchors))
            .max()
            .unwrap_or(0),
        Kind::Scalar(_) => 1,
    }
}

impl<'n> Projector<'n> {
    fn node_value(&mut self, node: &'n Node) -> Result<Value, YamlError> {
        let value = match &node.kind {
            Kind::Scalar(s) => match &s.value {
                ScalarValue::Null => Value::Null,
                ScalarValue::Bool(b) => Value::Bool(*b),
                ScalarValue::Num(n) => number_value(*n),
                ScalarValue::Str(text) => Value::String(text.clone()),
            },
            Kind::Seq(seq) => {
                let mut out = Vec::with_capacity(seq.items.len());
                for item in &seq.items {
                    out.push(self.node_value(item)?);
                }
                Value::Array(out)
            }
            Kind::Map(map) => {
                let mut out = Map::new();
                for pair in &map.items {
                    let key_value = self.node_value(&pair.key)?;
                    let key = self.key_text(&pair.key, &key_value);
                    let value = match &pair.value {
                        Some(v) => self.node_value(v)?,
                        None => Value::Null,
                    };
                    out.insert(key, value);
                }
                Value::Object(out)
            }
            Kind::Alias(name) => {
                let Some(data) = self.anchors.get(name) else {
                    return Err(reference_error(&format!(
                        "Unresolved alias (the anchor must be set before the alias): {name}"
                    )));
                };
                let node = data.node;
                let needs_count = data.alias_count == 0;
                let computed = if needs_count {
                    alias_count_of(node, &self.anchors)
                } else {
                    0
                };
                if let Some(data) = self.anchors.get_mut(name) {
                    data.count += 1;
                    if needs_count {
                        data.alias_count = computed;
                    }
                    if data.count * data.alias_count > 100 {
                        return Err(reference_error(
                            "Excessive alias count indicates a resource exhaustion attack",
                        ));
                    }
                    return Ok(data.value.clone());
                }
                Value::Null
            }
        };
        if let Some(anchor) = &node.anchor {
            self.anchors.insert(
                anchor.clone(),
                AnchorData {
                    node,
                    value: value.clone(),
                    count: 1,
                    alias_count: 0,
                },
            );
        }
        Ok(value)
    }

    /// The JavaScript object key a YAML key becomes.
    fn key_text(&self, key: &Node, value: &Value) -> String {
        match value {
            Value::Null => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => match &key.kind {
                Kind::Scalar(Scalar {
                    value: ScalarValue::Num(x),
                    ..
                }) => {
                    if x.is_finite() {
                        js_number_to_string(*x)
                    } else {
                        n.to_string()
                    }
                }
                _ => n.to_string(),
            },
            Value::String(s) => s.clone(),
            Value::Array(_) | Value::Object(_) => {
                let opts = StringifyOptions::default();
                let mut ctx = new_ctx(&opts);
                ctx.in_flow = Some(true);
                let mut flags = Flags::default();
                stringify_node(key, &mut ctx, &mut flags)
            }
        }
    }
}

impl Document {
    /// The document as a JSON value (`doc.toJS()`), or the first error.
    pub fn to_value(&self) -> Result<Value, YamlError> {
        if let Some(error) = self.errors.first() {
            return Err(error.clone());
        }
        match &self.contents {
            None => Ok(Value::Null),
            Some(node) => {
                let mut projector = Projector {
                    anchors: HashMap::new(),
                };
                projector.node_value(node)
            }
        }
    }

    /// The document as text with the library's default options (`doc.toString()`).
    pub fn to_yaml_string(&self) -> String {
        self.to_yaml_string_with(&StringifyOptions::default())
    }

    /// The document as text (`doc.toString(options)`).
    pub fn to_yaml_string_with(&self, options: &StringifyOptions) -> String {
        stringify_document(self, options)
    }
}

// ---------------------------------------------------------------------------------------------
// Front matter
// ---------------------------------------------------------------------------------------------

/// Splits a Markdown file into its YAML front matter and the body, as the callers' regular
/// expression `^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)` does (a leading BOM is allowed). The
/// first element is the text between the two `---` lines; the second is what follows the
/// closing line. Text without front matter is returned whole as the body.
pub fn split_front_matter(text: &str) -> (Option<&str>, &str) {
    let rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    let after_open = match rest.strip_prefix("---") {
        Some(r) if r.starts_with("\r\n") => &r[2..],
        Some(r) if r.starts_with('\n') => &r[1..],
        _ => return (None, text),
    };
    let bytes = after_open.as_bytes();
    let mut p = 0usize;
    while p < bytes.len() {
        let line_break = if bytes[p] == b'\n' {
            Some((p, p + 1))
        } else if bytes[p] == b'\r' && bytes.get(p + 1) == Some(&b'\n') {
            Some((p, p + 2))
        } else {
            None
        };
        if let Some((front_end, marker)) = line_break {
            if after_open[marker..].starts_with("---") {
                let tail = &after_open[marker + 3..];
                if tail.is_empty() {
                    return (Some(&after_open[..front_end]), tail);
                }
                if let Some(body) = tail
                    .strip_prefix("\r\n")
                    .or_else(|| tail.strip_prefix('\n'))
                {
                    return (Some(&after_open[..front_end]), body);
                }
            }
            p = marker;
            continue;
        }
        p += 1;
    }
    (None, text)
}

/// A parsed YAML document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The root node, `None` for an empty document.
    pub contents: Option<Node>,
    /// Comment lines before the document content, separated from it by a blank line.
    pub comment_before: Option<String>,
    /// Comment lines after the document content.
    pub comment: Option<String>,
    /// The errors; empty when the document is valid.
    pub errors: Vec<YamlError>,
    /// The warnings.
    pub warnings: Vec<YamlError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u32);

    impl Rng {
        fn next(&mut self) -> u32 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            self.next() as usize % n
        }

        fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[self.below(items.len())]
        }
    }

    const KEYS: [&str; 17] = [
        "name",
        "description",
        "tools",
        "a",
        "b",
        "model",
        "key two",
        "x-y",
        "url",
        "title",
        "list",
        "true",
        "null",
        "~",
        "?",
        "- x",
        "q:r",
    ];
    const SCALARS: &[&str] = &[
        "foo",
        "hello world",
        "a: b",
        "x #y",
        "42",
        "0x1f",
        "1.5",
        "1e3",
        "true",
        "null",
        "~",
        "",
        "yes",
        "'single'",
        "\"double\"",
        "-",
        "- x",
        "[a, b]",
        "{a: 1}",
        "http://x.y/z?q=1",
        "10:30",
        "\u{e9}\u{65e5}\u{672c}",
        "tab\there",
        "@at",
        "*star",
        "&amp x",
        "!bang",
        "%pct",
        "|pipe",
        ">gt",
        "?q",
        ":colon",
        "a,b",
        "a, b",
        "#hash",
        "0o17",
        "-.inf",
        "'it''s'",
        "\"a\\tb\"",
        "'multi",
        "a'b",
        "1_000",
        ".5",
        "+1",
        "0.10",
        "True",
        "NULL",
        "Fix: the bug",
        "word  spaced",
        "trailing ",
        "!!str 5",
        "!!int '7'",
        "&anc val",
        "*anc",
        "\"a\\u00e9\\x41\"",
        "'a  b'",
        "- ",
        "key: [",
        "]",
        "}",
    ];
    const FLOW_ITEMS: [&str; 13] = [
        "a", "b", "1", "true", "'q'", "\"d\"", "x y", "a: 1", "k: v", "[n]", "{m: 2}", "~", "",
    ];
    const COMMENTS: [&str; 4] = ["# note", "#c", "#", "# two  spaces"];
    const EDITS: [&str; 21] = [
        ":", "-", "[", "]", "{", "}", "\"", "'", "#", "&", "*", "!", "|", ">", "\n", " ", "\t",
        ",", "?", "%", "@",
    ];

    fn spaces(n: usize) -> String {
        " ".repeat(n)
    }

    fn entry_value(r: &mut Rng, depth: usize, indent: usize) -> String {
        let k = r.below(11);
        if k <= 3 {
            let scalar = r.pick(SCALARS);
            let comment = if r.below(5) == 0 {
                format!(" {}", r.pick(&COMMENTS))
            } else {
                String::new()
            };
            return format!(" {scalar}{comment}");
        }
        if k == 4 {
            let n = r.below(4);
            let items: Vec<&str> = (0..n).map(|_| r.pick(&FLOW_ITEMS)).collect();
            let sep = if r.below(6) == 0 {
                format!(",\n{}", spaces(indent + 2))
            } else {
                ", ".to_string()
            };
            return format!(" [{}]", items.join(&sep));
        }
        if k == 5 {
            let n = r.below(3);
            let items: Vec<String> = (0..n)
                .map(|_| format!("{}: {}", r.pick(&KEYS), r.pick(&FLOW_ITEMS)))
                .collect();
            return format!(" {{{}}}", items.join(", "));
        }
        if k == 6 && depth < 3 {
            let step = if r.below(5) == 0 { 3 } else { 2 };
            return format!("\n{}", block_map(r, depth + 1, indent + step).join("\n"));
        }
        if k == 7 && depth < 3 {
            let same = r.below(3) == 0;
            let at = if same { indent } else { indent + 2 };
            return format!("\n{}", block_seq(r, depth + 1, at).join("\n"));
        }
        if k == 8 {
            let style = r.pick(&["|", ">", "|-", ">-", "|+", ">+", "|2", "> # c"]);
            let n = 1 + r.below(3);
            let mut lines = Vec::new();
            for _ in 0..n {
                let extra = if r.below(4) == 0 { 1 } else { 0 };
                let text = r.pick(&["text", "more text", "", "  indented", "x: y"]);
                lines.push(format!("{}{text}", spaces(indent + 2 + extra)));
            }
            return format!(" {style}\n{}", lines.join("\n"));
        }
        if k == 9 {
            return if r.below(2) == 0 {
                String::new()
            } else {
                format!(" {}", r.pick(&COMMENTS))
            };
        }
        format!(" {}", r.pick(SCALARS))
    }

    fn maybe_gap(r: &mut Rng, indent: usize, lines: &mut Vec<String>) {
        match r.below(12) {
            0 => lines.push(String::new()),
            1 => lines.push(format!("{}{}", spaces(indent), r.pick(&COMMENTS))),
            _ => {}
        }
    }

    fn block_map(r: &mut Rng, depth: usize, indent: usize) -> Vec<String> {
        let n = 1 + r.below(4);
        let mut lines = Vec::new();
        let mut used: Vec<String> = Vec::new();
        for i in 0..n {
            let mut key = r.pick(&KEYS).to_string();
            if used.contains(&key) && r.below(8) != 0 {
                key = format!("{key}{i}");
            }
            used.push(key.clone());
            maybe_gap(r, indent, &mut lines);
            let value = entry_value(r, depth, indent);
            lines.push(format!("{}{key}:{value}", spaces(indent)));
        }
        lines
    }

    fn block_seq(r: &mut Rng, depth: usize, indent: usize) -> Vec<String> {
        let n = 1 + r.below(4);
        let mut lines = Vec::new();
        for _ in 0..n {
            maybe_gap(r, indent, &mut lines);
            let k = r.below(6);
            if k <= 2 {
                lines.push(format!("{}- {}", spaces(indent), r.pick(SCALARS)));
            } else if k == 3 && depth < 3 {
                let map = block_map(r, depth + 1, indent + 2).join("\n");
                lines.push(format!("{}- {}", spaces(indent), map.trim_start()));
            } else if k == 4 && depth < 3 {
                let map = block_map(r, depth + 1, indent + 2).join("\n");
                lines.push(format!("{}-\n{map}", spaces(indent)));
            } else {
                lines.push(format!("{}-", spaces(indent)));
            }
        }
        lines
    }

    fn mutate(r: &mut Rng, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let k = r.below(3);
        let at = r.below(chars.len() + 1);
        let head: String = chars[..at.min(chars.len())].iter().collect();
        if k == 0 && at < chars.len() {
            let tail: String = chars[at + 1..].iter().collect();
            return format!("{head}{tail}");
        }
        if k == 1 {
            let tail: String = chars[at..].iter().collect();
            return format!("{head}{}{tail}", r.pick(&EDITS));
        }
        if at < chars.len() {
            let tail: String = chars[at + 1..].iter().collect();
            return format!("{head}{}{tail}", r.pick(&EDITS));
        }
        text.to_string()
    }

    fn gen_doc(r: &mut Rng) -> String {
        let k = r.below(10);
        let lines = if k < 6 {
            block_map(r, 0, 0)
        } else if k < 8 {
            block_seq(r, 0, 0)
        } else {
            vec![r.pick(SCALARS).to_string()]
        };
        let mut text = lines.join("\n");
        if r.below(10) == 0 {
            text = format!("---\n{text}");
        }
        if r.below(3) != 0 {
            text.push('\n');
        }
        if r.below(4) == 0 {
            text = mutate(r, &text);
        }
        if r.below(8) == 0 {
            text = mutate(r, &text);
        }
        text
    }

    fn canon(value: &Value) -> String {
        canon_with(value, false)
    }

    fn canon_with(value: &Value, negative_zero: bool) -> String {
        match value {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => {
                let x = n.as_f64().unwrap_or(0.0);
                if negative_zero && x == 0.0 && x.is_sign_negative() {
                    "-0".into()
                } else if x.is_finite() {
                    js_number_to_string(x)
                } else {
                    "null".into()
                }
            }
            Value::String(s) => json_string(s),
            Value::Array(items) => {
                let parts: Vec<String> =
                    items.iter().map(|v| canon_with(v, negative_zero)).collect();
                format!("[{}]", parts.join(","))
            }
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_by_key(|k| k.encode_utf16().collect::<Vec<u16>>());
                let parts: Vec<String> = keys
                    .iter()
                    .map(|k| format!("{}:{}", json_string(k), canon_with(&map[*k], negative_zero)))
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }

    const LONG: &str = "This is a fairly long sentence that keeps going well past the eighty column mark so that the folding logic has to break it somewhere sensible";
    const STRINGS_OUT: &[&str] = &[
        "",
        " lead",
        "trail ",
        "multi\nline",
        "a: b",
        "- x",
        "#c",
        "it's",
        "say \"hi\"",
        "both ' and \"",
        "true",
        "null",
        "42",
        "1e3",
        "0x1f",
        ".inf",
        "~",
        "yes",
        "On",
        "LONG",
        "XREPEAT",
        "line1\n\nline3",
        "x\n",
        "\nx",
        " x\n y",
        "tab\tin",
        "ctrl\u{1}x",
        "\u{e9}\u{65e5}\u{672c}",
        "\u{1F600} emoji",
        "---",
        "a\n---\nb",
        "key: value\nother",
        "- a\n- b",
        "?",
        "?x",
        "@a",
        "`b",
        "%c",
        "[a]",
        "{b}",
        "a,b",
        "a #b",
        "x:",
        "x:y",
        "multi\n  indented\nlines",
        "ends with space \n",
        "  \n",
        "plain",
        "two words",
        "a\tb",
        "\u{a0}nbsp",
        "line one\nline two\nline three is a bit longer than the others on purpose to test folding of block text",
        "x\n\n",
        "\n\nx",
        "'",
        "\"",
        "a'b\"c",
        "\\",
        "back\\slash",
        "0.5",
        "-5",
        "+5",
        "1_000",
        "NaN",
        "\u{2028}sep",
        "end:",
        "trailing\n  ",
        "LONGNL",
        "a\n b\n  c\n",
    ];
    const KEYS_OUT: &[&str] = &[
        "name",
        "description",
        "tools",
        "a",
        "b",
        "model",
        "key two",
        "x-y",
        "url",
        "title",
        "list",
        "true",
        "null",
        "?",
        "- x",
        "q:r",
        "LONGKEY",
        "",
        " pad",
        "it's",
        "multi\nkey",
    ];
    // 3.14159 below is a fixture value shared with lanes/f10/yaml_stringify_fuzz.mjs (the pinned
    // digest depends on it); it is not meant as an approximation of PI.
    #[allow(clippy::approx_constant)]
    const NUMBERS_OUT: [f64; 17] = [
        0.0,
        1.0,
        -5.0,
        42.0,
        1000000.0,
        123456789012.0,
        0.5,
        1.5,
        -2.25,
        0.1,
        1e21,
        1.5e-7,
        100.0,
        -0.0,
        3.14159,
        1e-7,
        9007199254740992.0,
    ];

    fn pick_string(r: &mut Rng) -> String {
        match STRINGS_OUT[r.below(STRINGS_OUT.len())] {
            "LONG" => LONG.to_string(),
            "XREPEAT" => "x".repeat(100),
            "LONGNL" => format!("{LONG}\n{LONG}"),
            other => other.to_string(),
        }
    }

    fn gen_value(r: &mut Rng, depth: usize) -> Value {
        let k = r.below(if depth >= 3 { 6 } else { 10 });
        if k <= 2 {
            return Value::String(pick_string(r));
        }
        if k == 3 {
            let x = NUMBERS_OUT[r.below(NUMBERS_OUT.len())];
            return Number::from_f64(x).map_or(Value::Null, Value::Number);
        }
        if k == 4 {
            return Value::Bool(r.below(2) == 0);
        }
        if k == 5 {
            return Value::Null;
        }
        if k <= 7 {
            let n = r.below(5);
            return Value::Array((0..n).map(|_| gen_value(r, depth + 1)).collect());
        }
        let n = r.below(5);
        let mut map = Map::new();
        for i in 0..n {
            let mut key = match KEYS_OUT[r.below(KEYS_OUT.len())] {
                "LONGKEY" => format!("long key {}", "k".repeat(30)),
                other => other.to_string(),
            };
            if map.contains_key(&key) {
                key = format!("{key}_{i}");
            }
            let value = gen_value(r, depth + 1);
            map.insert(key, value);
        }
        Value::Object(map)
    }

    /// 4000 generated values through `stringify` (default and `lineWidth: 0`), compared with
    /// the digest of the real `yaml` 2.9.0 output (`./x js lanes/f10/yaml_stringify_fuzz.mjs
    /// 4000 digest`). To locate a difference run that script without `digest` next to this
    /// generator.
    #[test]
    fn stringify_matches_the_library_on_generated_values() {
        let mut r = Rng(0x7a3c5e91);
        let narrow = StringifyOptions {
            line_width: 0,
            ..StringifyOptions::default()
        };
        let lines: Vec<String> = (0..4000)
            .map(|i| {
                let value = gen_value(&mut r, 0);
                format!(
                    "{i}\t{}\t{}\t{}",
                    canon_with(&value, true),
                    json_string(&stringify(&value)),
                    json_string(&stringify_with(&value, &narrow))
                )
            })
            .collect();
        assert_eq!(hash(&lines.join("\n")), "f654a8c2ad0ba10c");
    }

    fn outcome(src: &str, class_only: bool) -> String {
        match parse(src) {
            Ok(value) => format!("OK {}", canon(&value)),
            Err(_) if class_only => "ERR".to_string(),
            Err(e) if e.name == "ReferenceError" => "ERR ReferenceError".to_string(),
            Err(e) => format!("ERR {} {}:{}", e.code, e.line, e.col),
        }
    }

    fn hash(text: &str) -> String {
        let (mut h1, mut h2) = (0x811c9dc5u32, 0x9747b28cu32);
        for &b in text.as_bytes() {
            h1 = (h1 ^ u32::from(b)).wrapping_mul(16777619);
            h2 = (h2 ^ u32::from(b)).wrapping_mul(0x5bd1e995);
            h2 ^= h2 >> 13;
        }
        format!("{h1:08x}{h2:08x}")
    }

    fn fuzz_lines(cases: usize, class_only: bool) -> Vec<String> {
        let mut r = Rng(0x1f2e3d4c);
        (0..cases)
            .map(|i| {
                let src = gen_doc(&mut r);
                format!("{i}\t{}\t{}", json_string(&src), outcome(&src, class_only))
            })
            .collect()
    }

    /// 800 generated and partly corrupted documents: whether the document is accepted and its
    /// value agree with the real `yaml` 2.9.0 (`./x js lanes/f10/yaml_fuzz.mjs 800 class`).
    /// The first error of a rejected document is not compared here: beyond the pinned cases
    /// below, the library and this parser can name a different first fault (about 6 percent of
    /// the corrupted documents).
    #[test]
    fn acceptance_and_values_match_the_library_on_generated_documents() {
        let lines = fuzz_lines(800, true);
        assert_eq!(hash(&lines.join("\n")), "748501a93a80f7ea");
    }

    fn check_outcomes(cases: &[(&str, &str)]) {
        for (src, expected) in cases {
            assert_eq!(&outcome(src, false), expected, "parse({src:?})");
        }
    }

    #[test]
    fn core_schema_typing_matches_the_library() {
        check_outcomes(&[
            ("", "OK null"),
            ("# only a comment", "OK null"),
            ("---", "OK null"),
            ("a", "OK \"a\""),
            ("42", "OK 42"),
            ("0x1F", "OK 31"),
            ("0o17", "OK 15"),
            ("017", "OK 17"),
            ("+12", "OK 12"),
            ("-0", "OK 0"),
            ("1_000", "OK \"1_000\""),
            ("1.5", "OK 1.5"),
            ("1.", "OK 1"),
            (".5", "OK 0.5"),
            ("1e3", "OK 1000"),
            ("-.inf", "OK null"),
            (".NaN", "OK null"),
            ("~", "OK null"),
            ("Null", "OK null"),
            ("nUll", "OK \"nUll\""),
            ("True", "OK true"),
            ("tRue", "OK \"tRue\""),
            ("yes", "OK \"yes\""),
            ("0b101", "OK \"0b101\""),
            ("1:30", "OK \"1:30\""),
            ("2001-12-14", "OK \"2001-12-14\""),
            ("12345678901234567890", "OK 12345678901234567000"),
            (
                "123456789012345678901234567890",
                "OK 1.2345678901234568e+29",
            ),
        ]);
    }

    #[test]
    fn collections_scalars_and_blocks_match_the_library() {
        check_outcomes(&[
            ("a: 1\nb: 2", "OK {\"a\":1,\"b\":2}"),
            (
                "a:\n  b: 1\n  c:\n    - x\n    - y\nd: z",
                "OK {\"a\":{\"b\":1,\"c\":[\"x\",\"y\"]},\"d\":\"z\"}",
            ),
            ("- a\n- b\n-\n- c", "OK [\"a\",\"b\",null,\"c\"]"),
            ("- - a\n  - b\n- - c", "OK [[\"a\",\"b\"],[\"c\"]]"),
            ("- a: 1\n  b: 2\n- c: 3", "OK [{\"a\":1,\"b\":2},{\"c\":3}]"),
            ("a:\n- x\n- y\nb: 1", "OK {\"a\":[\"x\",\"y\"],\"b\":1}"),
            (
                "a: [1, 2, 3]\nb: {x: 1, y: [a, b]}",
                "OK {\"a\":[1,2,3],\"b\":{\"x\":1,\"y\":[\"a\",\"b\"]}}",
            ),
            ("[a, b,\n c]", "OK [\"a\",\"b\",\"c\"]"),
            ("{a, b: , c: 3}", "OK {\"a\":null,\"b\":null,\"c\":3}"),
            ("[a: 1, b]", "OK [{\"a\":1},\"b\"]"),
            ("? a\n: b", "OK {\"a\":\"b\"}"),
            ("? - x\n  - y\n: z", "OK {\"[ x, y ]\":\"z\"}"),
            ("? a\n? b", "OK {\"a\":null,\"b\":null}"),
            ("a: &x 1\nb: *x", "OK {\"a\":1,\"b\":1}"),
            ("- &a [1]\n- *a", "OK [[1],[1]]"),
            (
                "a: !!str 5\nb: !!int '7'\nc: !!float 3\nd: !!null x",
                "OK {\"a\":\"5\",\"b\":7,\"c\":\"3\",\"d\":\"x\"}",
            ),
            ("!custom foo", "OK \"foo\""),
            ("<<: {a: 1}\nb: 2", "OK {\"<<\":{\"a\":1},\"b\":2}"),
            ("'it''s'", "OK \"it's\""),
            ("\"a\\tb\\u00e9\\x41\\n\"", "OK \"a\\tb\u{e9}A\\n\""),
            ("\"a\n  b\n\n  c\"", "OK \"a b\\nc\""),
            ("'a\n  b\n\n  c'", "OK \"a b\\nc\""),
            ("a: b\n  c\n  d", "OK {\"a\":\"b c d\"}"),
            ("a: b\n\n  c", "OK {\"a\":\"b\\nc\"}"),
            ("- a\n  b", "OK [\"a b\"]"),
            ("- a\n - b", "OK [\"a - b\"]"),
            ("a:\tb", "OK {\"a\":\"b\"}"),
            ("a: b #c", "OK {\"a\":\"b\"}"),
            ("a: b#c", "OK {\"a\":\"b#c\"}"),
            ("a: #c\n  b: 1", "OK {\"a\":{\"b\":1}}"),
            (
                "url: http://x.y/z?q=1#frag",
                "OK {\"url\":\"http://x.y/z?q=1#frag\"}",
            ),
            ("a: |\n  x\n  y\nb: 1", "OK {\"a\":\"x\\ny\\n\",\"b\":1}"),
            ("a: |-\n  x\n\n\nb: 1", "OK {\"a\":\"x\",\"b\":1}"),
            ("a: |+\n  x\n\n\nb: 1", "OK {\"a\":\"x\\n\\n\\n\",\"b\":1}"),
            (
                "a: >\n  x\n  y\n\n  z\nb: 1",
                "OK {\"a\":\"x y\\nz\\n\",\"b\":1}",
            ),
            ("a: >-\n  x\n   more\n  y", "OK {\"a\":\"x\\n more\\ny\"}"),
            ("a: |2\n   x\n  y", "OK {\"a\":\" x\\ny\\n\"}"),
            ("a: |\n\n  x", "OK {\"a\":\"\\nx\\n\"}"),
            ("a: |\nb: 1", "OK {\"a\":\"\",\"b\":1}"),
            ("- |\n  x\n- >\n  y", "OK [\"x\\n\",\"y\\n\"]"),
            ("a: |\n x\n  y\n   z", "OK {\"a\":\"x\\n y\\n  z\\n\"}"),
            ("a: 1\r\nb: 2\r\n", "OK {\"a\":1,\"b\":2}"),
            ("a: |\r\n  x\r\n  y\r\n", "OK {\"a\":\"x\\ny\\n\"}"),
            ("\u{feff}a: 1", "OK {\"a\":1}"),
            (
                "title: Hello, World!\nflag: yes\nversion: 1.0\nn: 010\nempty:\ntilde: ~\n",
                "OK {\"empty\":null,\"flag\":\"yes\",\"n\":10,\"tilde\":null,\"title\":\"Hello, World!\",\"version\":1}",
            ),
        ]);
    }

    #[test]
    fn first_errors_match_the_library_for_the_common_faults() {
        check_outcomes(&[
            ("\"\\q\"", "ERR BAD_DQ_ESCAPE 1:2"),
            ("'unterminated", "ERR MISSING_CHAR 1:14"),
            ("a: 'b' c", "ERR UNEXPECTED_TOKEN 1:8"),
            ("a: b: c", "ERR BLOCK_AS_IMPLICIT_KEY 1:4"),
            ("a:\n  b\n  c: d", "ERR MULTILINE_IMPLICIT_KEY 2:3"),
            ("a: 1\nb", "ERR MISSING_CHAR 2:1"),
            ("- a\nb: 1", "ERR UNEXPECTED_TOKEN 2:1"),
            ("a: [1, 2", "ERR BAD_INDENT 1:9"),
            ("a: ]", "ERR UNEXPECTED_TOKEN 1:4"),
            ("\ta: 1", "ERR TAB_AS_INDENT 1:1"),
            ("a: 1\na: 2", "ERR DUPLICATE_KEY 2:1"),
            ("{a: 1, a: 2}", "ERR DUPLICATE_KEY 1:8"),
            ("a: @x", "ERR BAD_SCALAR_START 1:4"),
            ("*a", "ERR ReferenceError"),
            ("k: v\n---\nk2: v2", "ERR MULTIPLE_DOCS 2:1"),
            (
                "name: x\ndescription: Use when: a thing",
                "ERR BLOCK_AS_IMPLICIT_KEY 2:14",
            ),
            ("a: |\n  x\n y: 1", "ERR BAD_INDENT 3:1"),
            ("a:\n  - b\n c: d", "ERR BAD_INDENT 3:1"),
            ("a: - b", "ERR UNEXPECTED_TOKEN 1:4"),
            ("'a': 'b'\n'c'", "ERR MISSING_CHAR 2:1"),
        ]);
    }

    #[test]
    fn error_messages_carry_the_library_code_frame() {
        let message = |src: &str| parse(src).err().map(|e| e.message).unwrap_or_default();
        assert_eq!(
            message("a: b: c"),
            "Nested mappings are not allowed in compact mappings at line 1, column 4:\n\na: b: c\n   ^\n"
        );
        assert_eq!(
            message("name: x\ndescription: Use when: a thing"),
            "Nested mappings are not allowed in compact mappings at line 2, column 14:\n\ndescription: Use when: a thing\n             ^\n"
        );
        assert_eq!(
            message("a: [1, 2"),
            "Flow sequence in block collection must be sufficiently indented and end with a ] at line 1, column 9:\n\na: [1, 2\n        ^\n"
        );
        assert_eq!(
            message("\ta: 1"),
            "Tabs are not allowed as indentation at line 1, column 1:\n\n\ta: 1\n^\n"
        );
        assert_eq!(
            message("a: 1\na: 2"),
            "Map keys must be unique at line 2, column 1:\n\na: 1\na: 2\n^\n"
        );
        assert_eq!(
            message("\"\\q\""),
            "Invalid escape sequence \\q at line 1, column 2:\n\n\"\\q\"\n ^\n"
        );
        assert_eq!(
            message("'unterminated"),
            "Missing closing 'quote at line 1, column 14:\n\n'unterminated\n             ^\n"
        );
        assert_eq!(
            message("a:\n  - b\n c: d"),
            "All mapping items must start at the same column at line 3, column 1:\n\n  - b\n c: d\n^\n"
        );
        assert_eq!(
            message("k: v\n---\nk2: v2"),
            "Source contains multiple documents; please use YAML.parseAllDocuments() at line 2, column 1:\n\nk: v\n---\n^\n"
        );
        assert_eq!(
            message("\u{e9}\u{e9}: x: y"),
            "Nested mappings are not allowed in compact mappings at line 1, column 5:\n\n\u{e9}\u{e9}: x: y\n    ^\n"
        );
    }

    fn stamp(front_matter: &str, session_id: &str) -> Option<String> {
        let mut doc = parse_document(front_matter);
        if !doc.errors.is_empty() {
            return None;
        }
        // `document.set("metadata", {})` stores a raw object, which `isMap` rejects: a file
        // without a `metadata:` map is left as it is.
        let root = doc.contents.as_mut()?;
        let metadata = root.map_get_mut("metadata")?;
        if !metadata.is_map() {
            return None;
        }
        if metadata
            .map_get("originSessionId")
            .and_then(Node::as_str)
            .is_some_and(|s| !s.is_empty())
        {
            return None;
        }
        metadata.map_delete("node_type");
        metadata.map_insert_front("node_type", &Value::String("memory".into()));
        metadata.map_set("originSessionId", &Value::String(session_id.into()));
        Some(doc.to_yaml_string().trim_end_matches('\n').to_string())
    }

    #[test]
    fn stamping_a_memory_front_matter_matches_origin_session() {
        let cases: &[(&str, Option<&str>)] = &[
            ("name: foo\ndescription: bar", None),
            (
                "name: foo\n# comment\ndescription: bar\nmetadata:\n  type: user",
                Some(
                    "name: foo\n# comment\ndescription: bar\nmetadata:\n  node_type: memory\n  type: user\n  originSessionId: sess-1",
                ),
            ),
            (
                "name: foo\nmetadata:\n  type: user\n  originSessionId: abc",
                None,
            ),
            (
                "metadata: {}",
                Some("metadata: { node_type: memory, originSessionId: sess-1 }"),
            ),
            ("metadata:", None),
            ("metadata: 5", None),
            (
                "name: x\nmetadata:\n  # keep me\n  type: feedback\n  extra: 1.50\n\nother: 0x1F",
                Some(
                    "name: x\nmetadata:\n  # keep me\n  node_type: memory\n  type: feedback\n  extra: 1.50\n  originSessionId: sess-1\n\nother: 0x1f",
                ),
            ),
            (
                "list:\n  - a\n  - b\nmetadata:\n  type: project # trailing",
                Some(
                    "list:\n  - a\n  - b\nmetadata:\n  node_type: memory\n  type: project # trailing\n  originSessionId: sess-1",
                ),
            ),
            ("name: [unterminated", None),
        ];
        for (input, expected) in cases {
            assert_eq!(
                stamp(input, "sess-1").as_deref(),
                *expected,
                "stamp({input:?})"
            );
        }
    }

    #[test]
    fn an_unmodified_document_prints_like_the_library() {
        let cases: &[(&str, &str)] = &[
            (
                "name: foo\ndescription: bar",
                "name: foo\ndescription: bar\n",
            ),
            (
                "name: foo\n# comment\ndescription: bar\nmetadata:\n  type: user",
                "name: foo\n# comment\ndescription: bar\nmetadata:\n  type: user\n",
            ),
            (
                "name: \"quoted\"\ndescription: 'single'\ntags: [a, b]",
                "name: \"quoted\"\ndescription: 'single'\ntags: [ a, b ]\n",
            ),
            (
                "description: |\n  line one\n  line two\nname: x",
                "description: |\n  line one\n  line two\nname: x\n",
            ),
            ("a: 1\n\nb: 2", "a: 1\n\nb: 2\n"),
            ("metadata: {}", "metadata: {}\n"),
            ("metadata:", "metadata:\n"),
            (
                "name: x\nmetadata:\n  # keep me\n  type: feedback\n  extra: 1.50\n\nother: 0x1F",
                "name: x\nmetadata:\n  # keep me\n  type: feedback\n  extra: 1.50\n\nother: 0x1f\n",
            ),
            (
                "name: x\ndescription: a very long description that goes on and on and on past the eighty column limit of the stringifier",
                "name: x\ndescription: a very long description that goes on and on and on past the eighty\n  column limit of the stringifier\n",
            ),
            ("# top comment\n\nname: x", "# top comment\n\nname: x\n"),
            (
                "name: x # eol\nflag: True\nnothing: ~\nempty:",
                "name: x # eol\nflag: True\nnothing: ~\nempty:\n",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                &parse_document(input).to_yaml_string(),
                expected,
                "toString({input:?})"
            );
        }
    }

    #[test]
    fn stringify_examples_match_the_library() {
        use serde_json::json;
        let cases: Vec<(Value, &str)> = vec![
            (
                json!({"name": "a", "description": "Use when: needed", "args": ["x", "y"], "whenToUse": "multi\nline"}),
                "name: a\ndescription: \"Use when: needed\"\nargs:\n  - x\n  - y\nwhenToUse: |-\n  multi\n  line\n",
            ),
            (json!("plain"), "plain\n"),
            (json!("needs: quote"), "\"needs: quote\"\n"),
            (json!(42), "42\n"),
            (Value::Null, "null\n"),
            (json!([]), "[]\n"),
            (json!({}), "{}\n"),
            (json!([1, [2, 3], {"a": 1}]), "- 1\n- - 2\n  - 3\n- a: 1\n"),
            (json!({"a": {"b": {"c": []}}}), "a:\n  b:\n    c: []\n"),
            (
                json!({"mcpServers": [{"name": "srv", "command": "run", "args": ["--flag", "value with spaces"], "env": {"KEY": "v"}}]}),
                "mcpServers:\n  - name: srv\n    command: run\n    args:\n      - --flag\n      - value with spaces\n    env:\n      KEY: v\n",
            ),
        ];
        let narrow = StringifyOptions {
            line_width: 0,
            ..StringifyOptions::default()
        };
        for (value, expected) in &cases {
            assert_eq!(&stringify(value), expected);
            assert_eq!(&stringify_with(value, &narrow), expected);
        }
        let long = json!({"d": "word ".repeat(30).trim_end()});
        assert!(stringify(&long).lines().count() > 1);
        assert_eq!(stringify_with(&long, &narrow).lines().count(), 1);
    }

    #[test]
    fn parse_then_stringify_round_trips_values() {
        let value = parse("name: a\nlist:\n  - x\n  - {k: v}\ntext: |\n  one\n  two\nnum: 1.5\n")
            .unwrap_or_default();
        assert_eq!(parse(&stringify(&value)).unwrap_or_default(), value);
    }

    #[test]
    fn front_matter_is_split_like_the_callers_regular_expressions() {
        let cases: &[(&str, Option<&str>, &str)] = &[
            ("---\na: 1\n---\nbody", Some("a: 1"), "body"),
            ("---\r\na: 1\r\n---\r\nbody\r\n", Some("a: 1"), "body\r\n"),
            ("---\na: 1\n---", Some("a: 1"), ""),
            ("no front", None, "no front"),
            ("---\n---\nx", None, "---\n---\nx"),
            ("---\n\n---\nx", Some(""), "x"),
            ("---\na: 1\n----\nx\n---\ny", Some("a: 1\n----\nx"), "y"),
            ("---\na: 1\n--- \nx", None, "---\na: 1\n--- \nx"),
            ("---\na: 1", None, "---\na: 1"),
            ("\u{feff}---\na: 1\n---\nb", Some("a: 1"), "b"),
        ];
        for (text, front, rest) in cases {
            assert_eq!(split_front_matter(text), (*front, *rest), "split({text:?})");
        }
    }

    #[test]
    fn alias_expansion_is_limited_like_the_library() {
        let mut doc = String::from("base: &b [1, 2]\n");
        for i in 0..150 {
            doc.push_str(&format!("k{i}: *b\n"));
        }
        let error = parse(&doc).err().map(|e| e.text).unwrap_or_default();
        assert_eq!(
            error,
            "Excessive alias count indicates a resource exhaustion attack"
        );
    }
}

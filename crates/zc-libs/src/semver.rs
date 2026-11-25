//! Semantic versions: the port's replacement for the npm package `semver` (7.7.4) as ZCodium
//! uses it: `valid`, `coerce`, `parse`, `gt`, `lt`, `major` (plugin update checks and the
//! desktop auto updater), plus `satisfies` with node-semver's range grammar.
//!
//! Differences from `semver`:
//! - Functions that throw on an unparsable version (`gt`, `compare`, ...) return `None` here.
//! - Not ported: `loose` and `includePrerelease` options, `inc`, `diff`, `clean`, `intersects`,
//!   `subset`, `minVersion`, `maxSatisfying` and the other range utilities no caller uses.

use std::cmp::Ordering;
use std::fmt;

/// The largest integer a JavaScript number holds exactly; version components may not exceed it.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
/// Longest version string `semver` parses.
const MAX_LENGTH: usize = 256;

/// One dot-separated prerelease identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identifier {
    /// A number (no leading zeros).
    Numeric(u64),
    /// Letters, digits and hyphens with at least one non-digit.
    Alpha(String),
}

impl Identifier {
    fn compare(&self, other: &Identifier) -> Ordering {
        match (self, other) {
            (Identifier::Numeric(a), Identifier::Numeric(b)) => a.cmp(b),
            (Identifier::Numeric(_), Identifier::Alpha(_)) => Ordering::Less,
            (Identifier::Alpha(_), Identifier::Numeric(_)) => Ordering::Greater,
            (Identifier::Alpha(a), Identifier::Alpha(b)) => a.encode_utf16().cmp(b.encode_utf16()),
        }
    }
}

/// A parsed semantic version.
#[derive(Debug, Clone)]
pub struct Version {
    /// Major component.
    pub major: u64,
    /// Minor component.
    pub minor: u64,
    /// Patch component.
    pub patch: u64,
    /// Prerelease identifiers (after the `-`).
    pub prerelease: Vec<Identifier>,
    /// Build metadata identifiers (after the `+`); ignored by comparison.
    pub build: Vec<String>,
}

impl fmt::Display for Version {
    /// `major.minor.patch[-prerelease]`; build metadata is not printed (as `SemVer.version`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.prerelease.is_empty() {
            let parts: Vec<String> = self
                .prerelease
                .iter()
                .map(|id| match id {
                    Identifier::Numeric(n) => n.to_string(),
                    Identifier::Alpha(s) => s.clone(),
                })
                .collect();
            write!(f, "-{}", parts.join("."))?;
        }
        Ok(())
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// `SemVer.compare`: main version, then prerelease (a version without prerelease is
    /// greater); build metadata does not count.
    fn cmp(&self, other: &Self) -> Ordering {
        let main =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if main != Ordering::Equal {
            return main;
        }
        match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            (false, false) => {}
        }
        for (a, b) in self.prerelease.iter().zip(&other.prerelease) {
            let order = a.compare(b);
            if order != Ordering::Equal {
                return order;
            }
        }
        self.prerelease.len().cmp(&other.prerelease.len())
    }
}

/// `0|[1-9]\d*` within the safe integer range.
fn parse_component(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse::<u64>().ok().filter(|&n| n <= MAX_SAFE_INTEGER)
}

fn parse_prerelease_id(text: &str) -> Option<Identifier> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        return parse_component(text).map(Identifier::Numeric);
    }
    Some(Identifier::Alpha(text.to_string()))
}

impl Version {
    /// Parses a full version (`1.2.3`, `v1.2.3-beta.1+build`); surrounding white space and a
    /// leading `v` are accepted, as `new SemVer(string)` does. `None` when it is not a version.
    pub fn parse(text: &str) -> Option<Version> {
        if text.len() > MAX_LENGTH {
            return None;
        }
        let trimmed = text.trim_matches(is_js_space);
        let body = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let (rest, build) = match body.split_once('+') {
            Some((rest, build)) => (rest, Some(build)),
            None => (body, None),
        };
        let (main, pre) = match rest.split_once('-') {
            Some((main, pre)) => (main, Some(pre)),
            None => (rest, None),
        };
        let mut parts = main.split('.');
        let major = parse_component(parts.next()?)?;
        let minor = parse_component(parts.next()?)?;
        let patch = parse_component(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        let prerelease = match pre {
            Some(pre) => pre
                .split('.')
                .map(parse_prerelease_id)
                .collect::<Option<Vec<_>>>()?,
            None => Vec::new(),
        };
        let build = match build {
            Some(build) => {
                let ids: Vec<&str> = build.split('.').collect();
                if ids.iter().any(|id| {
                    id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }) {
                    return None;
                }
                ids.iter().map(|id| (*id).to_string()).collect()
            }
            None => Vec::new(),
        };
        Some(Version {
            major,
            minor,
            patch,
            prerelease,
            build,
        })
    }
}

/// JavaScript `\s` / `trim` white space.
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `semver.parse(text)`.
pub fn parse(text: &str) -> Option<Version> {
    Version::parse(text)
}

/// `semver.valid(text)`: the normalised version string (no `v`, no build metadata).
pub fn valid(text: &str) -> Option<String> {
    Version::parse(text).map(|v| v.to_string())
}

/// `semver.coerce(text)`: the first version-like number group in `text` as a full version
/// (`plugin-v1.4.2-final` is `1.4.2`, `v2` is `2.0.0`).
pub fn coerce(text: &str) -> Option<Version> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let digits_at =
        |start: usize| -> usize { text[start..].bytes().take_while(u8::is_ascii_digit).count() };
    // Candidate starts in regex order: at each index the `^` alternative, then one
    // non-digit character followed by the digits.
    let mut starts: Vec<usize> = Vec::new();
    for (n, &(byte, ch)) in chars.iter().enumerate() {
        if n == 0 {
            starts.push(byte);
        }
        if !ch.is_ascii_digit() {
            starts.push(byte + ch.len_utf8());
        }
    }
    if chars.is_empty() {
        return None;
    }
    for start in starts {
        let major_len = digits_at(start);
        if major_len == 0 || major_len > 16 {
            continue;
        }
        let major = &text[start..start + major_len];
        let end = start + major_len;
        let mut minor = "0";
        let mut patch = "0";
        let group = |from: usize| -> Option<(usize, usize)> {
            if text.as_bytes().get(from) != Some(&b'.') {
                return None;
            }
            let len = digits_at(from + 1);
            (1..=16).contains(&len).then_some((from + 1, len))
        };
        if let Some((at, len)) = group(end) {
            minor = &text[at..at + len];
            if let Some((at, len)) = group(at + len) {
                patch = &text[at..at + len];
            }
        }
        return Version::parse(&format!("{major}.{minor}.{patch}"));
    }
    None
}

/// `semver.compare(a, b)`: -1, 0 or 1; `None` when either is not a version.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    Some(Version::parse(a)?.cmp(&Version::parse(b)?))
}

/// `semver.gt(a, b)`.
pub fn gt(a: &str, b: &str) -> Option<bool> {
    compare(a, b).map(|o| o == Ordering::Greater)
}

/// `semver.gte(a, b)`.
pub fn gte(a: &str, b: &str) -> Option<bool> {
    compare(a, b).map(|o| o != Ordering::Less)
}

/// `semver.lt(a, b)`.
pub fn lt(a: &str, b: &str) -> Option<bool> {
    compare(a, b).map(|o| o == Ordering::Less)
}

/// `semver.lte(a, b)`.
pub fn lte(a: &str, b: &str) -> Option<bool> {
    compare(a, b).map(|o| o != Ordering::Greater)
}

/// `semver.eq(a, b)`.
pub fn eq(a: &str, b: &str) -> Option<bool> {
    compare(a, b).map(|o| o == Ordering::Equal)
}

/// `semver.major(text)`.
pub fn major(text: &str) -> Option<u64> {
    Version::parse(text).map(|v| v.major)
}

/// `semver.minor(text)`.
pub fn minor(text: &str) -> Option<u64> {
    Version::parse(text).map(|v| v.minor)
}

/// `semver.patch(text)`.
pub fn patch(text: &str) -> Option<u64> {
    Version::parse(text).map(|v| v.patch)
}

// ---------------------------------------------------------------------------------------------
// Ranges
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Gt,
    Gte,
    Lt,
    Lte,
}

/// One comparator of a range set; `version == None` matches everything.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Comparator {
    op: Op,
    version: Option<Version>,
}

impl Comparator {
    fn any() -> Comparator {
        Comparator {
            op: Op::Eq,
            version: None,
        }
    }

    fn is_any(&self) -> bool {
        self.version.is_none()
    }

    /// `<0.0.0-0`, which nothing satisfies.
    fn null_set() -> Comparator {
        Comparator {
            op: Op::Lt,
            version: Some(Version {
                major: 0,
                minor: 0,
                patch: 0,
                prerelease: vec![Identifier::Numeric(0)],
                build: Vec::new(),
            }),
        }
    }

    fn is_null_set(&self) -> bool {
        *self == Comparator::null_set()
    }

    fn test(&self, version: &Version) -> bool {
        let Some(bound) = &self.version else {
            return true;
        };
        let order = version.cmp(bound);
        match self.op {
            Op::Eq => order == Ordering::Equal,
            Op::Gt => order == Ordering::Greater,
            Op::Gte => order != Ordering::Less,
            Op::Lt => order == Ordering::Less,
            Op::Lte => order != Ordering::Greater,
        }
    }
}

/// A version with wildcard components (`1.2.x`, `1`, `*`).
#[derive(Debug, Clone, Default)]
struct Partial {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Vec<Identifier>,
}

fn is_x(text: &str) -> bool {
    matches!(text, "x" | "X" | "*")
}

fn partial_component(text: &str) -> Option<Option<u64>> {
    if is_x(text) {
        Some(None)
    } else {
        parse_component(text).map(Some)
    }
}

/// `[v=\s]*` major[.minor[.patch[-pre][+build]]] with `x` wildcards.
fn parse_partial(text: &str) -> Option<Partial> {
    let text = text.trim_start_matches(|c: char| c == 'v' || c == '=' || is_js_space(c));
    let (core, _build) = match text.split_once('+') {
        Some((core, build)) => (core, Some(build)),
        None => (text, None),
    };
    let (main, pre) = match core.split_once('-') {
        Some((main, pre)) => (main, Some(pre)),
        None => (core, None),
    };
    let mut parts = main.split('.');
    let mut out = Partial {
        major: partial_component(parts.next()?)?,
        ..Partial::default()
    };
    if let Some(minor) = parts.next() {
        out.minor = partial_component(minor)?;
        if let Some(patch) = parts.next() {
            out.patch = partial_component(patch)?;
            if parts.next().is_some() {
                return None;
            }
        } else if pre.is_some() {
            return None;
        }
    } else if pre.is_some() {
        return None;
    }
    if let Some(pre) = pre {
        out.pre = pre
            .split('.')
            .map(parse_prerelease_id)
            .collect::<Option<Vec<_>>>()?;
    }
    Some(out)
}

fn ver(major: u64, minor: u64, patch: u64, pre: &[Identifier]) -> Version {
    Version {
        major,
        minor,
        patch,
        prerelease: pre.to_vec(),
        build: Vec::new(),
    }
}

fn cmp_of(op: Op, version: Version) -> Comparator {
    Comparator {
        op,
        version: Some(version),
    }
}

fn zero_pre() -> Vec<Identifier> {
    vec![Identifier::Numeric(0)]
}

/// `>=lower <upper-0`.
fn between(lower: Version, upper: Version) -> Vec<Comparator> {
    vec![cmp_of(Op::Gte, lower), cmp_of(Op::Lt, upper)]
}

fn caret(p: &Partial) -> Vec<Comparator> {
    let Some(major) = p.major else {
        return vec![Comparator::any()];
    };
    let Some(minor) = p.minor else {
        return between(ver(major, 0, 0, &[]), ver(major + 1, 0, 0, &zero_pre()));
    };
    let Some(patch) = p.patch else {
        return if major == 0 {
            between(
                ver(major, minor, 0, &[]),
                ver(major, minor + 1, 0, &zero_pre()),
            )
        } else {
            between(ver(major, minor, 0, &[]), ver(major + 1, 0, 0, &zero_pre()))
        };
    };
    let upper = if major == 0 {
        if minor == 0 {
            ver(major, minor, patch + 1, &zero_pre())
        } else {
            ver(major, minor + 1, 0, &zero_pre())
        }
    } else {
        ver(major + 1, 0, 0, &zero_pre())
    };
    between(ver(major, minor, patch, &p.pre), upper)
}

fn tilde(p: &Partial) -> Vec<Comparator> {
    let Some(major) = p.major else {
        return vec![Comparator::any()];
    };
    let Some(minor) = p.minor else {
        return between(ver(major, 0, 0, &[]), ver(major + 1, 0, 0, &zero_pre()));
    };
    let Some(patch) = p.patch else {
        return between(
            ver(major, minor, 0, &[]),
            ver(major, minor + 1, 0, &zero_pre()),
        );
    };
    between(
        ver(major, minor, patch, &p.pre),
        ver(major, minor + 1, 0, &zero_pre()),
    )
}

/// A comparator with an optional operator and a possibly partial version (`replaceXRange`).
fn x_range(op: &str, p: &Partial) -> Vec<Comparator> {
    let any_x = p.major.is_none() || p.minor.is_none() || p.patch.is_none();
    let op = if op == "=" && any_x { "" } else { op };
    let Some(major) = p.major else {
        return if op == ">" || op == "<" {
            vec![Comparator::null_set()]
        } else {
            vec![Comparator::any()]
        };
    };
    if !op.is_empty() && any_x {
        let (mut m, mut mi, mut pa) = (major, p.minor.unwrap_or(0), 0u64);
        let minor_x = p.minor.is_none();
        let mut op_out = match op {
            ">" => Op::Gt,
            ">=" => Op::Gte,
            "<" => Op::Lt,
            _ => Op::Lte,
        };
        if op == ">" {
            op_out = Op::Gte;
            if minor_x {
                m += 1;
                mi = 0;
                pa = 0;
            } else {
                mi += 1;
                pa = 0;
            }
        } else if op == "<=" {
            op_out = Op::Lt;
            if minor_x {
                m += 1;
            } else {
                mi += 1;
            }
        }
        let pre = if op_out == Op::Lt {
            zero_pre()
        } else {
            Vec::new()
        };
        return vec![cmp_of(op_out, ver(m, mi, pa, &pre))];
    }
    if p.minor.is_none() {
        return between(ver(major, 0, 0, &[]), ver(major + 1, 0, 0, &zero_pre()));
    }
    let minor = p.minor.unwrap_or(0);
    if p.patch.is_none() {
        return between(
            ver(major, minor, 0, &[]),
            ver(major, minor + 1, 0, &zero_pre()),
        );
    }
    let patch = p.patch.unwrap_or(0);
    let op_out = match op {
        ">" => Op::Gt,
        ">=" => Op::Gte,
        "<" => Op::Lt,
        "<=" => Op::Lte,
        _ => Op::Eq,
    };
    vec![cmp_of(op_out, ver(major, minor, patch, &p.pre))]
}

/// Splits `>=1.2.3` into the operator and the rest.
fn split_operator(token: &str) -> (&str, &str) {
    for op in [">=", "<=", ">", "<", "="] {
        if let Some(rest) = token.strip_prefix(op) {
            return (op, rest);
        }
    }
    ("", token)
}

fn is_operator_only(token: &str) -> bool {
    matches!(token, ">" | ">=" | "<" | "<=" | "=" | "^" | "~" | "~>")
}

/// One white-space separated token of a range set as comparators (`None`: not a comparator).
fn parse_token(token: &str) -> Option<Vec<Comparator>> {
    if let Some(rest) = token.strip_prefix('^') {
        return parse_partial(rest).map(|p| caret(&p));
    }
    if let Some(rest) = token.strip_prefix("~>").or_else(|| token.strip_prefix('~')) {
        return parse_partial(rest).map(|p| tilde(&p));
    }
    let (op, rest) = split_operator(token);
    if rest.is_empty() {
        return if op.is_empty() {
            Some(vec![Comparator::any()])
        } else {
            None
        };
    }
    parse_partial(rest).map(|p| x_range(op, &p))
}

/// Replaces `A - B` hyphen ranges by the two comparators they stand for.
fn hyphen_range(from: &Partial, to: &Partial) -> Vec<Comparator> {
    let mut out = Vec::new();
    match (from.major, from.minor, from.patch) {
        (None, _, _) => {}
        (Some(m), None, _) => out.push(cmp_of(Op::Gte, ver(m, 0, 0, &[]))),
        (Some(m), Some(mi), None) => out.push(cmp_of(Op::Gte, ver(m, mi, 0, &[]))),
        (Some(m), Some(mi), Some(p)) => out.push(cmp_of(Op::Gte, ver(m, mi, p, &from.pre))),
    }
    match (to.major, to.minor, to.patch) {
        (None, _, _) => {}
        (Some(m), None, _) => out.push(cmp_of(Op::Lt, ver(m + 1, 0, 0, &zero_pre()))),
        (Some(m), Some(mi), None) => out.push(cmp_of(Op::Lt, ver(m, mi + 1, 0, &zero_pre()))),
        (Some(m), Some(mi), Some(p)) => out.push(cmp_of(Op::Lte, ver(m, mi, p, &to.pre))),
    }
    if out.is_empty() {
        out.push(Comparator::any());
    }
    out
}

/// A parsed version range (`new Range(text)`): alternatives of comparator sets.
#[derive(Debug, Clone)]
pub struct Range {
    sets: Vec<Vec<Comparator>>,
}

impl Range {
    /// Parses a range such as `^1.2.3`, `>=1.0.0 <2.0.0`, `1.x || 3 - 4`. `None` when no
    /// alternative contains a usable comparator (the library throws `Invalid SemVer Range`).
    pub fn parse(text: &str) -> Option<Range> {
        let mut sets: Vec<Vec<Comparator>> = text
            .split("||")
            .map(parse_set)
            .filter(|set| !set.is_empty())
            .collect();
        if sets.is_empty() {
            return None;
        }
        if sets.len() > 1 {
            let first = sets[0].clone();
            sets.retain(|set| !set[0].is_null_set());
            if sets.is_empty() {
                sets = vec![first];
            } else if sets.len() > 1
                && let Some(any) = sets
                    .iter()
                    .find(|set| set.len() == 1 && set[0].is_any())
                    .cloned()
            {
                sets = vec![any];
            }
        }
        Some(Range { sets })
    }

    /// `range.test(version)`, including the rule that a prerelease only satisfies a set that
    /// names a prerelease of the same `major.minor.patch`.
    pub fn test(&self, version: &Version) -> bool {
        self.sets.iter().any(|set| {
            if !set.iter().all(|c| c.test(version)) {
                return false;
            }
            if version.prerelease.is_empty() {
                return true;
            }
            set.iter().any(|c| {
                c.version.as_ref().is_some_and(|allowed| {
                    !allowed.prerelease.is_empty()
                        && (allowed.major, allowed.minor, allowed.patch)
                            == (version.major, version.minor, version.patch)
                })
            })
        })
    }
}

fn parse_set(text: &str) -> Vec<Comparator> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    // Merge `>=` `1.2.3` into one token and expand hyphen ranges.
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let token = raw[i];
        if is_operator_only(token) && i + 1 < raw.len() {
            tokens.push(format!("{token}{}", raw[i + 1]));
            i += 2;
            continue;
        }
        tokens.push(token.to_string());
        i += 1;
    }
    let mut comparators: Vec<Comparator> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if i + 2 < tokens.len()
            && tokens[i + 1] == "-"
            && let (Some(from), Some(to)) =
                (parse_partial(&tokens[i]), parse_partial(&tokens[i + 2]))
        {
            comparators.extend(hyphen_range(&from, &to));
            i += 3;
            continue;
        }
        if let Some(parsed) = parse_token(&tokens[i]) {
            comparators.extend(parsed);
        }
        i += 1;
    }
    if text.trim().is_empty() {
        comparators.push(Comparator::any());
    }
    // `>=0.0.0` is the same as no bound.
    for c in &mut comparators {
        if c.op == Op::Gte
            && c.version
                .as_ref()
                .is_some_and(|v| *v == ver(0, 0, 0, &[]) && v.prerelease.is_empty())
        {
            *c = Comparator::any();
        }
    }
    if comparators.iter().any(Comparator::is_null_set) {
        return vec![Comparator::null_set()];
    }
    let mut unique: Vec<Comparator> = Vec::new();
    for c in comparators {
        if !unique.contains(&c) {
            unique.push(c);
        }
    }
    if unique.len() > 1 {
        unique.retain(|c| !c.is_any());
    }
    unique
}

/// `semver.satisfies(version, range)`: false for an invalid version or range.
pub fn satisfies(version: &str, range: &str) -> bool {
    let (Some(version), Some(range)) = (Version::parse(version), Range::parse(range)) else {
        return false;
    };
    range.test(&version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_matches_the_package() {
        let cases: &[(&str, Option<&str>)] = &[
            ("1.2.3", Some("1.2.3")),
            (" v1.2.3 ", Some("1.2.3")),
            ("v1.2.3", Some("1.2.3")),
            ("=1.2.3", None),
            ("1.2", None),
            ("1.2.3-beta.1", Some("1.2.3-beta.1")),
            ("1.2.3+build.5", Some("1.2.3")),
            ("1.2.3-alpha.1+b", Some("1.2.3-alpha.1")),
            ("01.2.3", None),
            ("1.02.3", None),
            ("1.2.3-01", None),
            ("1.2.3-a.01", None),
            ("1.2.3-", None),
            ("1.2.3-0", Some("1.2.3-0")),
            ("1.2.3-0.0", Some("1.2.3-0.0")),
            ("1.2.3-a-b.c", Some("1.2.3-a-b.c")),
            ("1.2.3+", None),
            ("1.2.3+a..b", None),
            ("1.2.3.4", None),
            ("9007199254740991.0.0", Some("9007199254740991.0.0")),
            ("9007199254740992.0.0", None),
            ("", None),
            ("x", None),
            ("1.2.3-\u{3b2}", None),
        ];
        for (input, expected) in cases {
            assert_eq!(valid(input).as_deref(), *expected, "valid({input:?})");
        }
    }

    #[test]
    fn coerce_matches_the_package() {
        let cases: &[(&str, Option<&str>)] = &[
            ("1.2.3", Some("1.2.3")),
            ("v2", Some("2.0.0")),
            ("2", Some("2.0.0")),
            ("v1.2", Some("1.2.0")),
            ("1.2.3.4", Some("1.2.3")),
            ("1.2.3-beta", Some("1.2.3")),
            ("plugin-v1.4.2-final", Some("1.4.2")),
            ("abc", None),
            ("", None),
            ("3.x.1", Some("3.0.0")),
            ("10.20.30garbage", Some("10.20.30")),
            ("1234567890123456.1.1", Some("1234567890123456.1.1")),
            ("12345678901234567.1.1", Some("1.1.0")),
            ("1.12345678901234567", Some("1.0.0")),
            ("a1b2c3", Some("1.0.0")),
            ("0", Some("0.0.0")),
            ("  7.8  ", Some("7.8.0")),
            ("1.2.3.", Some("1.2.3")),
            ("version 4.5", Some("4.5.0")),
            ("9999999999999999.0.0", None),
            ("2.0.0-rc.1", Some("2.0.0")),
            ("v01.02.03", None),
            ("1..3", Some("1.0.0")),
            (".5", Some("5.0.0")),
        ];
        for (input, expected) in cases {
            let got = coerce(input).map(|v| v.to_string());
            assert_eq!(got.as_deref(), *expected, "coerce({input:?})");
        }
    }

    #[test]
    fn ordering_matches_the_package() {
        let cases: &[(&str, &str, i32)] = &[
            ("1.2.3", "1.2.4", -1),
            ("1.2.3", "1.2.3", 0),
            ("2.0.0", "1.9.9", 1),
            ("1.0.0-alpha", "1.0.0", -1),
            ("1.0.0-alpha", "1.0.0-alpha.1", -1),
            ("1.0.0-alpha.1", "1.0.0-alpha.beta", -1),
            ("1.0.0-beta.2", "1.0.0-beta.11", -1),
            ("1.0.0-rc.1", "1.0.0-beta.11", 1),
            ("1.0.0+a", "1.0.0+b", 0),
            ("1.0.0-1", "1.0.0-a", -1),
            ("1.0.0-a", "1.0.0-B", 1),
            ("10.0.0", "9.0.0", 1),
        ];
        for (a, b, expected) in cases {
            let got = compare(a, b).map(|o| o as i32);
            assert_eq!(got, Some(*expected), "compare({a:?}, {b:?})");
        }
        assert_eq!(gt("1.2.0", "1.1.9"), Some(true));
        assert_eq!(lt("1.2.0", "1.1.9"), Some(false));
        assert_eq!(gt("nope", "1.0.0"), None);
        assert_eq!(major("v3.4.5"), Some(3));
        assert_eq!(minor("v3.4.5"), Some(4));
        assert_eq!(patch("v3.4.5"), Some(5));
    }

    #[test]
    fn ranges_match_the_package() {
        let cases: &[(&str, &str, bool)] = &[
            ("1.2.3", "1.2.3", true),
            ("1.2.3", "=1.2.3", true),
            ("1.2.3", "1.2.4", false),
            ("1.2.3", ">=1.2.0", true),
            ("1.2.3", ">1.2.3", false),
            ("1.2.3", "<=1.2.3", true),
            ("1.2.3", "<1.2.3", false),
            ("1.2.3", "^1.0.0", true),
            ("2.0.0", "^1.0.0", false),
            ("1.9.9", "^1.2.3", true),
            ("1.2.2", "^1.2.3", false),
            ("0.2.3", "^0.2.0", true),
            ("0.3.0", "^0.2.0", false),
            ("0.0.3", "^0.0.3", true),
            ("0.0.4", "^0.0.3", false),
            ("1.2.9", "~1.2.3", true),
            ("1.3.0", "~1.2.3", false),
            ("1.9.0", "~1", true),
            ("2.0.0", "~1", false),
            ("1.2.3", "1.x", true),
            ("1.2.3", "1.2.x", true),
            ("1.3.0", "1.2.x", false),
            ("5.0.0", "*", true),
            ("5.0.0", "", true),
            ("5.0.0", "x", true),
            ("1.5.0", "1.2.3 - 2.3.4", true),
            ("2.3.5", "1.2.3 - 2.3.4", false),
            ("2.9.0", "1.2.3 - 2", true),
            ("3.0.0", "1.2.3 - 2", false),
            ("1.2.3", ">=1.0.0 <2.0.0", true),
            ("2.0.0", ">=1.0.0 <2.0.0", false),
            ("1.2.3", "<1.0.0 || >=1.2.0", true),
            ("0.5.0", "<1.0.0 || >=1.2.0", true),
            ("1.1.0", "<1.0.0 || >=1.2.0", false),
            ("1.2.3-beta", "^1.2.0", false),
            ("1.2.3-beta", ">=1.2.3-alpha", true),
            ("1.2.4-beta", ">=1.2.3-alpha", false),
            ("1.2.3-beta.2", "^1.2.3-beta.1", true),
            ("1.2.3", "^1.2.3-beta.1", true),
            ("2.0.0-0", "<2.0.0", false),
            ("1.0.0", ">=1", true),
            ("0.9.0", ">=1", false),
            ("1.0.0", "<=1", true),
            ("1.9.0", "<=1", true),
            ("2.0.0", "<=1", false),
            ("1.2.3", ">1.2", false),
            ("1.3.0", ">1.2", true),
            ("1.2.3", "invalid", false),
            ("1.2.3", ">= 1.0.0", true),
            ("1.2.3", ">=1.0.0   <=2.0.0", true),
            ("1.2.3", "^1.2.3 || ^2.0.0", true),
            ("2.1.0", "^1.2.3 || ^2.0.0", true),
            ("1.2.3", "v1.2.3", true),
            ("1.2.3", "1", true),
            ("1.2.3", "1.2", true),
            ("1.2.3", "~1.2", true),
            ("1.2.3", "^1", true),
            ("1.2.3", "^1.2", true),
            ("0.0.1", "^0", true),
            ("0.1.0", "^0", true),
            ("0.0.5", "^0.0", true),
            ("0.1.0", "^0.0", false),
        ];
        for (version, range, expected) in cases {
            assert_eq!(
                satisfies(version, range),
                *expected,
                "satisfies({version:?}, {range:?})"
            );
        }
    }

    #[test]
    fn the_plugin_update_rule_of_the_callers_holds() {
        // comparePluginVersions: coerce both, then semver.gt(latest, installed).
        let newer = |installed: &str, latest: &str| -> Option<bool> {
            let installed = coerce(installed).and_then(|v| valid(&v.to_string()))?;
            let latest = coerce(latest).and_then(|v| valid(&v.to_string()))?;
            gt(&latest, &installed)
        };
        assert_eq!(newer("1.0.0", "1.0.1"), Some(true));
        assert_eq!(newer("v2.0", "2.0.0"), Some(false));
        assert_eq!(newer("abc", "1.0.0"), None);
    }
}

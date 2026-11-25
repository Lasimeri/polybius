//! `String.prototype.replace` and `replaceAll` for a [`JsRegex`]: replacement patterns and the
//! closure form.
//!
//! No TypeScript file is ported here. A replacement string understands `$$` (a dollar sign),
//! `$&` (the match), `` $` `` (the text before the match), `$'` (the text after it), `$1` to
//! `$99` (a capture group) and `$<name>` (a named group), with the exact edge cases of
//! ECMAScript `GetSubstitution`: `$10` is group 10 only when there are at least ten groups and
//! otherwise group 1 followed by a `0`, `$0` and an out-of-range `$n` stay as written, a group
//! that did not take part is the empty string, `$<name>` is literal text when the expression has
//! no named groups. Test vectors were observed with `bun` (`lanes/f03/obs_regex.mjs`).

use crate::js_regex::{Captures, JsRegex};

/// Expands the replacement pattern `template` for one match (`GetSubstitution`).
pub fn expand_replacement(template: &str, captures: &Captures<'_>) -> String {
    let whole = captures.whole();
    let text = captures.haystack();
    let group_total = captures.len() - 1;
    let has_names = captures.has_named_groups();
    let bytes = template.as_bytes();
    let group_text = |index: usize| captures.get(index).map_or("", |group| group.as_str());
    let mut out = String::with_capacity(template.len() + whole.len());
    let mut scan = 0usize;
    while scan < template.len() {
        let Some(offset) = template[scan..].find('$') else {
            out.push_str(&template[scan..]);
            break;
        };
        let dollar = scan + offset;
        out.push_str(&template[scan..dollar]);
        let consumed = match bytes.get(dollar + 1) {
            Some(b'$') => {
                out.push('$');
                2
            }
            Some(b'&') => {
                out.push_str(whole.as_str());
                2
            }
            Some(b'`') => {
                out.push_str(&text[..whole.start()]);
                2
            }
            Some(b'\'') => {
                out.push_str(&text[whole.end()..]);
                2
            }
            Some(first @ b'0'..=b'9') => {
                let one = usize::from(first - b'0');
                let two = bytes
                    .get(dollar + 2)
                    .filter(|b| b.is_ascii_digit())
                    .map(|second| one * 10 + usize::from(second - b'0'));
                match two {
                    Some(index) if (1..=group_total).contains(&index) => {
                        out.push_str(group_text(index));
                        3
                    }
                    _ if (1..=group_total).contains(&one) => {
                        out.push_str(group_text(one));
                        2
                    }
                    _ => {
                        out.push('$');
                        1
                    }
                }
            }
            Some(b'<') if has_names => match template[dollar + 2..].find('>') {
                Some(length) => {
                    let name = &template[dollar + 2..dollar + 2 + length];
                    out.push_str(captures.name(name).map_or("", |group| group.as_str()));
                    2 + length + 1
                }
                None => {
                    out.push('$');
                    1
                }
            },
            _ => {
                out.push('$');
                1
            }
        };
        scan = dollar + consumed;
    }
    out
}

impl JsRegex {
    /// `text.replace(regex, replacement)`: every match when the expression has the `g` flag,
    /// otherwise only the first; `replacement` may use the `$` patterns described in the module
    /// notes. A sticky expression only replaces matches that follow each other from the start.
    pub fn replace(&self, text: &str, replacement: &str) -> String {
        self.replace_core(text, self.global(), |captures| {
            expand_replacement(replacement, captures)
        })
    }

    /// `text.replaceAll(regex, replacement)` without the `TypeError` for a non-global
    /// expression: every match is replaced whatever the `g` flag says.
    pub fn replace_all(&self, text: &str, replacement: &str) -> String {
        self.replace_core(text, true, |captures| {
            expand_replacement(replacement, captures)
        })
    }

    /// `text.replace(regex, (match, ...groups) => ...)`: the closure gets the groups of each
    /// match (`Captures::whole`, `get`, `name`, `Match::utf16_start`, `Captures::haystack`
    /// cover the arguments of the JavaScript callback) and returns the replacement text, which
    /// is used as is (no `$` patterns). Replaces every match when the expression has `g`,
    /// otherwise the first.
    pub fn replace_with<F>(&self, text: &str, replacement: F) -> String
    where
        F: FnMut(&Captures<'_>) -> String,
    {
        self.replace_core(text, self.global(), replacement)
    }

    /// [`JsRegex::replace_with`] for every match, whatever the `g` flag says.
    pub fn replace_all_with<F>(&self, text: &str, replacement: F) -> String
    where
        F: FnMut(&Captures<'_>) -> String,
    {
        self.replace_core(text, true, replacement)
    }

    fn replace_core<F>(&self, text: &str, all: bool, mut replacement: F) -> String
    where
        F: FnMut(&Captures<'_>) -> String,
    {
        let mut out = String::with_capacity(text.len());
        let mut copied = 0usize;
        let mut apply = |captures: &Captures<'_>| {
            let whole = captures.whole();
            out.push_str(&text[copied..whole.start()]);
            out.push_str(&replacement(captures));
            copied = whole.end();
        };
        if all {
            for captures in self.captures_iter(text) {
                apply(&captures);
            }
        } else if let Some(captures) = self.captures(text) {
            apply(&captures);
        }
        out.push_str(&text[copied..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(pattern: &str, flags: &str) -> JsRegex {
        match JsRegex::new(pattern, flags) {
            Ok(regex) => regex,
            Err(error) => panic!("/{pattern}/{flags} did not compile: {error}"),
        }
    }

    #[test]
    fn replace_matches_observed_javascript() {
        // (pattern, flags, text, replacement, text.replace(new RegExp(pattern, flags), replacement))
        let cases: &[(&str, &str, &str, &str, &str)] = &[
            ("b", "", "abcb", "X", "aXcb"),
            ("b", "g", "abcb", "X", "aXcX"),
            ("(a)(b)", "", "xaby", "$2$1", "xbay"),
            ("(a)(b)", "", "xaby", "[$&]", "x[ab]y"),
            ("(a)(b)", "", "xaby", "[$`|$']", "x[x|y]y"),
            ("(a)(b)", "", "xaby", "$$", "x$y"),
            ("(a)(b)", "", "xaby", "$$1", "x$1y"),
            ("(a)(b)", "", "xaby", "$0", "x$0y"),
            ("(a)(b)", "", "xaby", "$3", "x$3y"),
            ("(a)(b)", "", "xaby", "$10", "xa0y"),
            ("(a)(b)", "", "xaby", "$01", "xay"),
            ("(a)(b)", "", "xaby", "$001", "x$001y"),
            ("(a)", "", "xay", "$10", "xa0y"),
            ("(a)", "", "xay", "$11", "xa1y"),
            (
                "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)",
                "",
                "abcdefghij",
                "$10-$1",
                "j-a",
            ),
            (
                "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)",
                "",
                "abcdefghij",
                "$11",
                "a1",
            ),
            (
                "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)",
                "",
                "abcdefghij",
                "$010",
                "a0",
            ),
            ("(?<x>a)(?<y>b)", "", "xaby", "$<y>$<x>", "xbay"),
            ("(?<x>a)", "", "xay", "$<z>", "xy"),
            ("(?<x>a)", "", "xay", "$<x", "x$<xy"),
            ("(?<x>a)", "", "xay", "$<>", "xy"),
            ("(a)", "", "xay", "$<x>", "x$<x>y"),
            ("(a)", "", "xay", "$<", "x$<y"),
            ("(a)|(b)", "", "b", "[$1|$2]", "[|b]"),
            ("(a)|(b)", "g", "ab", "[$1|$2]", "[a|][|b]"),
            ("a", "", "a", "$", "$"),
            ("a", "", "a", "x$", "x$"),
            ("a", "", "a", "$x", "$x"),
            ("a", "", "a", "$&$&", "aa"),
            ("a", "", "bab", "$`", "bbb"),
            ("a", "", "bab", "$'", "bbb"),
            ("x*", "g", "abc", "-", "-a-b-c-"),
            ("x*", "", "abc", "-", "-abc"),
            ("", "g", "abc", "-", "-a-b-c-"),
            ("(?:)", "gu", "\u{1f600}a", "-", "-\u{1f600}-a-"),
            ("a*", "g", "baaac", "<$&>", "<>b<aaa><>c<>"),
            ("\\s+", "g", "a  b \t c", " ", "a b c"),
            ("^", "gm", "a\nb", "> ", "> a\n> b"),
            ("$", "gm", "a\nb", ";", "a;\nb;"),
            ("(\\w+)@(\\w+)", "", "joe@host", "$2:$1", "host:joe"),
            ("\\.", "g", "a.b.c", "\\", "a\\b\\c"),
            ("\\\\", "g", "a\\b", "/", "a/b"),
            ("o", "g", "foo", "$&$&", "foooo"),
            ("(o)", "g", "foo", "$1$1", "foooo"),
            ("", "", "", "x", "x"),
            ("x", "", "", "y", ""),
            ("a", "y", "ba", "X", "ba"),
            ("a", "gy", "aab", "X", "XXb"),
            ("a", "gy", "baa", "X", "baa"),
            ("(\\d+)", "g", "a1b22", "<$1>", "a<1>b<22>"),
            ("B", "gi", "abBb", "x", "axxx"),
        ];
        for (pattern, flags, text, replacement, expected) in cases {
            let regex = compile(pattern, flags);
            assert_eq!(
                &regex.replace(text, replacement),
                expected,
                "{text:?}.replace(/{pattern}/{flags}, {replacement:?})"
            );
        }
    }

    #[test]
    fn replace_all_ignores_the_global_flag() {
        let regex = compile("b", "");
        assert_eq!(regex.replace("abcb", "X"), "aXcb");
        assert_eq!(regex.replace_all("abcb", "X"), "aXcX");
        assert_eq!(
            compile("a*", "").replace_all("baaac", "<$&>"),
            "<>b<aaa><>c<>"
        );
    }

    #[test]
    fn closure_form_sees_groups_and_offsets() {
        let regex = compile("(?<word>[a-z]+)(\\d)?", "g");
        let mut seen: Vec<(usize, String, Option<String>)> = Vec::new();
        let out = regex.replace_with("ab1 \u{1f600}cd", |captures| {
            let whole = captures.whole();
            let digit = captures.get(2).map(|m| m.as_str().to_owned());
            seen.push((whole.utf16_start(), whole.as_str().to_owned(), digit));
            captures
                .name("word")
                .map_or(String::new(), |m| m.as_str().to_uppercase())
        });
        assert_eq!(out, "AB \u{1f600}CD");
        assert_eq!(
            seen,
            [
                (0, "ab1".to_owned(), Some("1".to_owned())),
                (6, "cd".to_owned(), None),
            ]
        );
    }

    #[test]
    fn closure_result_is_not_expanded() {
        let regex = compile("a", "g");
        assert_eq!(regex.replace_with("aa", |_| "$&$1".to_owned()), "$&$1$&$1");
    }

    #[test]
    fn closure_form_without_g_replaces_the_first_match_only() {
        let regex = compile("a", "");
        assert_eq!(regex.replace_with("aaa", |_| "b".to_owned()), "baa");
        assert_eq!(regex.replace_all_with("aaa", |_| "b".to_owned()), "bbb");
    }

    #[test]
    fn expand_replacement_directly() {
        let regex = compile("(?<a>x)(y)?", "");
        let captures = regex.captures("1xz").unwrap_or_else(|| panic!("no match"));
        assert_eq!(expand_replacement("[$<a>|$2|$1|$&]", &captures), "[x||x|x]");
        assert_eq!(expand_replacement("$`/$'", &captures), "1/z");
        assert_eq!(expand_replacement("no dollars", &captures), "no dollars");
        assert_eq!(expand_replacement("", &captures), "");
        assert_eq!(
            expand_replacement("caf\u{e9} $1 \u{4e2d}", &captures),
            "caf\u{e9} x \u{4e2d}"
        );
    }

    #[test]
    fn replacement_never_panics_on_odd_templates() {
        let regex = compile("(a)", "g");
        for template in [
            "$", "$$$", "$<", "$<>", "$1$", "$9", "$99", "$\u{e9}", "\u{e9}$", "$`$'$&",
        ] {
            let _ = regex.replace("banana", template);
        }
    }
}

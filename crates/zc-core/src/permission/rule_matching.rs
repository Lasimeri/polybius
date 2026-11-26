//! Port of `apps/zcode-cli/packages/core/src/permission/rule-matching.ts`: the wildcard pattern
//! of a permission rule and the domain subject of a WebFetch URL.

use zc_net::url::Url;
use zc_regex::JsRegex;

/// The regular expression of a rule content with `*` wildcards: every other character is
/// literal, the whole subject must match (`^...$`, no flags). `None` only if the pattern could
/// not be compiled, which escaping rules out.
pub fn wildcard_to_reg_exp(pattern: &str) -> Option<JsRegex> {
    let escaped: Vec<String> = pattern
        .split('*')
        .map(|part| {
            let mut out = String::with_capacity(part.len());
            for c in part.chars() {
                if ".*+?^${}()|[]\\".contains(c) {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        })
        .collect();
    JsRegex::new(&format!("^{}$", escaped.join(".*")), "").ok()
}

/// `domain:<hostname>` of a URL (lower case, without a trailing dot); `None` for a URL that
/// does not parse or has no host.
pub fn domain_rule_subject(url: &str) -> Option<String> {
    let parsed = Url::parse(url.trim_matches(zc_json::number::is_js_whitespace)).ok()?;
    let hostname = parsed.hostname().to_lowercase();
    let hostname = hostname.strip_suffix('.').unwrap_or(&hostname);
    (!hostname.is_empty()).then(|| format!("domain:{hostname}"))
}

/// The subjects a WebFetch rule is matched against: the URL's domain subject.
pub fn web_fetch_rule_subjects(url: &str) -> Vec<String> {
    domain_rule_subject(url).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values printed by the original (lanes/t3/permission_probe.ts, `rule-matching` lines).
    #[test]
    fn wildcards_and_domains_are_the_originals() {
        let matches = |pattern: &str, subject: &str| {
            wildcard_to_reg_exp(pattern).is_some_and(|regex| regex.is_match(subject))
        };
        assert!(matches("git push*", "git push origin main"));
        assert!(!matches("git push*", "git pull"));
        assert!(matches("a.b*", "a.b.c"));
        assert!(!matches("a.b*", "axb"));
        assert!(matches("*.rs", "src/main.rs"));
        assert!(!matches("x*", "x\ny"));
        assert!(matches("(a)+[b]", "(a)+[b]"));
        assert_eq!(
            domain_rule_subject(" https://Docs.Rust-Lang.org./std "),
            Some("domain:docs.rust-lang.org".to_string())
        );
        assert_eq!(domain_rule_subject("not a url"), None);
        assert_eq!(domain_rule_subject("file:///etc/passwd"), None);
        assert_eq!(
            web_fetch_rule_subjects("http://127.0.0.1:8080/x"),
            ["domain:127.0.0.1"]
        );
    }
}

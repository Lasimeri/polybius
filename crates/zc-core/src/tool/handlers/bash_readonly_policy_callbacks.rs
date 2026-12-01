//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-callbacks.ts`:
//! the per-command checks of the read-only policy (`additionalCommandIsDangerousCallback`), and
//! `js_test`, the compiled-once JavaScript regular expressions the policy files share.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use zc_regex::JsRegex;

pub use super::bash_readonly_policy_git_callbacks::*;

/// Compiled policy patterns by (source, flags).
type RegexCache = Mutex<HashMap<(&'static str, &'static str), Arc<JsRegex>>>;

/// A regular expression of the policy, compiled once (source and flags as in the original).
pub(crate) fn js_regex(source: &'static str, flags: &'static str) -> Arc<JsRegex> {
    static CACHE: OnceLock<RegexCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(regex) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&(source, flags))
    {
        return Arc::clone(regex);
    }
    let regex = Arc::new(JsRegex::new(source, flags).expect("a policy pattern is valid"));
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert((source, flags), Arc::clone(&regex));
    regex
}

/// `/source/.test(text)`.
pub(crate) fn js_test(source: &'static str, text: &str) -> bool {
    js_regex(source, "").is_match(text)
}

fn arg(args: &[String], index: usize) -> &str {
    args.get(index).map_or("", String::as_str)
}

/// `sed`'s in-place option in any of its spellings.
pub fn is_sed_in_place_option(word: &str) -> bool {
    word.starts_with("-i") || word == "--in-place" || word.starts_with("--in-place=")
}

/// `jq`: options that read files or the environment, and filters that use `$ENV`, `env`,
/// `include` or `import`.
pub fn jq_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if current.is_empty() {
            index += 1;
            continue;
        }
        if is_jq_dangerous_option(current) {
            return true;
        }
        if current == "--" {
            return jq_filter_is_dangerous(arg(args, index + 1));
        }
        if current == "--indent" {
            index += 2;
            continue;
        }
        if current.starts_with('-') {
            index += 1;
            continue;
        }
        return jq_filter_is_dangerous(current);
    }
    false
}

fn is_jq_dangerous_option(word: &str) -> bool {
    word.starts_with("-f")
        || word.starts_with("-L")
        || [
            "--argfile",
            "--from-file",
            "--library-path",
            "--rawfile",
            "--run-tests",
            "--slurpfile",
        ]
        .iter()
        .any(|option| word == *option || word.starts_with(&format!("{option}=")))
}

fn jq_filter_is_dangerous(filter: &str) -> bool {
    js_test(r"\$ENV\b", filter)
        || js_test(r"(^|[^A-Za-z0-9_$.])env(?=$|[^A-Za-z0-9_])", filter)
        || js_test(
            r"(^|[^A-Za-z0-9_])(?:include|import)(?=$|[^A-Za-z0-9_])",
            filter,
        )
}

/// `sed`: in-place editing, or a script with a `w` command.
pub fn sed_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let mut first_script_seen = false;
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if current.is_empty() {
            index += 1;
            continue;
        }
        if is_sed_in_place_option(current) {
            return true;
        }
        if current == "-e" || current == "--expression" {
            index += 1;
            if sed_script_writes_to_file(arg(args, index)) {
                return true;
            }
            index += 1;
            continue;
        }
        if let Some(script) = current.strip_prefix("--expression=") {
            if sed_script_writes_to_file(script) {
                return true;
            }
            index += 1;
            continue;
        }
        if current == "-l" || current == "--line-length" {
            index += 2;
            continue;
        }
        if current.starts_with("--line-length=") {
            index += 1;
            continue;
        }
        if current == "--" {
            return sed_script_writes_to_file(arg(args, index + 1));
        }
        if !current.starts_with('-') && !first_script_seen {
            first_script_seen = true;
            if sed_script_writes_to_file(current) {
                return true;
            }
        }
        index += 1;
    }
    false
}

fn sed_script_writes_to_file(script: &str) -> bool {
    js_test(r"(?:^|[;{\n])\s*(?:[0-9,$!+~-]+)?\s*w(?:\s|$)", script)
}

/// `date`: an operand that does not start with `+` would set the clock.
pub fn date_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let value_flags = ["-d", "--date", "-r", "--reference", "--rfc-3339"];
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if current.starts_with("--") && current.contains('=') {
            index += 1;
            continue;
        }
        if current.starts_with('-') {
            index += if value_flags.contains(&current) { 2 } else { 1 };
            continue;
        }
        if !current.starts_with('+') {
            return true;
        }
        index += 1;
    }
    false
}

/// `ps`: a BSD option word with `e` (shows the environment).
pub fn ps_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    args.iter()
        .any(|arg| !arg.starts_with('-') && js_test("^[a-zA-Z]*e[a-zA-Z]*$", arg))
}

/// `pyright --watch`.
pub fn pyright_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--watch" || arg == "-w")
}

/// `man` with a path (it would render a file) unless it is an apropos search.
pub fn man_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let apropos_flags = ["-k", "-f", "--apropos", "--whatis"];
    let value_flags = ["-S", "-s"];
    let mut is_apropos = false;
    let mut after_double_dash = false;
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if !after_double_dash && current == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if !after_double_dash && current.starts_with('-') && current != "-" {
            if apropos_flags.contains(&current) {
                is_apropos = true;
            }
            if value_flags.contains(&current) {
                index += 1;
            }
            index += 1;
            continue;
        }
        after_double_dash = true;
        if current.contains('/') {
            return !is_apropos;
        }
        index += 1;
    }
    false
}

/// The host of `user@host:port` (`slice(indexOf("@") + 1).split(":")[0]`).
fn lsof_host(text: &str) -> &str {
    let after = text.find('@').map_or(text, |at| &text[at + 1..]);
    after.split(':').next().unwrap_or("")
}

/// `lsof`: `+m` (writes a mount supplement) and network selections by host name (resolution).
pub fn lsof_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    for (index, current) in args.iter().enumerate() {
        if current.starts_with("+m") {
            return true;
        }
        if js_test(r"^-[a-zA-Z]*i\S*@", current) && js_test("[a-zA-Z]", lsof_host(current)) {
            return true;
        }
        if js_test("^-[a-zA-Z]*i$", current) {
            let next = arg(args, index + 1);
            if next.contains('@') && js_test("[a-zA-Z]", lsof_host(next)) {
                return true;
            }
        }
    }
    false
}

const TPUT_DANGEROUS_CAPABILITIES: [&str; 24] = [
    "clear", "flash", "if", "init", "iprog", "is1", "is2", "is3", "mc0", "mc4", "mc5", "mc5i",
    "mc5p", "pfkey", "pfloc", "pfx", "pfxl", "reset", "rf", "rmcup", "rs1", "rs2", "rs3", "smcup",
];

/// `tput`: `-S` (capabilities from stdin) and capabilities that write to the terminal.
pub fn tput_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let mut after_double_dash = false;
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if current == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if !after_double_dash && current.starts_with('-') {
            if current == "-S" {
                return true;
            }
            if !current.starts_with("--")
                && zc_json::utf16::len(current) > 2
                && current.contains('S')
            {
                return true;
            }
            index += if current == "-T" { 2 } else { 1 };
            continue;
        }
        if TPUT_DANGEROUS_CAPABILITIES.contains(&current) {
            return true;
        }
        index += 1;
    }
    false
}

/// `ss`: a filter that names a host or a service (name resolution).
pub fn ss_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let keywords = "^(dst|src|dport|sport|and|or|not|eq|ne|ge|le|gt|lt|autobound|state|exclude|dev|fwmark|cgroup)$";
    let value_keywords = "^(state|exclude|dport|sport|dev|fwmark|cgroup)$";
    let value_flags = "^(-f|--family|-A|--query|--socket)$";
    let mut positional: Vec<&str> = Vec::new();
    let mut after_double_dash = false;
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if !after_double_dash && current == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if !after_double_dash && current.starts_with('-') {
            if js_test(value_flags, current) {
                index += 1;
            }
            index += 1;
            continue;
        }
        positional.push(current);
        index += 1;
    }
    let joined = positional.join(" ");
    let tokens: Vec<String> = js_regex(r"[\s()=!<>&|,]+", "")
        .split(&joined)
        .into_iter()
        .filter(|token| !token.is_empty())
        .collect();
    let mut skip_value = false;
    for token in &tokens {
        if skip_value {
            skip_value = false;
            continue;
        }
        if js_test(keywords, token) {
            skip_value = js_test(value_keywords, token);
            continue;
        }
        if js_test("[g-zG-Z]", token)
            || (js_test("[a-fA-F]", token) && (token.contains('.') || !token.contains(':')))
        {
            return true;
        }
    }
    false
}

const TEST_NUMERIC_OPERATORS: [&str; 6] = ["-eq", "-ne", "-lt", "-le", "-gt", "-ge"];
const TEST_SAFE_NUMBER: &str = "^-?(0[xX][0-9a-fA-F]+|[0-9]+#[0-9a-zA-Z]+|[0-9]+)$";

/// `test` / `[` / `[[`: `-v`, `-R`, `-a`, `-o`, a `[`, and numeric operands that are not plain
/// numbers (bash evaluates them as arithmetic, which can expand and assign).
pub fn test_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    if args
        .iter()
        .any(|arg| arg == "-v" || arg == "-R" || arg == "-a" || arg == "-o" || arg.contains('['))
    {
        return true;
    }
    for (index, current) in args.iter().enumerate() {
        if TEST_NUMERIC_OPERATORS.contains(&current.as_str()) {
            let before = index.checked_sub(1).and_then(|before| args.get(before));
            for value in [before, args.get(index + 1)].into_iter().flatten() {
                if !js_test(TEST_SAFE_NUMBER, value) {
                    return true;
                }
            }
        }
        if current == "-t"
            && let Some(value) = args.get(index + 1)
            && !js_test(TEST_SAFE_NUMBER, value)
        {
            return true;
        }
    }
    false
}

pub const XARGS_TARGET_COMMANDS: [&str; 8] = [
    "echo", "printf", "wc", "grep", "egrep", "fgrep", "head", "tail",
];
const XARGS_VALUE_FLAGS: [&str; 7] = ["-I", "-n", "-P", "-L", "-s", "-E", "-d"];

/// `xargs`: the command it runs must be one of `XARGS_TARGET_COMMANDS`.
pub fn xargs_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let mut index = 0;
    while index < args.len() {
        let mut current = arg(args, index);
        if current.is_empty() {
            index += 1;
            continue;
        }
        if current == "--" && index + 1 < args.len() {
            index += 1;
            current = arg(args, index);
        }
        if current.starts_with('-') && current != "-" {
            if XARGS_VALUE_FLAGS.contains(&current) {
                index += 1;
            }
            index += 1;
            continue;
        }
        return !XARGS_TARGET_COMMANDS.contains(&current);
    }
    false
}

/// `gh`: an argument that names another host or repository (`://`, `@`, two slashes).
pub fn gh_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    for current in args {
        if current.is_empty() {
            continue;
        }
        let mut value = current.as_str();
        if current.starts_with('-') {
            let Some(equals) = current.find('=') else {
                continue;
            };
            value = &current[equals + 1..];
            if value.is_empty() {
                continue;
            }
        }
        if !value.contains('/') && !value.contains("://") && !value.contains('@') {
            continue;
        }
        if value.contains("://") || value.contains('@') {
            return true;
        }
        if value.matches('/').count() >= 2 {
            return true;
        }
    }
    false
}

const DOCKER_DANGEROUS_GLOBAL_FLAGS: [&str; 8] = [
    "-H",
    "-c",
    "--config",
    "--context",
    "--host",
    "--tlscacert",
    "--tlscert",
    "--tlskey",
];

/// `docker`: options that reach another daemon or read other credentials.
pub fn docker_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    has_dangerous_docker_option(args)
}

/// `hasDangerousDockerOption`.
pub fn has_dangerous_docker_option(args: &[String]) -> bool {
    let short_flags: Vec<char> = DOCKER_DANGEROUS_GLOBAL_FLAGS
        .iter()
        .filter(|flag| flag.len() == 2)
        .filter_map(|flag| flag.chars().nth(1))
        .collect();
    args.iter().any(|current| {
        if DOCKER_DANGEROUS_GLOBAL_FLAGS.iter().any(|flag| {
            current == flag
                || current.starts_with(&format!("{flag}="))
                || (flag.len() == 2
                    && zc_json::utf16::len(current) > 2
                    && current.starts_with(flag))
        }) {
            return true;
        }
        if let Some(captures) = js_regex("^-([A-Za-z]+)", "").captures(current)
            && let Some(flags) = captures.get(1)
            && flags.as_str().len() >= 2
        {
            return flags
                .as_str()
                .chars()
                .any(|flag| short_flags.contains(&flag));
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn the_callbacks_flag_what_the_original_flags() {
        assert!(jq_command_is_dangerous("", &args(&["-n", "$ENV.HOME"])));
        assert!(jq_command_is_dangerous("", &args(&["--rawfile", "a", "b"])));
        assert!(!jq_command_is_dangerous("", &args(&["-r", ".name"])));
        assert!(sed_command_is_dangerous("", &args(&["-n", "1w out"])));
        assert!(!sed_command_is_dangerous("", &args(&["-n", "1,5p"])));
        assert!(date_command_is_dangerous("", &args(&["0101"])));
        assert!(!date_command_is_dangerous("", &args(&["+%s"])));
        assert!(xargs_command_is_dangerous("", &args(&["rm"])));
        assert!(!xargs_command_is_dangerous("", &args(&["-n", "1", "wc"])));
        assert!(gh_command_is_dangerous("", &args(&["--repo=https://x"])));
        assert!(has_dangerous_docker_option(&args(&["-H", "x"])));
        assert!(has_dangerous_docker_option(&args(&["-aH"])));
        assert!(test_command_is_dangerous("", &args(&["a", "-eq", "b"])));
        assert!(!test_command_is_dangerous("", &args(&["1", "-eq", "2"])));
        assert!(ss_command_is_dangerous("", &args(&["dst", "example.com"])));
        assert!(!ss_command_is_dangerous("", &args(&["state", "listening"])));
    }
}

//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/word.ts`: the literal reading
//! of one shell word that the parser located. No expansion is performed, and an unknown word
//! is never taken for a known option.

/// What is known about one word of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandWord {
    /// The word with its quotes and escapes removed.
    pub value: String,
    /// The shell would change it: an expansion, a glob, a brace, a tilde, or an open quote.
    pub dynamic: bool,
    /// It holds `*`, `?` or `[` outside quotes.
    pub has_unquoted_glob: bool,
    /// Where it starts in the command, in UTF-16 code units.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
}

/// Reads `text` as one POSIX shell word.
pub fn literal_posix_word(text: &str, start: usize, end: usize) -> CommandWord {
    let chars: Vec<char> = text.chars().collect();
    let mut value = String::new();
    let mut quote: Option<char> = None;
    let mut dynamic = false;
    let mut has_unquoted_glob = false;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if quote == Some(c) {
            quote = None;
            index += 1;
            continue;
        }
        if quote != Some('\'') && c == '\\' {
            let Some(&next) = chars.get(index + 1) else {
                dynamic = true;
                break;
            };
            if quote.is_none() || matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                if next != '\n' {
                    value.push(next);
                }
                index += 2;
                continue;
            }
        }
        if quote.is_none() && (c == '\'' || c == '"') {
            quote = Some(c);
            index += 1;
            continue;
        }
        if quote != Some('\'') && (c == '$' || c == '`') {
            dynamic = true;
        }
        if quote.is_none() && matches!(c, '*' | '?' | '[' | '{' | '}' | '~') {
            dynamic = true;
        }
        if quote.is_none() && matches!(c, '*' | '?' | '[') {
            has_unquoted_glob = true;
        }
        value.push(c);
        index += 1;
    }
    CommandWord {
        value,
        dynamic: dynamic || quote.is_some(),
        has_unquoted_glob,
        start,
        end,
    }
}

/// The file name of a command word, or `None` when the shell would still change the word.
pub fn command_basename(word: &CommandWord, windows: bool) -> Option<String> {
    if word.dynamic {
        return None;
    }
    if windows {
        let name = word.value.rsplit(['\\', '/']).next().unwrap_or("");
        let lower = name.to_lowercase();
        Some(match lower.strip_suffix(".exe") {
            Some(stem) => stem.to_string(),
            None => lower,
        })
    } else {
        Some(word.value.rsplit('/').next().unwrap_or("").to_string())
    }
}

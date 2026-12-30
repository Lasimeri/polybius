//! This program's own names of the environment (ruling R-ROOT-1). Not a port of a file of the
//! original.
//!
//! The original reads its settings from variables named `ZCODE_X` and, for some, `ZCODIUM_X`.
//! This program reads the same settings under `POLYBIUS_X` first: when the process environment
//! is captured ([`process_env`]), every `POLYBIUS_X` is also entered under each of the
//! original's prefixes and replaces a variable of that name that is set. The code ported from
//! the original then reads the original's names from the captured record, unchanged, and a
//! child process started from the record sees all the names.
//!
//! The screen's own variables ([`OWN_VARIABLES`]) are not names of settings of the original
//! and are never entered under the original's prefixes: `POLYBIUS_BASE_URL` is the model
//! endpoint of the chat screen, the original's `ZCODE_BASE_URL` is another setting.
//!
//! Production code captures the process environment only here; a test of the workspace
//! (`tests/data_root_names.rs`) fails on a capture elsewhere.

use std::collections::BTreeMap;

/// The prefix of this program's variable names.
pub const PORT_PREFIX: &str = "POLYBIUS_";
/// The prefixes of the original's variable names.
pub const ORIGINAL_PREFIXES: [&str; 2] = ["ZCODE_", "ZCODIUM_"];

/// The variables of this program that are not names of the original's settings, without the
/// prefix, sorted.
pub const OWN_VARIABLES: &[&str] = &[
    "API_KEY",
    "AUTO_COMPACT",
    "BASE_URL",
    "BUN",
    "CONTEXT_WINDOW",
    "DEFAULT_BASE_URL",
    "MEMORY",
    "MODE",
    "MODEL",
    "RUNTIME",
    "SAVE",
    "SYSTEM",
];

/// The rest of a name after `prefix` when the name can be paired with another prefix: not
/// empty and not one of the screen's own variables.
fn paired_rest<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(prefix)?;
    (!rest.is_empty() && OWN_VARIABLES.binary_search(&rest).is_err()).then_some(rest)
}

/// The original's names that a variable of this program stands for: `POLYBIUS_X` gives
/// `ZCODE_X` and `ZCODIUM_X`; `None` for one of the screen's own variables and for any other
/// name.
pub fn original_names(name: &str) -> Option<[String; 2]> {
    paired_rest(name, PORT_PREFIX)
        .map(|rest| ORIGINAL_PREFIXES.map(|prefix| format!("{prefix}{rest}")))
}

/// The pairs of an environment with this program's names entered under the original's: every
/// pair stays, and each `POLYBIUS_X` is also entered as `ZCODE_X` and as `ZCODIUM_X`,
/// replacing a variable of that name in the input (also when the value is empty: a variable
/// that is set wins).
pub fn with_port_names<I, C>(pairs: I) -> C
where
    I: IntoIterator<Item = (String, String)>,
    C: FromIterator<(String, String)>,
{
    let mut record: BTreeMap<String, String> = pairs.into_iter().collect();
    let entered: Vec<(String, String)> = record
        .iter()
        .filter_map(|(name, value)| Some((original_names(name)?, value)))
        .flat_map(|(names, value)| names.map(|name| (name, value.clone())))
        .collect();
    record.extend(entered);
    record.into_iter().collect()
}

/// The process environment as this program reads it: [`with_port_names`] of the process's
/// variables. Like `std::env::vars`, it panics on a name or value that is not valid Unicode.
pub fn process_env<C: FromIterator<(String, String)>>() -> C {
    with_port_names(std::env::vars())
}

/// One variable of the process environment by one of the original's names: the value of
/// `POLYBIUS_X` when that is set, else the value of the given name (a value that is not valid
/// Unicode is read with replacement characters). A name without a prefix of the original is
/// read as it is.
pub fn process_var(original: &str) -> Option<String> {
    let lossy =
        |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    ORIGINAL_PREFIXES
        .iter()
        .find_map(|prefix| paired_rest(original, prefix))
        .and_then(|rest| lossy(&format!("{PORT_PREFIX}{rest}")))
        .or_else(|| lossy(original))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn the_own_variables_are_sorted() {
        let mut sorted = OWN_VARIABLES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, OWN_VARIABLES);
    }

    #[test]
    fn a_name_of_this_program_stands_for_the_originals_unless_it_is_the_screens_own() {
        assert_eq!(
            original_names("POLYBIUS_STORAGE_DIR"),
            Some([
                "ZCODE_STORAGE_DIR".to_string(),
                "ZCODIUM_STORAGE_DIR".to_string()
            ])
        );
        assert_eq!(original_names("POLYBIUS_BASE_URL"), None);
        assert_eq!(original_names("POLYBIUS_"), None);
        assert_eq!(original_names("ZCODE_STORAGE_DIR"), None);
        assert_eq!(original_names("HOME"), None);
    }

    #[test]
    fn this_programs_name_wins_and_every_pair_stays() {
        let record: BTreeMap<String, String> = with_port_names(pairs(&[
            ("HOME", "/h"),
            ("ZCODE_STORAGE_DIR", "/z"),
            ("POLYBIUS_STORAGE_DIR", "/p"),
            ("ZCODE_LOG_LEVEL", "debug"),
            ("POLYBIUS_SESSION_DB_PATH", ""),
            ("ZCODE_SESSION_DB_PATH", "/z/db"),
            ("POLYBIUS_BASE_URL", "http://127.0.0.1:1/v1"),
            ("ZCODE_BASE_URL", "https://original.example"),
        ]));
        let got: Vec<(&str, &str)> = record
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("HOME", "/h"),
                ("POLYBIUS_BASE_URL", "http://127.0.0.1:1/v1"),
                ("POLYBIUS_SESSION_DB_PATH", ""),
                ("POLYBIUS_STORAGE_DIR", "/p"),
                ("ZCODE_BASE_URL", "https://original.example"),
                ("ZCODE_LOG_LEVEL", "debug"),
                ("ZCODE_SESSION_DB_PATH", ""),
                ("ZCODE_STORAGE_DIR", "/p"),
                ("ZCODIUM_SESSION_DB_PATH", ""),
                ("ZCODIUM_STORAGE_DIR", "/p"),
            ]
        );
    }
}

//! Port of `packages/services/src/providers/codexConfigToml.ts` (233 lines).
//!
//! The text of another program's `config.toml`: smol-toml's text, but with each provider's
//! `http_headers` as an inline table in the provider's own table, and without the `http_headers`
//! that an old fault of the original wrote below `query_params`.
//!
//! The file belongs to the user. Its one reader in the original is
//! `settings-sync/settingsSyncService.ts` (line 1079, smol-toml's `parse`); nothing in the original
//! calls this function but its test. THE OTHER PROGRAM'S READER IS NOT PROBED.
//!
//! RECORDED DEVIATIONS:
//! - Headers that hold a table or a list of tables stay in the table form. The original writes the
//!   inline line and leaves the sub-table behind: its own reader refuses that text (3 rows) and
//!   reads the port's back equal.
//! - U+007F in a header's name is written as an escape. The original writes it raw: its own reader
//!   refuses that text (1 row) and reads the port's back equal. In a provider's id the original's
//!   text reads back and is kept.
//! - `null` is refused and named everywhere. The original drops it from a table in silence (4 rows)
//!   and throws in a list or in the headers (3 rows). `zc_libs::toml::parse` answers `null` for a
//!   `nan` or an `inf` of the user's file, so that dropping it would delete that value.
//! - A whole number whose digits leave the range of a signed 64-bit integer is refused and named: no
//!   TOML integer holds it. From 1e21 on the text has an exponent, and is kept.
//!
//! A LOSS THAT IS KEPT: a whole number beyond 2^53-1 either way, inside 64 bits, is written as its
//! digits, as by the original, whose own reader refuses such a file (6 rows). Whoever ports that
//! reader inherits it.
//!
//! A NAMED DEBT: `zc_libs::toml::parse` answers a date as a string and `nan` and `inf` as `null`. NO
//! CALLER MAY READ THE FILE WITH IT AND WRITE IT BACK THROUGH THIS FUNCTION until that parser
//! carries both: a date would come back as a quoted text. It binds the port of
//! `settings-sync/settingsSyncService.ts`.
//!
//! No Debug by derive: [`CodexConfigTomlError`] holds key names of the user's file. Its debug text
//! and its message name the reason alone.
//!
//! Proven by lanes/t26/codex_config_toml_probe.out (node 26.15.0; 24.14.0, which the original pins,
//! is not measured). Read, not probed: the answer beyond a depth of 1000, and the line that is
//! replaced where the provider's table already says `http_headers` (smol-toml never writes both).

use std::fmt;

use serde_json::{Map, Number, Value};
use zc_json::number::to_js_string;
use zc_json::stringify::{js_ordered, quote};

/// smol-toml's own limit.
const MAX_DEPTH: usize = 1000;

/// Why a config has no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexConfigTomlRefusal {
    /// A member is `null`, which TOML cannot say.
    Null,
    /// A whole number that no signed 64-bit integer holds.
    WholeNumber,
    /// Tables and lists are nested deeper than 1000.
    TooDeep,
}

/// A config that is refused; no text was made.
#[derive(Clone, PartialEq, Eq)]
pub struct CodexConfigTomlError {
    refusal: CodexConfigTomlRefusal,
    place: Vec<String>,
}

impl CodexConfigTomlError {
    pub fn refusal(&self) -> CodexConfigTomlRefusal {
        self.refusal
    }

    /// The keys that lead to the refused member, a list's by its index; empty for
    /// [`CodexConfigTomlRefusal::TooDeep`]. They are the user's own words: for the user's eyes, not
    /// for a log line.
    pub fn place(&self) -> &[String] {
        &self.place
    }
}

impl From<CodexConfigTomlRefusal> for CodexConfigTomlError {
    fn from(refusal: CodexConfigTomlRefusal) -> Self {
        Self {
            refusal,
            place: Vec::new(),
        }
    }
}

impl fmt::Display for CodexConfigTomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Codex config.toml cannot be written: ")?;
        f.write_str(match self.refusal {
            CodexConfigTomlRefusal::Null => "a member has no value",
            CodexConfigTomlRefusal::WholeNumber => "a whole number is too large",
            CodexConfigTomlRefusal::TooDeep => "it is nested too deep",
        })
    }
}

impl fmt::Debug for CodexConfigTomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { refusal, place: _ } = self;
        f.debug_struct("CodexConfigTomlError")
            .field("refusal", refusal)
            .finish_non_exhaustive()
    }
}

impl std::error::Error for CodexConfigTomlError {}

fn format_toml_key(key: &str) -> String {
    let bare = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    if !key.is_empty() && key.bytes().all(bare) {
        key.to_string()
    } else {
        quote(key)
    }
}

/// An integer by its exact digits, never through a float.
fn number_text(number: &Number) -> Result<String, CodexConfigTomlRefusal> {
    let text = match number.as_f64() {
        Some(float) if number.is_f64() => to_js_string(float),
        _ => number.to_string(),
    };
    let digits = text.strip_prefix('-').unwrap_or(&text);
    let whole = digits.bytes().all(|byte| byte.is_ascii_digit());
    if whole && text.parse::<i64>().is_err() {
        return Err(CodexConfigTomlRefusal::WholeNumber);
    }
    Ok(text)
}

/// Refuses what the file cannot hold, by its place.
fn check(value: &Value, place: &mut Vec<String>) -> Result<(), CodexConfigTomlError> {
    if place.len() > MAX_DEPTH {
        return Err(CodexConfigTomlRefusal::TooDeep.into());
    }
    let refused = |refusal, place: &[String]| CodexConfigTomlError {
        refusal,
        place: place.to_vec(),
    };
    match value {
        Value::Null => Err(refused(CodexConfigTomlRefusal::Null, place)),
        Value::Number(number) => number_text(number)
            .map(|_| ())
            .map_err(|refusal| refused(refusal, place)),
        Value::Bool(_) | Value::String(_) => Ok(()),
        Value::Array(items) => items.iter().enumerate().try_for_each(|(index, item)| {
            place.push(index.to_string());
            check(item, place)?;
            place.pop();
            Ok(())
        }),
        Value::Object(map) => map.iter().try_for_each(|(key, member)| {
            place.push(key.clone());
            check(member, place)?;
            place.pop();
            Ok(())
        }),
    }
}

/// `value` with the keys of every table in JavaScript's order.
fn in_js_order(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(in_js_order).collect()),
        Value::Object(map) => Value::Object(js_ordered(
            map.into_iter()
                .map(|(key, member)| (key, in_js_order(member)))
                .collect(),
        )),
        leaf => leaf,
    }
}

fn is_toml_table_header_line(line: &str) -> bool {
    line.starts_with('[') && line.ends_with(']')
}

fn get_toml_table_end_index(lines: &[&str], table_start_index: usize) -> usize {
    let body = table_start_index + 1;
    lines[body..]
        .iter()
        .position(|line| is_toml_table_header_line(line))
        .map_or(lines.len(), |offset| body + offset)
}

fn format_toml_inline_value(value: &Value) -> Result<String, CodexConfigTomlRefusal> {
    Ok(match value {
        Value::Null => return Err(CodexConfigTomlRefusal::Null),
        Value::String(text) => quote(text).replace('\u{7f}', "\\u007f"),
        Value::Number(number) => number_text(number)?,
        Value::Bool(flag) => flag.to_string(),
        Value::Array(items) if items.is_empty() => "[]".to_string(),
        Value::Array(items) => {
            let items: Result<Vec<_>, _> = items.iter().map(format_toml_inline_value).collect();
            format!("[ {} ]", items?.join(", "))
        }
        Value::Object(map) => format_toml_inline_table(map)?,
    })
}

fn format_toml_inline_table(map: &Map<String, Value>) -> Result<String, CodexConfigTomlRefusal> {
    if map.is_empty() {
        return Ok("{}".to_string());
    }
    let mut entries = Vec::with_capacity(map.len());
    for (key, value) in map {
        let key = format_toml_key(key).replace('\u{7f}', "\\u007f");
        entries.push(format!("{key} = {}", format_toml_inline_value(value)?));
    }
    Ok(format!("{{ {} }}", entries.join(", ")))
}

fn rewrite_http_headers_as_inline_table(
    toml: String,
    provider_id: &str,
    headers: &Map<String, Value>,
) -> Result<String, CodexConfigTomlRefusal> {
    let provider_segment = format_toml_key(provider_id);
    let provider_table_header = format!("[model_providers.{provider_segment}]");
    let headers_table_header = format!("[model_providers.{provider_segment}.http_headers]");
    let inline_header_line = format!("http_headers = {}", format_toml_inline_table(headers)?);

    let mut lines: Vec<&str> = toml.split('\n').collect();
    let Some(headers_table_index) = lines.iter().position(|line| *line == headers_table_header)
    else {
        return Ok(toml);
    };
    let headers_table_end = get_toml_table_end_index(&lines, headers_table_index);
    let mut remove_start = headers_table_index;
    if remove_start > 0 && lines[remove_start - 1].is_empty() {
        remove_start -= 1;
    }
    lines.drain(remove_start..headers_table_end);

    let Some(provider_header_index) = lines.iter().position(|line| *line == provider_table_header)
    else {
        if lines.last().is_some_and(|line| !line.is_empty()) {
            lines.push("");
        }
        lines.push(&provider_table_header);
        lines.push(&inline_header_line);
        return Ok(lines.join("\n"));
    };

    let provider_table_end = get_toml_table_end_index(&lines, provider_header_index);
    let provider_body_start = provider_header_index + 1;
    let says_headers = |line: &&str| {
        line.strip_prefix("http_headers")
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    if let Some(offset) = lines[provider_body_start..provider_table_end]
        .iter()
        .position(says_headers)
    {
        lines[provider_body_start + offset] = &inline_header_line;
        return Ok(lines.join("\n"));
    }

    let mut insert_index = provider_table_end;
    while insert_index > provider_body_start && lines[insert_index - 1].is_empty() {
        insert_index -= 1;
    }
    lines.insert(insert_index, &inline_header_line);

    let provider_table_end = get_toml_table_end_index(&lines, provider_header_index);
    if provider_table_end < lines.len() && !lines[provider_table_end - 1].is_empty() {
        lines.insert(provider_table_end, "");
    }
    Ok(lines.join("\n"))
}

/// Takes out the `http_headers` below `query_params`: the other program knows only those of the
/// provider's own table.
fn strip_nested_query_param_http_headers(provider_config: &mut Map<String, Value>) {
    let Some(Value::Object(query_params)) = provider_config.get_mut("query_params") else {
        return;
    };
    if query_params.shift_remove("http_headers").is_some() && query_params.is_empty() {
        provider_config.shift_remove("query_params");
    }
}

/// Whether smol-toml writes `value` as a table of its own.
fn is_table_or_list_of_tables(value: &Value) -> bool {
    match value {
        Value::Object(_) => true,
        Value::Array(items) => !items.is_empty() && items.iter().all(Value::is_object),
        _ => false,
    }
}

/// The text of `config.toml` for `config`.
pub fn stringify_codex_config_toml(
    config: &Map<String, Value>,
) -> Result<String, CodexConfigTomlError> {
    let mut config = config.clone();
    if let Some(Value::Object(model_providers)) = config.get_mut("model_providers") {
        for provider_config in model_providers.values_mut() {
            if let Value::Object(provider_config) = provider_config {
                strip_nested_query_param_http_headers(provider_config);
            }
        }
    }
    let config = Value::Object(config);
    check(&config, &mut Vec::new())?;
    let config = in_js_order(config);

    let mut result =
        zc_libs::toml::stringify(&config).map_err(|_| CodexConfigTomlRefusal::TooDeep)?;
    let Some(model_providers) = config["model_providers"].as_object() else {
        return Ok(result);
    };
    for (provider_id, provider_config) in model_providers {
        let headers = provider_config.get("http_headers");
        let Some(headers) = headers.and_then(Value::as_object) else {
            continue;
        };
        if !headers.values().any(is_table_or_list_of_tables) {
            result = rewrite_http_headers_as_inline_table(result, provider_id, headers)?;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_json::js_parse::js_json_parse;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/codex_config_toml_probe.out");

    fn rows(kinds: &[&str]) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| js_json_parse(line).expect("a row is JSON"))
            .filter(|row| kinds.contains(&row["kind"].as_str().unwrap_or_default()))
            .collect()
    }

    fn case(row: &Value) -> &str {
        row["case"].as_str().expect("a row has a case")
    }

    fn written(config: &Value) -> Result<String, CodexConfigTomlError> {
        stringify_codex_config_toml(config.as_object().expect("a config is an object"))
    }

    fn refused(config: &Value) -> Option<(CodexConfigTomlRefusal, Vec<String>)> {
        written(config)
            .err()
            .map(|error| (error.refusal(), error.place().to_vec()))
    }

    // The cases that differ from the original, by the recorded deviations.
    const TABLE_FORM: [&str; 3] = [
        "header-table-and-text",
        "header-empty-table",
        "header-array-of-tables",
    ];
    const ESCAPED: &str = "header-del-name";
    const HEADER_PLACE: [&str; 4] = ["model_providers", "demo", "http_headers", "a"];
    /// The place of each refused member, and whether the original drops it in silence.
    const REFUSED: [(&str, CodexConfigTomlRefusal, &[&str], bool); 9] = {
        use CodexConfigTomlRefusal::{Null, WholeNumber};
        [
            ("null-top", Null, &["a"], true),
            ("null-table", Null, &["t", "a"], true),
            ("null-provider", Null, &["model_providers", "demo"], true),
            (
                "null-field",
                Null,
                &["model_providers", "demo", "name"],
                true,
            ),
            ("null-header", Null, &HEADER_PLACE, false),
            ("null-in-array", Null, &["a", "1"], false),
            (
                "null-in-header-array",
                Null,
                &["model_providers", "demo", "http_headers", "a", "0"],
                false,
            ),
            ("plain 123456789012345680000", WholeNumber, &["a"], false),
            (
                "header 123456789012345680000",
                WholeNumber,
                &HEADER_PLACE,
                false,
            ),
        ]
    };

    #[test]
    fn a_config_has_the_originals_text() {
        let mut wrong = Vec::new();
        let (mut equal, mut kept_losses) = (0, 0);
        for row in rows(&["config", "number"]) {
            let name = case(&row);
            let differs = TABLE_FORM.contains(&name) || name == ESCAPED;
            if differs || REFUSED.iter().any(|(refused, ..)| *refused == name) {
                continue;
            }
            if row["read"] == "equal" {
                equal += 1;
            } else {
                kept_losses += 1;
            }
            if written(&row["config"]).ok().as_deref() != row["text"].as_str() {
                wrong.push(name.to_string());
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
        assert_eq!((equal, kept_losses), (67, 6));
    }

    #[test]
    fn headers_that_the_original_breaks_get_a_text_that_its_reader_reads_back() {
        let mut wrong = Vec::new();
        let mut seen = 0;
        for row in rows(&["config"]) {
            let name = case(&row);
            let (text, read) = if TABLE_FORM.contains(&name) {
                (row["plain"].as_str().map(str::to_string), &row["plainRead"])
            } else if name == ESCAPED {
                let escaped = row["text"]
                    .as_str()
                    .map(|text| text.replace('\u{7f}', "\\u007f"));
                (escaped, &row["escapedRead"])
            } else {
                continue;
            };
            seen += 1;
            if read != "equal" || text.is_none() || written(&row["config"]).ok() != text {
                wrong.push(name.to_string());
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
        assert_eq!(seen, 4);
    }

    #[test]
    fn what_the_file_cannot_hold_is_refused_by_its_place() {
        let rows = rows(&["config", "number"]);
        let mut wrong = Vec::new();
        let mut dropped_by_the_original = 0;
        for (name, refusal, place, dropped) in REFUSED {
            let row = rows.iter().find(|row| case(row) == name);
            let row = row.expect("every refused case has its row");
            if dropped && row["read"] == "differs" {
                dropped_by_the_original += 1;
            }
            let place = place.iter().map(|key| key.to_string()).collect();
            if refused(&row["config"]) != Some((refusal, place)) {
                wrong.push(name);
            }
        }
        assert_eq!(wrong, Vec::<&str>::new());
        assert_eq!(dropped_by_the_original, 4);
    }

    #[test]
    fn an_error_holds_no_value_and_its_texts_no_key() {
        let configs = [
            json!({ "SECRETKEY": { "b": "SECRETVALUE", "c": null } }),
            json!({ "SECRETKEY": { "b": "SECRETVALUE", "c": 9_876_543_210_987_654_321_u64 } }),
        ];
        for (index, config) in configs.iter().enumerate() {
            let error = written(config).expect_err("the config is refused");
            let texts = [error.to_string(), format!("{error:?}")];
            for text in texts.iter().chain(error.place()) {
                assert!(!text.contains("SECRETVALUE"), "a value, config {index}");
                assert!(
                    !text.contains("9876543210987654321"),
                    "a number, config {index}"
                );
            }
            for text in &texts {
                assert!(!text.contains("SECRETKEY"), "a key, config {index}");
            }
        }
    }

    #[test]
    fn a_whole_number_keeps_its_exact_digits_up_to_64_bits() {
        let header = |number: Value| json!({ "model_providers": { "demo": { "http_headers": { "a": number } } } });
        for number in [9_007_199_254_740_993_i64, i64::MAX, i64::MIN] {
            let text = written(&header(json!(number))).unwrap_or_default();
            let ends_right = text.ends_with(&format!("{{ a = {number} }}"));
            assert!(ends_right, "{number}");
        }
        let too_large = [
            json!(i64::MAX as u64 + 1),
            json!(-9_223_372_036_854_775_808.0),
        ];
        let mut wrong = Vec::new();
        for (index, number) in too_large.into_iter().enumerate() {
            let configs = [
                ("header", header(number.clone())),
                ("plain", json!({ "a": number })),
            ];
            for (form, config) in configs {
                let refusal = refused(&config).map(|(refusal, _)| refusal);
                if refusal != Some(CodexConfigTomlRefusal::WholeNumber) {
                    wrong.push(format!("{form} {index}"));
                }
            }
        }
        for number in [9_007_199_254_740_993_i64, i64::MAX, i64::MIN] {
            if written(&json!({ "a": number })).ok() != Some(format!("a = {number}\n")) {
                wrong.push(format!("plain {number}"));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn a_negative_zero_is_written_as_the_original_writes_it() {
        let rows = rows(&["special"]);
        let text = |name: &str| {
            let row = rows.iter().find(|row| case(row) == name);
            row.and_then(|row| row["text"].as_str()).map(str::to_string)
        };
        let header = json!({ "name": "n", "http_headers": { "a": -0.0 } });
        let header = json!({ "model_providers": { "demo": header } });
        assert!(text("plain -0").is_some(), "the row stands");
        assert!(
            written(&json!({ "a": -0.0 })).ok() == text("plain -0"),
            "plain"
        );
        assert!(written(&header).ok() == text("header -0"), "header");
    }

    /// JavaScript puts keys that look like indices first, at every level.
    #[test]
    fn keys_stand_in_the_order_of_javascript() {
        let rows = rows(&["config"]);
        let recorded = |name: &str| {
            let row = rows.iter().find(|row| case(row) == name);
            row.and_then(|row| row["text"].as_str()).map(str::to_string)
        };
        let headers = json!({ "X-Title": "demo", "User-Agent": "demo/1" });
        let providers = json!({ "model_providers": {
            "b": { "http_headers": headers },
            "10": { "http_headers": headers },
            "2": { "name": "two", "http_headers": headers },
        } });
        assert!(written(&providers).ok() == recorded("number-ids"), "ids");
        let names = json!({ "model_providers": { "demo": { "name": "n", "http_headers": {
            "": "empty", "a b": "blank", "a\"b": "quote", "\u{e9}": "accent",
            "7": "seven", "z": "z", "1": "one",
        } } } });
        assert!(
            written(&names).ok() == recorded("header-names"),
            "header names"
        );
    }

    /// Read, not probed: no config reaches this line.
    #[test]
    fn a_line_that_already_says_the_headers_is_replaced() {
        let toml = "[model_providers.demo]\nhttp_headers = 1\nx = 2\n\n\
                    [model_providers.demo.http_headers]\na = \"b\"\n";
        let headers = json!({ "a": "b" });
        let headers = headers.as_object().expect("an object");
        let text = rewrite_http_headers_as_inline_table(toml.to_string(), "demo", headers);
        let expected = "[model_providers.demo]\nhttp_headers = { a = \"b\" }\nx = 2";
        assert!(text.is_ok_and(|text| text == expected), "the line");
    }

    #[test]
    fn a_config_beyond_the_depth_is_refused() {
        let nested = |depth: usize| (0..depth).fold(json!(1), |inner, _| json!([inner]));
        assert!(written(&json!({ "a": nested(900) })).is_ok(), "900");
        let refusal = refused(&json!({ "a": nested(1200) }));
        assert!(
            refusal == Some((CodexConfigTomlRefusal::TooDeep, Vec::new())),
            "1200"
        );
    }
}

//! Port of `apps/zcode-cli/packages/adapters/src/config/env-config.adapter.ts`: the deliberately
//! small `ZCODE_*` surface of the configuration (8 variables and 2 aliases).
//!
//! Differences from the TypeScript:
//! - The environment is a parameter (a list of name and value pairs in the order the process
//!   environment enumerates them: when both spellings of an alias are set, the later one wins,
//!   as in the original); `getToolConcurrencyConfig` takes the environment too instead of
//!   reading `process.env`.
//! - The patch is the JavaScript object (a `serde_json::Value`), as everywhere in this module.
//! - `Number(value)` that gives an infinity (`Infinity`, `1e400`) is kept as the largest finite
//!   double with the same sign: the JSON value cannot hold an infinity (JavaScript keeps
//!   Infinity, which `JSON.stringify` prints as `null`). `NaN` becomes 0 as in the original.
//!   There is no range check: `-3` and `0` pass, as pinned (`lanes/t4/config_probe.ts`,
//!   `lanes/t4/json_parse_probe.ts` section C).

use serde_json::{Map, Value};
use zc_json::number::parse_js_number;

/// Options of [`parse_env_config`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvConfigOptions {
    /// The variable prefix (default `ZCODE_`).
    pub prefix: Option<String>,
}

const DEFAULT_PREFIX: &str = "ZCODE_";

/// Parses the `ZCODE_*` variables into a `RuntimeConfigPatch` (a JSON object; `{}` when none
/// applies). Each object key is created by the first variable that needs it, so the key order
/// follows the environment.
pub fn parse_env_config(env: &[(String, String)], options: &EnvConfigOptions) -> Value {
    let prefix = options.prefix.as_deref().unwrap_or(DEFAULT_PREFIX);
    let mut config = Map::new();
    let mut set = |section: &str, key: &str, value: Value| {
        let entry = config
            .entry(section.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(map) = entry {
            map.insert(key.to_owned(), value);
        }
    };

    for (key, value) in env {
        let Some(config_key) = key.strip_prefix(prefix) else {
            continue;
        };
        match config_key {
            // Storage
            "STORAGE_DIR" => set("storage", "dir", Value::from(value.as_str())),
            "SESSION_DB_PATH" | "SESSION_DB" => {
                set("storage", "sessionDbPath", Value::from(value.as_str()));
            }
            // Network
            "HTTP_PROXY" => set("network", "httpProxy", Value::from(value.as_str())),
            "NO_PROXY" => set("network", "noProxy", Value::from(value.as_str())),
            "AGENT_CA_CERT" => set("network", "caCertFile", Value::from(value.as_str())),
            "HTTP_TIMEOUT" | "TIMEOUT" => set("network", "timeout", normalize_number(value)),
            // Logging
            "LOG_FORMAT" => set("logging", "format", normalize_log_format(value)),
            // Tool concurrency
            "MAX_TOOL_CONCURRENCY" => {
                set("toolConcurrency", "maxConcurrency", normalize_number(value));
            }
            _ => {}
        }
    }

    Value::Object(config)
}

/// `{ maxConcurrency }` read straight from the environment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolConcurrencyEnvConfig {
    pub max_concurrency: f64,
}

/// The tool concurrency from `ZCODE_MAX_TOOL_CONCURRENCY` (default `"10"`), without the file
/// layers.
pub fn get_tool_concurrency_config(env: &[(String, String)]) -> ToolConcurrencyEnvConfig {
    let raw = env
        .iter()
        .rev()
        .find(|(key, _)| key == "ZCODE_MAX_TOOL_CONCURRENCY")
        .map_or("10", |(_, value)| value.as_str());
    ToolConcurrencyEnvConfig {
        max_concurrency: normalize_number(raw).as_f64().unwrap_or(0.0),
    }
}

// ============================================================
// Helpers
// ============================================================

/// `Number(value)`, with `NaN` as 0.
fn normalize_number(value: &str) -> Value {
    let num = parse_js_number(value);
    let num = if num.is_nan() {
        0.0
    } else if num.is_infinite() {
        f64::MAX.copysign(num)
    } else {
        num
    };
    zc_json::number::canonical(num).map_or(Value::from(0), Value::Number)
}

fn normalize_log_format(value: &str) -> Value {
    let format = value.to_lowercase();
    if format == "text" || format == "json" {
        Value::from(format)
    } else {
        Value::from("text")
    }
}

#[cfg(test)]
mod tests {
    //! Pinned by `lanes/t4/json_parse_probe.ts` section C (printout
    //! `scratch/jsonp-out/1796183605293.txt`) and `lanes/t4/config_probe.ts` (the `env-*` cases,
    //! replayed whole in `config_factory.rs`).

    use zc_json::stringify::to_string;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn timeouts_are_read_with_javascript_number() {
        // `Infinity`, `-Infinity` and `1e400` print as null in the original (an infinity);
        // the port keeps the largest finite double with the same sign.
        let cases = [
            ("1e3", "1000"),
            ("0x10", "16"),
            (" 7 ", "7"),
            ("Infinity", "1.7976931348623157e+308"),
            ("-Infinity", "-1.7976931348623157e+308"),
            ("1.5", "1.5"),
            ("+5", "5"),
            ("0b11", "3"),
            ("1_000", "0"),
            ("08", "8"),
            ("-0", "0"),
            ("\t9\n", "9"),
            ("0o7", "7"),
            ("1e400", "1.7976931348623157e+308"),
            (".5", "0.5"),
            ("5.", "5"),
            ("abc", "0"),
        ];
        for (text, expected) in cases {
            let parsed = parse_env_config(
                &env(&[("ZCODE_HTTP_TIMEOUT", text)]),
                &EnvConfigOptions::default(),
            );
            assert_eq!(
                to_string(&parsed),
                format!("{{\"network\":{{\"timeout\":{expected}}}}}"),
                "{text:?}"
            );
        }
    }

    #[test]
    fn sections_follow_the_environment_order_and_the_exact_prefix() {
        let parsed = parse_env_config(
            &env(&[
                ("ZCODE_TIMEOUT", "1"),
                ("ZCODE_LOG_FORMAT", "Json"),
                ("ZCODE_HTTP_TIMEOUT", "2"),
                ("ZCODE_SESSION_DB", "/a"),
                ("ZCODE_STORAGE_DIR", "/s"),
            ]),
            &EnvConfigOptions::default(),
        );
        assert_eq!(
            to_string(&parsed),
            r#"{"network":{"timeout":2},"logging":{"format":"json"},"storage":{"sessionDbPath":"/a","dir":"/s"}}"#
        );
        let parsed = parse_env_config(
            &env(&[
                ("zcode_HTTP_TIMEOUT", "5"),
                ("ZCODE_", "x"),
                ("ZCODE_STORAGE_DIR_X", "y"),
            ]),
            &EnvConfigOptions::default(),
        );
        assert_eq!(to_string(&parsed), "{}");
    }

    #[test]
    fn tool_concurrency_is_read_from_the_environment() {
        assert_eq!(get_tool_concurrency_config(&[]).max_concurrency, 10.0);
        let set = env(&[("ZCODE_MAX_TOOL_CONCURRENCY", "-3")]);
        assert_eq!(get_tool_concurrency_config(&set).max_concurrency, -3.0);
    }
}

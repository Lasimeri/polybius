//! Port of `apps/zcode-cli/packages/adapters/src/logging/serialize.ts` (170 lines): the redactor,
//! the JSON line of a log entry, the console line and the serialization of errors.
//!
//! Differences: values are `serde_json::Value`s, which cannot be circular, so the
//! `[Redacted:Circular]` and `ErrorCauseCircularReference` answers cannot occur (their code is
//! kept). `serializeLogError` takes the thrown value as JSON ([`serialize_log_error`]: an object
//! is read for `name`, `message`, `code`, `type`, `stack`, `context` and `cause` as the original
//! reads an error object); a Rust error goes through [`serialize_std_error`], which makes the
//! object `{ name: "Error", message, cause }` from `Display` and the `source()` chain.
//! `SerializedLogError` is the contract's `LogError`.

use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, LogEntry, LogError, LogRedactor, LogStatus};

/// `SerializedLogError`: the contract's error record.
pub type SerializedLogError = LogError;

/// `SerializableLogEntry`.
pub type SerializableLogEntry = Map<String, Value>;

/// `DefaultLogRedactor`: values under a key that names a secret become `"[Redacted]"`; nesting
/// deeper than 8 levels becomes `"[Redacted:DepthLimit]"`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultLogRedactor;

impl DefaultLogRedactor {
    /// `new DefaultLogRedactor()`.
    pub fn new() -> DefaultLogRedactor {
        DefaultLogRedactor
    }

    fn redact_value(&self, value: &Value, depth: usize) -> Value {
        if depth > 8 {
            return Value::String("[Redacted:DepthLimit]".to_string());
        }
        match value {
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| self.redact_value(item, depth + 1))
                    .collect(),
            ),
            Value::Object(map) => Value::Object(
                zc_json::stringify::js_entries(map)
                    .into_iter()
                    .map(|(key, entry_value)| {
                        let redacted = if is_sensitive_key(key) {
                            Value::String("[Redacted]".to_string())
                        } else {
                            self.redact_value(entry_value, depth + 1)
                        };
                        (key.clone(), redacted)
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

impl LogRedactor for DefaultLogRedactor {
    fn redact(&self, value: &Value) -> Value {
        self.redact_value(value, 0)
    }
}

/// `sensitiveKeyPattern`: `/(?:api[-_]?key|authorization|cookie|credential|password|secret|
/// token)/i`.
fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    ["apikey", "api-key", "api_key"]
        .iter()
        .chain(&[
            "authorization",
            "cookie",
            "credential",
            "password",
            "secret",
            "token",
        ])
        .any(|needle| lower.contains(needle))
}

/// `stripReservedContext`: the context without its ten reserved keys; `None` when nothing is
/// left.
pub fn strip_reserved_context(context: &LogContext) -> Option<Map<String, Value>> {
    (!context.extra.is_empty()).then(|| context.extra.clone())
}

/// `toSerializableEntry`: the JSON object written as one line, keys in the original's order,
/// absent values left out; `context` and `error` pass through the redactor.
pub fn to_serializable_entry(entry: &LogEntry, redactor: &dyn LogRedactor) -> SerializableLogEntry {
    let mut value = Map::new();
    let mut put = |key: &str, item: Option<Value>| {
        if let Some(item) = item {
            value.insert(key.to_string(), item);
        }
    };
    let string = |s: &Option<String>| s.clone().map(Value::String);
    put(
        "timestamp",
        Some(Value::String(zc_json::date::to_iso(entry.timestamp))),
    );
    put(
        "level",
        Some(Value::String(entry.level_name.to_lowercase())),
    );
    put("event", string(&entry.event));
    put("module", string(&entry.module));
    put("message", Some(Value::String(entry.message.clone())));
    put("traceId", string(&entry.trace_id));
    put("spanId", string(&entry.span_id));
    put("parentSpanId", string(&entry.parent_span_id));
    put("sessionId", string(&entry.session_id));
    put("turnId", string(&entry.turn_id));
    put("toolCallId", string(&entry.tool_call_id));
    put("durationMs", entry.duration_ms.map(Value::from));
    put(
        "status",
        entry
            .status
            .map(|status| serde_json::to_value(status).expect("a status serializes")),
    );
    put(
        "context",
        entry
            .context
            .as_ref()
            .map(|context| redactor.redact(&Value::Object(context.clone()))),
    );
    put(
        "error",
        entry.error.as_ref().map(|error| {
            redactor.redact(&serde_json::to_value(error).expect("an error record serializes"))
        }),
    );
    value
}

/// `formatConsoleLine`: `level [module] trace=12345678 event=e message`.
pub fn format_console_line(entry: &LogEntry) -> String {
    let trace = match entry.trace_id.as_deref() {
        Some(id) if !id.is_empty() => format!(" trace={}", zc_json::utf16::slice(id, 0, 8)),
        _ => String::new(),
    };
    let event = match entry.event.as_deref() {
        Some(event) if !event.is_empty() => format!(" event={event}"),
        _ => String::new(),
    };
    format!(
        "{} [{}]{trace}{event} {}",
        entry.level_name.to_lowercase(),
        entry.module.as_deref().unwrap_or("log"),
        entry.message
    )
}

/// `isLogStatus`.
pub fn is_log_status(value: &Value) -> Option<LogStatus> {
    serde_json::from_value(value.clone()).ok()
}

/// `serializeLogError` (`seen` and `depth` start empty and at 0).
pub fn serialize_log_error(error: &Value, include_stack: bool) -> SerializedLogError {
    serialize_log_error_at(error, include_stack, 0)
}

fn serialize_log_error_at(error: &Value, include_stack: bool, depth: usize) -> SerializedLogError {
    let plain = |name: &str, message: String| LogError {
        name: name.to_string(),
        message,
        code: None,
        type_: None,
        stack: None,
        context: None,
        cause: None,
    };
    if depth > 8 {
        return plain(
            "ErrorCauseDepthLimit",
            "Error cause chain exceeded the serialization depth limit.".to_string(),
        );
    }
    let no_keys = Map::new();
    let record = match error {
        Value::Object(record) => record,
        Value::Array(_) => &no_keys,
        other => return plain("UnknownError", js_string(other)),
    };
    let name = match record.get("name") {
        Some(Value::String(name)) => name.clone(),
        _ => "Error".to_string(),
    };
    let message = match record.get("message") {
        Some(Value::String(message)) => message.clone(),
        _ => js_string(error),
    };
    let mut value = plain(&name, message);
    value.code = string_property(record, "code");
    value.type_ = string_property(record, "type");
    if include_stack && let Some(Value::String(stack)) = record.get("stack") {
        value.stack = Some(stack.clone());
    }
    if let Some(Value::Object(context)) = record.get("context") {
        value.context = Some(context.clone());
    }
    if let Some(cause) = record.get("cause") {
        value.cause = Some(Box::new(serialize_log_error_at(
            cause,
            include_stack,
            depth + 1,
        )));
    }
    value
}

/// A Rust error as the object `serializeLogError` reads: `name` `"Error"`, `message` its
/// `Display`, `cause` its `source()`, recursively.
pub fn std_error_value(error: &(dyn std::error::Error + 'static)) -> Value {
    let mut record = Map::new();
    record.insert("name".to_string(), Value::String("Error".to_string()));
    record.insert("message".to_string(), Value::String(error.to_string()));
    if let Some(source) = error.source() {
        record.insert("cause".to_string(), std_error_value(source));
    }
    Value::Object(record)
}

/// [`serialize_log_error`] of [`std_error_value`].
pub fn serialize_std_error(
    error: &(dyn std::error::Error + 'static),
    include_stack: bool,
) -> SerializedLogError {
    serialize_log_error(&std_error_value(error), include_stack)
}

/// `stringProperty`: a non-empty string value.
fn string_property(record: &Map<String, Value>, key: &str) -> Option<String> {
    match record.get(key) {
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

/// JavaScript's `String(value)` of a JSON value.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => zc_json::number::to_js_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::logging::logger::LogLevel;

    const PROBE: &str = include_str!("../../../../lanes/t20/serialize_probe.out");

    fn rows(kind: &str) -> Vec<(String, String)> {
        PROBE
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                if parts.next()? != kind {
                    return None;
                }
                Some((parts.next()?.to_string(), parts.next()?.to_string()))
            })
            .collect()
    }

    /// The probe's `ascii`: every UTF-16 unit above 0x7f as `\uXXXX`.
    fn ascii(s: &str) -> String {
        s.encode_utf16()
            .map(|unit| {
                if unit > 0x7f {
                    format!("\\u{unit:04x}")
                } else {
                    char::from(unit as u8).to_string()
                }
            })
            .collect()
    }

    fn input(text: &str) -> Value {
        serde_json::from_str(text).expect("probe input is JSON")
    }

    #[test]
    fn redaction_equals_the_original() {
        let rows = rows("redact");
        assert!(!rows.is_empty());
        for (input_text, expected) in rows {
            let out = DefaultLogRedactor::new().redact(&input(&input_text));
            assert_eq!(
                ascii(&zc_json::stringify::to_string(&out)),
                expected,
                "{input_text}"
            );
        }
    }

    #[test]
    fn errors_equal_the_original() {
        let rows = rows("error");
        assert!(!rows.is_empty());
        for (input_text, expected) in rows {
            let (stack, text) = input_text.split_once(' ').expect("flag and input");
            let out = serialize_log_error(&input(text), stack == "stack");
            let json = serde_json::to_value(&out).unwrap();
            assert_eq!(
                ascii(&zc_json::stringify::to_string(&json)),
                expected,
                "{input_text}"
            );
        }
    }

    #[test]
    fn entries_and_console_lines_equal_the_original() {
        let rows = rows("entry");
        assert!(!rows.is_empty());
        for (input_text, expected) in rows {
            let mut entry: LogEntry = serde_json::from_str(&input_text).expect("an entry");
            entry.level_name = entry.level.name().to_string();
            let (json, console) = expected.split_once('\t').expect("two columns");
            let out = to_serializable_entry(&entry, &DefaultLogRedactor::new());
            assert_eq!(
                ascii(&zc_json::stringify::to_string(&Value::Object(out))),
                json,
                "{input_text}"
            );
            assert_eq!(ascii(&format_console_line(&entry)), console);
        }
        assert_eq!(LogLevel::Warn.name(), "WARN");
    }

    #[test]
    fn strip_keeps_the_unreserved_keys() {
        let rows = rows("strip");
        assert!(!rows.is_empty());
        for (input_text, expected) in rows {
            let context: LogContext = serde_json::from_str(&input_text).expect("a context");
            let out = strip_reserved_context(&context).map_or("undefined".to_string(), |m| {
                zc_json::stringify::to_string(&Value::Object(m))
            });
            assert_eq!(out, expected, "{input_text}");
        }
    }
}

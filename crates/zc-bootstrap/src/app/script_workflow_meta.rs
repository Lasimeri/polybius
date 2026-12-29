//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts` (190 lines): reads a
//! workflow script, cuts the object literal of `export const meta` out of it, has a child program
//! evaluate that literal, checks the value and hashes the content.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: its callers are the script workflow runtime and its
//! tool port, which are not ported, and `script_workflow_prepare.rs` (the hash).
//!
//! THE CHILD. A script is code of the user who wrote it, and its `meta` is evaluated as such: that
//! is the original's design.
//! - WHICH PROGRAM RUNS is handed in, never found here. NAMED DEBT: the port has no one way yet to
//!   find its JavaScript runtime; whoever builds the app object hands the program in, and the
//!   owner's decisions on that runtime are open. The original runs the program that runs itself.
//! - ITS ENVIRONMENT is the list that is handed in and nothing else. In the original the child
//!   inherits the host's whole environment. Which list the caller gives is ruled when the caller is
//!   ported; a `meta` that reads a variable gets what the caller gave.
//! - The expression goes in on standard input alone, as in the original, never on the command line.
//!   The command line holds [`ENGINE_SWITCHES`] (the engine loads nothing of the user's project by
//!   itself) and the evaluator's text, a constant of this file.
//! - READ, NOT TESTED: the one call of `run_child` in [`ChildMetaEvaluator`]. No test and no probe
//!   starts a program. What the child is started with, and how its output is read, is tested.
//! - The child's error text is the answer to the user and is handed on; it belongs in no log line.
//!   Nothing here logs. The types that hold a script, an expression or an output derive no debug
//!   text.
//!
//! Differences from the TypeScript, each shown by a row unless it says otherwise:
//! - THE LIMIT OF TIME (5 seconds) is an error that says so. The original kills the child once and
//!   says "failed with exit code null", or the child's error text where there is one. A child that
//!   ignores that one signal holds the original for ever (read, not probed); the helper kills it.
//! - THE LIMIT OF OUTPUT (1 mebibyte) is an error that says so. The original drops the piece that
//!   crosses the limit and parses the rest: it ACCEPTS a first piece that is whole JSON. The helper
//!   has one limit and one flag for both streams, so an error stream above it is this error too,
//!   where the original has no limit.
//! - An output that is no JSON is an error without the output; the engine's error text quotes it.
//!   Such an output comes from a `meta` that prints. JSON nested deeper than the port's parser goes
//!   is this error too (not in a row).
//! - A refusal whose `error` is a list or an object is answered with the plain text, where the
//!   original writes its `String(...)` (read, not probed); the evaluator itself writes a text.
//! - The engine is `bun`, so its error text for a faulty expression is bun's, not node's; and by the
//!   comment of [`ENGINE_SWITCHES`] it writes one line of its own to its error stream, which then
//!   stands before the error text of a child that fails (both read, not probed: A FIRST LIVE RUN
//!   MUST LOOK AT THAT LINE).
//! - The directory of the process is handed in. A failure of the reader has the name of the port's
//!   error.
//! - [`stable_hash`] refuses undefined at the top with a text of its own, and a value nested deeper
//!   than [`MAX_DEPTH`] levels (the original throws a `RangeError` at a depth of its engine's own).
//!
//! Rows: lanes/t23/script_workflow_meta_probe.out, recorded under node; 24.14.0 is not measured.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use zc_adapters::plugins::zip_source::sha256_hex;
use zc_contracts::interfaces::file_system_port::{
    FileSystemOperationOptions, FileSystemPort, FileSystemPortError, FileSystemReadTextRequest,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::script::{WorkflowScriptMeta, workflow_script_meta_schema};
use zc_core::repl::executors::ENGINE_SWITCHES;
use zc_json::js_parse::js_json_parse;
use zc_json::number::{is_js_whitespace, to_js_string};
use zc_json::stringify;
use zc_libs::posix_path;
use zc_rt::child::{ChildOutput, ChildSpec, run_child};
use zc_rt::{CancelToken, Clock, RtResult};

const META_EVAL_TIMEOUT: Duration = Duration::from_millis(5_000);
const MAX_META_EVAL_OUTPUT_BYTES: usize = 1024 * 1024;
const SCRIPT_READ_MAX_BYTES: i64 = 2 * 1024 * 1024;

/// How many lists and objects may stand within each other in a value to hash.
const MAX_DEPTH: usize = 1_000;

/// A workflow script that was read. It holds the script's text: no debug text.
pub struct WorkflowScriptDocument {
    /// The script behind its `meta`.
    pub body: String,
    pub content: String,
    /// The [`stable_hash`] of the content.
    pub hash: String,
    pub meta: WorkflowScriptMeta,
    pub path: String,
}

/// `readWorkflowScriptDocument`. `cwd` is the directory of the process, for a relative path.
pub fn read_workflow_script_document(
    file_system: &dyn FileSystemPort,
    evaluator: &dyn MetaEvaluator,
    script_path: &str,
    cwd: &str,
    trace_context: &TraceContext,
    cancel: &CancelToken,
) -> Result<WorkflowScriptDocument, PortError> {
    let path = posix_path::resolve(cwd, &[script_path]);
    let request = FileSystemReadTextRequest {
        path: path.clone(),
        encoding: None,
        max_bytes: Some(SCRIPT_READ_MAX_BYTES),
        trace: Some(trace_context.clone()),
    };
    let options = FileSystemOperationOptions::default();
    let script = match file_system.read_text_file(&request, &options, cancel) {
        Ok(script) => script,
        Err(error) => {
            cancel.check()?;
            return Err(PortError::named(FileSystemPortError::NAME, error.message));
        }
    };
    if script.truncated {
        let message = format!("Workflow script is too large: {path}");
        return Err(PortError::failed(message));
    }
    let content = script.content;
    let (body, expression) = extract_workflow_script_parts(&content)?;
    let raw_meta = evaluate_meta_expression(evaluator, expression, cancel)?;
    let meta = zc_schema::zod3::parse_opt(&workflow_script_meta_schema(), raw_meta.as_ref())?;
    Ok(WorkflowScriptDocument {
        body: body.to_string(),
        hash: stable_hash(&StableValue::Text(&content))?,
        meta: zc_schema::typed::from_value(meta.unwrap_or_default())?,
        path,
        content,
    })
}

/// A value to hash, which can hold `undefined` as JSON cannot. It borrows a user's content: no debug
/// text.
#[derive(Clone)]
pub enum StableValue<'a> {
    Undefined,
    Text(&'a str),
    Json(&'a Value),
    List(Vec<StableValue<'a>>),
    /// The members in any order, each name once.
    Object(Vec<(&'a str, StableValue<'a>)>),
}

/// `stableHash`: the SHA-256, as hex, of a text as it is, or of any other value's stable text.
pub fn stable_hash(value: &StableValue<'_>) -> Result<String, PortError> {
    Ok(sha256_hex(stable_text(value)?.as_bytes()))
}

/// What is hashed for a value.
fn stable_text(value: &StableValue<'_>) -> Result<String, PortError> {
    let mut text = String::new();
    match value {
        StableValue::Undefined => return Err(PortError::failed("The value to hash is undefined")),
        StableValue::Text(content) => text.push_str(content),
        StableValue::Json(Value::String(content)) => text.push_str(content),
        other => write_stable(&mut text, other, 0)?,
    }
    Ok(text)
}

/// `stableStringify`: JSON whose names are sorted by their UTF-16 units. `depth` counts the lists and
/// objects around the value.
fn write_stable(text: &mut String, value: &StableValue<'_>, depth: usize) -> Result<(), PortError> {
    match value {
        StableValue::Undefined => text.push_str("undefined"),
        StableValue::Text(content) => text.push_str(&stringify::quote(content)),
        StableValue::Json(Value::Array(items)) => {
            write_items(text, items.iter().map(StableValue::Json), depth)?;
        }
        StableValue::Json(Value::Object(members)) => {
            let members = members.iter();
            let members = members.map(|(name, value)| (name.as_str(), StableValue::Json(value)));
            write_members(text, members.collect(), depth)?;
        }
        StableValue::Json(scalar) => text.push_str(&stringify::to_string(scalar)),
        StableValue::List(items) => write_items(text, items.iter().cloned(), depth)?,
        StableValue::Object(members) => write_members(text, members.clone(), depth)?,
    }
    Ok(())
}

fn write_items<'a>(
    text: &mut String,
    items: impl Iterator<Item = StableValue<'a>>,
    depth: usize,
) -> Result<(), PortError> {
    check_depth(depth)?;
    text.push('[');
    for (index, item) in items.enumerate() {
        if index > 0 {
            text.push(',');
        }
        // `join` writes nothing for an undefined item.
        if !matches!(item, StableValue::Undefined) {
            write_stable(text, &item, depth + 1)?;
        }
    }
    text.push(']');
    Ok(())
}

fn write_members(
    text: &mut String,
    mut members: Vec<(&str, StableValue<'_>)>,
    depth: usize,
) -> Result<(), PortError> {
    check_depth(depth)?;
    members.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
    text.push('{');
    for (index, (name, member)) in members.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        text.push_str(&stringify::quote(name));
        text.push(':');
        write_stable(text, member, depth + 1)?;
    }
    text.push('}');
    Ok(())
}

fn check_depth(depth: usize) -> Result<(), PortError> {
    if depth < MAX_DEPTH {
        return Ok(());
    }
    let message = format!("The value to hash is nested deeper than {MAX_DEPTH} levels");
    Err(PortError::failed(message))
}

/// `extractWorkflowScriptParts`: the text behind the `meta` and the expression of its literal.
///
/// The original walks over UTF-16 units and this walks over bytes, which finds the same places:
/// every sign that the walk looks for is ASCII, and no byte of another letter is.
fn extract_workflow_script_parts(source: &str) -> Result<(&str, &str), PortError> {
    let Some(rest) = after_meta_export(source) else {
        return Err(PortError::failed(
            "Workflow script must begin with `export const meta = {...}`.",
        ));
    };
    let literal = rest.trim_start_matches(is_js_whitespace);
    if !literal.starts_with('{') {
        return Err(PortError::failed(
            "Workflow meta must be an object literal.",
        ));
    }
    let (expression, rest) = literal.split_at(find_object_literal_end(literal)? + 1);
    let rest = rest.trim_start_matches(is_js_whitespace);
    let body = rest.strip_prefix(';').unwrap_or(rest);
    Ok((body.trim_start_matches(is_js_whitespace), expression))
}

/// What stands behind the first match of `/export\s+const\s+meta\s*=/`.
fn after_meta_export(source: &str) -> Option<&str> {
    fn blanks(text: &str) -> Option<&str> {
        let rest = text.trim_start_matches(is_js_whitespace);
        (rest.len() < text.len()).then_some(rest)
    }
    source.match_indices("export").find_map(|(at, word)| {
        let rest = blanks(&source[at + word.len()..])?.strip_prefix("const")?;
        let rest = blanks(rest)?.strip_prefix("meta")?;
        rest.trim_start_matches(is_js_whitespace).strip_prefix('=')
    })
}

/// `evaluateMetaExpression`; `None` is a value that is undefined.
fn evaluate_meta_expression(
    evaluator: &dyn MetaEvaluator,
    expression: &str,
    cancel: &CancelToken,
) -> Result<Option<Value>, PortError> {
    let input = format!("{{\"expression\":{}}}", stringify::quote(expression));
    let output = evaluator.evaluate(input.into_bytes(), cancel)?;
    if output.timed_out {
        let limit = META_EVAL_TIMEOUT.as_millis();
        let message = format!("Workflow meta evaluation timed out after {limit} ms");
        return Err(PortError::failed(message));
    }
    if output.truncated {
        return Err(PortError::failed(
            "Workflow meta evaluation output is too large",
        ));
    }
    if output.status != Some(0) {
        let stderr = output.stderr_lossy();
        let stderr = stderr.trim_matches(is_js_whitespace);
        if !stderr.is_empty() {
            return Err(PortError::failed(stderr));
        }
        let code = output
            .status
            .map_or("null".to_string(), |code| code.to_string());
        let message = format!("Workflow meta evaluation failed with exit code {code}");
        return Err(PortError::failed(message));
    }
    let Ok(mut result) = js_json_parse(&output.stdout_lossy()) else {
        return Err(PortError::failed(
            "Workflow meta evaluation returned no valid JSON",
        ));
    };
    if result.is_null() {
        let message = "Cannot read properties of null (reading 'ok')";
        return Err(PortError::named("TypeError", message));
    }
    if !result.get("ok").is_some_and(is_truthy) {
        return Err(PortError::failed(refusal(result.get("error"))));
    }
    Ok(result.get_mut("value").map(Value::take))
}

/// `result.error || "Workflow meta evaluation failed"`, as the text of an error.
fn refusal(error: Option<&Value>) -> String {
    match error.filter(|error| is_truthy(error)) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => to_js_string(number.as_f64().unwrap_or(f64::NAN)),
        Some(Value::Bool(_)) => "true".to_string(),
        _ => "Workflow meta evaluation failed".to_string(),
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `findObjectLiteralEnd`: the place of the brace that closes the one at the start of `source`.
/// Regular expressions and the expressions within a template are not known to it.
fn find_object_literal_end(source: &str) -> Result<usize, PortError> {
    let bytes = source.as_bytes();
    let mut depth = 0_usize;
    let mut index = 0;
    while index < bytes.len() {
        match (bytes[index], bytes.get(index + 1)) {
            (quote @ (b'\'' | b'"' | b'`'), _) => index = scan_string(bytes, index, quote)?,
            (b'/', Some(b'/')) => index = scan_line_comment(source, index + 2),
            (b'/', Some(b'*')) => index = scan_block_comment(source, index + 2)?,
            (b'{', _) => depth += 1,
            (b'}', _) => {
                depth -= 1;
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    Err(PortError::failed(
        "Workflow meta object literal is not closed.",
    ))
}

/// The place of the quote that closes the one at `start`.
fn scan_string(bytes: &[u8], start: usize, quote: u8) -> Result<usize, PortError> {
    let mut index = start + 1;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'\\' => index += 2,
            _ if byte == quote => return Ok(index),
            _ => index += 1,
        }
    }
    Err(PortError::failed(
        "Workflow meta string literal is not closed.",
    ))
}

/// The place of the line's end, or of the last byte.
fn scan_line_comment(source: &str, start: usize) -> usize {
    let end = source[start..].find('\n');
    end.map_or(source.len() - 1, |end| start + end)
}

/// The place of the slash that closes the comment.
fn scan_block_comment(source: &str, start: usize) -> Result<usize, PortError> {
    match source[start..].find("*/") {
        Some(end) => Ok(start + end + 1),
        None => Err(PortError::failed(
            "Workflow meta block comment is not closed.",
        )),
    }
}

/// Runs [`META_EVAL_SOURCE`] over `input` and answers what the program wrote and how it ended.
pub trait MetaEvaluator: Send + Sync {
    fn evaluate(&self, input: Vec<u8>, cancel: &CancelToken) -> RtResult<ChildOutput>;
}

/// The evaluator that starts a child for each script. It holds an environment: no debug text.
pub struct ChildMetaEvaluator {
    program: String,
    env: Vec<(String, String)>,
    clock: Arc<dyn Clock>,
}

impl ChildMetaEvaluator {
    /// `program` is the engine, a `bun`; `env` is the child's whole environment.
    pub fn new(
        program: impl Into<String>,
        env: Vec<(String, String)>,
        clock: Arc<dyn Clock>,
    ) -> ChildMetaEvaluator {
        ChildMetaEvaluator {
            program: program.into(),
            env,
            clock,
        }
    }

    fn spec(&self, input: Vec<u8>) -> ChildSpec {
        let mut spec = ChildSpec::new(self.program.as_str())
            .args(ENGINE_SWITCHES)
            .args(["-e", META_EVAL_SOURCE])
            .clear_env()
            .stdin_bytes(input)
            .max_output(MAX_META_EVAL_OUTPUT_BYTES);
        spec.env = self.env.clone();
        spec
    }
}

impl MetaEvaluator for ChildMetaEvaluator {
    fn evaluate(&self, input: Vec<u8>, cancel: &CancelToken) -> RtResult<ChildOutput> {
        let spec = self.spec(input);
        run_child(&spec, cancel, Some(META_EVAL_TIMEOUT), &*self.clock)
    }
}

/// The program of the child, byte for byte the original's (lines 176 to 190).
const META_EVAL_SOURCE: &str = r#"
let input = "";
process.stdin.setEncoding("utf8");
for await (const chunk of process.stdin) input += chunk;
try {
  const { expression } = JSON.parse(input);
  const value = (0, eval)(`(${expression})`);
  process.stdout.write(JSON.stringify({ ok: true, value }));
} catch (error) {
  process.stdout.write(JSON.stringify({
    ok: false,
    error: error instanceof Error ? error.message : String(error),
  }));
}
"#;

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_contracts::interfaces::file_system_port::*;
    use zc_rt::{CancelReason, FakeClock, RtError};

    use super::*;

    const CWD: &str = "/work/project";
    const TIMED_OUT: &str = "Workflow meta evaluation timed out after 5000 ms";
    const TOO_LARGE: &str = "Workflow meta evaluation output is too large";
    const NO_JSON: &str = "Workflow meta evaluation returned no valid JSON";

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("the shape of its type")
    }

    fn trace() -> TraceContext {
        typed(json!({ "traceId": "trace_a", "spanId": "span_a" }))
    }

    /// The `count` rows of one kind in the record of the original.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/script_workflow_meta_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of the kind {kind}");
        rows
    }

    /// Names how many rows differ, with the first five by their case alone.
    fn compare(rows: &[Value], equal: impl Fn(&Value) -> bool) {
        let failures: Vec<&Value> = rows
            .iter()
            .filter(|row| !equal(row))
            .map(|row| &row["case"])
            .collect();
        let first: Vec<&&Value> = failures.iter().take(5).collect();
        let (failed, all) = (failures.len(), rows.len());
        assert!(failures.is_empty(), "{failed} of {all} differ: {first:?}");
    }

    /// The reader and the child of a row; both write down what they are asked.
    struct Doubles<'a> {
        row: &'a Value,
        log: Mutex<Vec<Value>>,
    }

    impl Doubles<'_> {
        fn tell(&self, entry: Value) {
            self.log.lock().expect("the log").push(entry);
        }
    }

    /// The bytes of a stream, `[[text, times], ...]`, as the helper keeps them, and whether it cut.
    fn stream(pieces: &Value) -> (Vec<u8>, bool) {
        let mut bytes = Vec::new();
        for piece in pieces.as_array().into_iter().flatten() {
            let times = piece.get(1).and_then(Value::as_u64).unwrap_or(1);
            let text = piece[0].as_str().expect("a text");
            bytes.extend(text.repeat(times as usize).into_bytes());
        }
        let cut = bytes.len() > MAX_META_EVAL_OUTPUT_BYTES;
        bytes.truncate(MAX_META_EVAL_OUTPUT_BYTES);
        (bytes, cut)
    }

    impl MetaEvaluator for Doubles<'_> {
        fn evaluate(&self, input: Vec<u8>, cancel: &CancelToken) -> RtResult<ChildOutput> {
            cancel.check()?;
            self.tell(json!({ "stdin": String::from_utf8(input).expect("a text") }));
            let child = &self.row["child"];
            if let Some(error) = child["error"].as_str() {
                return Err(RtError::Other(error.to_string()));
            }
            let (stdout, stdout_cut) = stream(&child["stdout"]);
            let (stderr, stderr_cut) = stream(&child["stderr"]);
            let timed_out = child["waits"] == true;
            let code = child.get("code").map_or(Some(0), Value::as_i64);
            let status = code.filter(|_| !timed_out).map(|code| code as i32);
            Ok(ChildOutput {
                status,
                signal: status.is_none().then_some(15),
                stdout,
                stderr,
                truncated: stdout_cut || stderr_cut,
                timed_out,
            })
        }
    }

    impl FileSystemPort for Doubles<'_> {
        fn read_text_file(
            &self,
            request: &FileSystemReadTextRequest,
            _: &FileSystemOperationOptions,
            cancel: &CancelToken,
        ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
            if let Err(RtError::Cancelled(reason)) = cancel.check() {
                return Err(reason.into());
            }
            let mut asked = json!(request);
            asked.as_object_mut().expect("a request").remove("trace");
            self.tell(json!({ "read": asked, "trace": request.trace == Some(trace()) }));
            if let Some(message) = self.row["fails"].as_str() {
                return Err(create_file_system_error(FileSystemErrorDetails {
                    code: FileSystemErrorCode::NotFound,
                    path: None,
                    message: message.to_string(),
                    cause: None,
                }));
            }
            Ok(FileSystemReadTextResult {
                path: request.path.clone(),
                content: self.row["script"].as_str().expect("a script").to_string(),
                encoding: FileSystemTextEncoding::Utf8,
                line_endings: None,
                bytes_read: 0,
                size_bytes: 0,
                truncated: self.row["truncated"] == true,
                revision: None,
            })
        }

        fn stat(
            &self,
            _: &FileSystemStatRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemStatResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn read_binary_file(
            &self,
            _: &FileSystemReadBytesRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn create_directory(
            &self,
            _: &FileSystemCreateDirectoryRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemCreateDirectoryResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn read_text_file_range(
            &self,
            _: &FileSystemReadTextRangeRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn write_text_file(
            &self,
            _: &FileSystemWriteTextRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemWriteTextResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn remove_file(
            &self,
            _: &FileSystemRemoveFileRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemRemoveFileResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn list_directory(
            &self,
            _: &FileSystemListDirectoryRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemListDirectoryResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn search_files(
            &self,
            _: &FileSystemSearchFilesRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemSearchFilesResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }

        fn search_text(
            &self,
            _: &FileSystemSearchTextRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemSearchTextResult, FileSystemPortError> {
            unreachable!("a script is only read")
        }
    }

    /// The name and the text of the port's error where it is not the original's answer: the
    /// differences of the header.
    fn difference(case: &str) -> Option<(&'static str, &'static str)> {
        match case {
            "the limit of time"
            | "the limit of time and an error text"
            | "the limit of time and a good output" => Some(("Error", TIMED_OUT)),
            "output above its limit, a whole text first"
            | "output above its limit in one piece"
            | "an error text above the output's limit" => Some(("Error", TOO_LARGE)),
            "output is no JSON" | "no output" => Some(("Error", NO_JSON)),
            "the reader fails" => Some((FileSystemPortError::NAME, "cannot be read")),
            _ => None,
        }
    }

    fn thrown(name: &str, message: &str) -> Value {
        json!({ "throws": { "name": name, "message": message } })
    }

    /// What the reader answers for a row, in the form of the record, and what the doubles were asked.
    fn play(row: &Value) -> (Value, Vec<Value>) {
        let doubles = Doubles {
            row,
            log: Mutex::default(),
        };
        let path = row["path"].as_str().expect("a path");
        let cancel = CancelToken::new();
        let read = read_workflow_script_document(&doubles, &doubles, path, CWD, &trace(), &cancel);
        let answer = match read {
            Ok(document) => json!({
                "body": document.body,
                "hash": document.hash,
                "meta": document.meta,
                "path": document.path,
                "sameContent": row["script"] == document.content,
            }),
            Err(PortError::Failed { name, message }) => thrown(&name, &message),
            Err(_) => json!("another error"),
        };
        (answer, doubles.log.into_inner().expect("the log"))
    }

    #[test]
    fn scripts_are_read_as_the_original() {
        compare(&rows("read", 84), |row| {
            let (answer, _) = play(row);
            match difference(row["case"].as_str().expect("a case")) {
                Some((name, message)) => answer == thrown(name, message) && answer != row["answer"],
                None => answer == row["answer"],
            }
        });
    }

    #[test]
    fn the_reader_and_the_child_are_asked_as_in_the_original() {
        compare(&rows("read", 84), |row| {
            let told = row["log"].as_array().expect("a log").iter();
            let told: Vec<&Value> = told
                .filter(|entry| entry.get("read").is_some() || entry.get("stdin").is_some())
                .collect();
            play(row).1.iter().collect::<Vec<_>>() == told
        });
    }

    #[test]
    fn the_child_is_started_with_what_is_handed_in_and_nothing_else() {
        let env = vec![("NAME".to_string(), "value".to_string())];
        let clock = Arc::new(FakeClock::new(0));
        let evaluator = ChildMetaEvaluator::new("engine", env.clone(), clock);
        let spec = evaluator.spec(b"the input".to_vec());
        let source = rows("evaluator", 1)[0]["source"].clone();
        assert!(source == META_EVAL_SOURCE, "the evaluator's text");
        let switches = ENGINE_SWITCHES.into_iter().chain(["-e", META_EVAL_SOURCE]);
        assert!(spec.program == "engine", "the program");
        assert!(spec.args.iter().eq(switches), "the arguments");
        assert!(spec.clear_env && spec.env == env, "the environment");
        assert!(spec.stdin.as_deref() == Some(b"the input"), "the input");
        assert!(spec.max_output_bytes == 1_048_576, "the limit of output");
        assert!(
            spec.cwd.is_none() && spec.extra_pipes.is_empty(),
            "the rest"
        );
    }

    #[test]
    fn a_cancelled_token_is_no_failure() {
        let row = &rows("read", 84)[0];
        let doubles = Doubles {
            row,
            log: Mutex::default(),
        };
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let read =
            read_workflow_script_document(&doubles, &doubles, "/a.js", CWD, &trace(), &cancel);
        assert!(matches!(read, Err(PortError::Cancelled(_))));
        assert!(doubles.log.into_inner().expect("the log").is_empty());
    }

    /// The value of a row, whose text "(undefined)" stands for undefined.
    fn marked(value: &Value) -> StableValue<'_> {
        match value {
            Value::String(text) if text == "(undefined)" => StableValue::Undefined,
            Value::Array(items) => StableValue::List(items.iter().map(marked).collect()),
            Value::Object(members) => StableValue::Object(
                members
                    .iter()
                    .map(|(name, member)| (name.as_str(), marked(member)))
                    .collect(),
            ),
            other => StableValue::Json(other),
        }
    }

    fn hashes_as(row: &Value, value: &StableValue<'_>) -> bool {
        let text = stable_text(value).ok();
        let hash = stable_hash(value).ok();
        text.as_deref() == row["text"].as_str() && hash.as_deref() == row["answer"].as_str()
    }

    #[test]
    fn values_hash_as_in_the_original() {
        compare(&rows("hash", 16), |row| {
            hashes_as(row, &StableValue::Json(&row["value"]))
                && hashes_as(row, &marked(&row["value"]))
                && row["value"]
                    .as_str()
                    .is_none_or(|text| hashes_as(row, &StableValue::Text(text)))
        });
    }

    #[test]
    fn undefined_hashes_as_in_the_original() {
        compare(&rows("undefined", 12), |row| {
            hashes_as(row, &marked(&row["value"]))
        });
    }

    #[test]
    fn a_value_nested_too_deep_is_refused() {
        let nested = |levels: usize| (0..levels).fold(json!(1), |inner, _| json!([inner]));
        assert!(stable_hash(&StableValue::Json(&nested(1_000))).is_ok());
        let error = stable_hash(&StableValue::Json(&nested(1_001))).err();
        let message = error.map(|error| error.message());
        assert_eq!(
            message.as_deref(),
            Some("The value to hash is nested deeper than 1000 levels")
        );
    }
}

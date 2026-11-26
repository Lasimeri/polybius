//! Port of `apps/zcode-cli/packages/core/src/tool/executor/background-task-output.ts`: where a
//! background task's output is and how much of it there is, read out of the loosely typed
//! snapshot of the task and the output of the call that launched it.

use serde::Serialize;
use serde_json::Value;
use zc_shared::zcode_task_types_core::js_number_opt;

/// What is known about the output of a background task. Absent facts are left out when it
/// is written as JSON.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTaskOutputMetadata {
    /// The session of a background agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<String>,
    /// Bytes of standard output and standard error together.
    #[serde(skip_serializing_if = "Option::is_none", with = "js_number_opt")]
    pub output_bytes: Option<f64>,
    /// The file that holds the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    /// The end of the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tail: Option<String>,
    /// The output was cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_truncated: Option<bool>,
    /// Bytes of standard error.
    #[serde(skip_serializing_if = "Option::is_none", with = "js_number_opt")]
    pub stderr_bytes: Option<f64>,
    /// The file that holds standard error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stderr_file: Option<String>,
    /// The end of standard error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    /// Bytes of standard output.
    #[serde(skip_serializing_if = "Option::is_none", with = "js_number_opt")]
    pub stdout_bytes: Option<f64>,
    /// The file that holds standard output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdout_file: Option<String>,
    /// The end of standard output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
}

/// Reads the output facts out of a task `snapshot` and the `launch_output` of its call.
pub fn background_task_output_metadata(
    snapshot: Option<&Value>,
    launch_output: Option<&Value>,
) -> BackgroundTaskOutputMetadata {
    let result = record_property(snapshot, "result");
    // If the child session identity of a background agent stayed only in the Agent output or
    // the runtime snapshot, the BackgroundTask events would not carry it, and a V4 Running row
    // could not open its detail view.
    let child_session_id = string_property(snapshot, "childSessionId")
        .or_else(|| string_property(launch_output, "childSessionId"));
    let stdout = record_property(result, "stdout");
    let stderr = record_property(result, "stderr");
    let stdout_file = string_property(snapshot, "stdoutPersistedOutputPath")
        .or_else(|| string_property(stdout, "artifactPath"))
        .or_else(|| string_property(launch_output, "stdoutPersistedOutputPath"));
    let stderr_file = string_property(snapshot, "stderrPersistedOutputPath")
        .or_else(|| string_property(stderr, "artifactPath"))
        .or_else(|| string_property(launch_output, "stderrPersistedOutputPath"));
    let output_file = string_property(snapshot, "outputPath")
        .or_else(|| string_property(snapshot, "outputFile"))
        .or_else(|| string_property(snapshot, "persistedOutputPath"))
        .or_else(|| string_property(snapshot, "rawOutputPath"))
        .or_else(|| string_property(launch_output, "persistedOutputPath"))
        .or_else(|| string_property(launch_output, "rawOutputPath"))
        .or_else(|| string_property(launch_output, "outputFile"))
        .or_else(|| stdout_file.clone())
        .or_else(|| stderr_file.clone());
    let stdout_bytes =
        number_property(stdout, "bytes").or_else(|| number_property(snapshot, "stdoutBytes"));
    let stderr_bytes =
        number_property(stderr, "bytes").or_else(|| number_property(snapshot, "stderrBytes"));
    // `||`: an empty text falls through to the snapshot's tail.
    let stdout_tail = string_property(stdout, "text")
        .filter(|text| !text.is_empty())
        .or_else(|| string_property(snapshot, "stdoutTail"));
    let stderr_tail = string_property(stderr, "text")
        .filter(|text| !text.is_empty())
        .or_else(|| string_property(snapshot, "stderrTail"));
    let workflow_output = record_property(snapshot, "output");
    let workflow_tail = string_property(workflow_output, "response");
    let output_bytes = if stdout_bytes.is_none() && stderr_bytes.is_none() {
        None
    } else {
        Some(stdout_bytes.unwrap_or(0.0) + stderr_bytes.unwrap_or(0.0))
    };
    let output_truncated = result.map(|_| {
        boolean_property(stdout, "truncated") == Some(true)
            || boolean_property(stderr, "truncated") == Some(true)
            || boolean_property(stdout, "artifactTruncated") == Some(true)
            || boolean_property(stderr, "artifactTruncated") == Some(true)
    });

    BackgroundTaskOutputMetadata {
        child_session_id,
        output_bytes,
        output_file,
        output_tail: stdout_tail
            .clone()
            .or_else(|| stderr_tail.clone())
            .or(workflow_tail),
        output_truncated,
        stderr_bytes,
        stderr_file,
        stderr_tail,
        stdout_bytes,
        stdout_file,
        stdout_tail,
    }
}

/// The own property `key` of a JSON object. Arrays are objects in JavaScript, but they have
/// none of the names asked for here.
fn property<'a>(record: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    record?.as_object()?.get(key)
}

fn record_property<'a>(record: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    property(record, key).filter(|value| is_record(value))
}

fn string_property(record: Option<&Value>, key: &str) -> Option<String> {
    property(record, key)?.as_str().map(str::to_string)
}

fn number_property(record: Option<&Value>, key: &str) -> Option<f64> {
    property(record, key)?.as_f64()
}

fn boolean_property(record: Option<&Value>, key: &str) -> Option<bool> {
    property(record, key)?.as_bool()
}

/// `typeof value === "object" && value !== null`: objects and arrays.
fn is_record(value: &Value) -> bool {
    value.is_object() || value.is_array()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metadata(snapshot: Option<Value>, launch_output: Option<Value>) -> String {
        serde_json::to_string(&background_task_output_metadata(
            snapshot.as_ref(),
            launch_output.as_ref(),
        ))
        .unwrap()
    }

    /// Every expected text is the original's answer for the same input
    /// (lanes/coord/background_output_probe.ts).
    #[test]
    fn output_facts_are_read_as_the_original_reads_them() {
        assert_eq!(metadata(None, None), "{}");
        assert_eq!(metadata(Some(json!({})), Some(json!({}))), "{}");
        assert_eq!(
            metadata(
                Some(json!({
                    "result": {
                        "stdout": { "text": "out", "bytes": 3, "truncated": false, "artifactPath": "/a/out" },
                        "stderr": { "text": "", "bytes": 0, "artifactTruncated": true }
                    },
                    "stdoutTail": "ignored",
                    "stderrTail": "snap err"
                })),
                None
            ),
            r#"{"outputBytes":3,"outputFile":"/a/out","outputTail":"out","outputTruncated":true,"stderrBytes":0,"stderrTail":"snap err","stdoutBytes":3,"stdoutFile":"/a/out","stdoutTail":"out"}"#
        );
        assert_eq!(
            metadata(
                Some(json!({
                    "stdoutPersistedOutputPath": "/s/out",
                    "stderrPersistedOutputPath": "/s/err",
                    "stdoutBytes": 7,
                    "childSessionId": "c1",
                    "outputPath": "/s/all"
                })),
                Some(json!({ "childSessionId": "c2", "rawOutputPath": "/l/raw" }))
            ),
            r#"{"childSessionId":"c1","outputBytes":7,"outputFile":"/s/all","stderrFile":"/s/err","stdoutBytes":7,"stdoutFile":"/s/out"}"#
        );
    }

    #[test]
    fn the_launch_output_fills_in_and_wrong_types_count_as_absent() {
        assert_eq!(
            metadata(
                Some(json!({})),
                Some(
                    json!({ "stdoutPersistedOutputPath": "/l/out", "outputFile": "/l/file", "childSessionId": "c2" })
                )
            ),
            r#"{"childSessionId":"c2","outputFile":"/l/file","stdoutFile":"/l/out"}"#
        );
        // The persisted path of the launch comes before its raw path and its output file.
        assert_eq!(
            metadata(
                None,
                Some(
                    json!({ "rawOutputPath": "/l/raw", "outputFile": "/l/file", "persistedOutputPath": "/l/p" })
                )
            ),
            r#"{"outputFile":"/l/p"}"#
        );
        // A workflow's response is the tail; an array as result still counts as a result.
        assert_eq!(
            metadata(
                Some(json!({ "output": { "response": "done" }, "result": [] })),
                None
            ),
            r#"{"outputTail":"done","outputTruncated":false}"#
        );
        assert_eq!(
            metadata(
                Some(
                    json!({ "result": "x", "stdoutBytes": "7", "childSessionId": 5, "output": null })
                ),
                Some(json!({ "stderrPersistedOutputPath": 1 }))
            ),
            "{}"
        );
        assert_eq!(
            metadata(
                Some(json!({ "result": { "stderr": { "text": "boom", "bytes": 4 } } })),
                None
            ),
            r#"{"outputBytes":4,"outputTail":"boom","outputTruncated":false,"stderrBytes":4,"stderrTail":"boom"}"#
        );
    }
}

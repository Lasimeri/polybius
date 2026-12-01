//! Port of `apps/zcode-cli/packages/core/src/runtime-task/notification.ts`: the
//! `<task-notification>` text that tells the model a background task has ended (one shape per
//! task type), the presentation guidance after a workflow run's notification, the 120,000
//! character cap, and the XML escaping.
//!
//! NOT PORTED (reason: the code lives in `runtime_task/workflow_notification_copy.rs`, a file of
//! lane t3 that is still a skeleton; lanes/t2/REQUESTS.md R11):
//! - the re-exports `formatWorkflowEscalationNotification`, `formatWorkflowProviderStopError`,
//!   `formatWorkflowStallNotification` and their input types;
//! - the table-driven `<error>` block of a workflow run stopped by a provider: when
//!   `failure.providerStop` is present the original writes `formatWorkflowProviderStopError`'s
//!   block (only `<>&` escaped); here [`format_task_notification`] writes `input.error` as for
//!   every other run. No workflow runs on the chat screen, so the screen never reaches it.

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunError, DynamicWorkflowRunLifecycleStatus, DynamicWorkflowRunStopReason,
};
use zc_json::number::to_js_string;
use zc_json::utf16;

use super::registry::{RuntimeTaskType, RuntimeTaskUsageSnapshot};

const TASK_NOTIFICATION_MAX_CHARS: usize = 120_000;

/// A preview of a workflow run's items (`reports` and `artifacts`): `count` is the real total,
/// `shown` the number of entries in the preview (they differ when the preview is partial).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNotificationPreview {
    /// The real total.
    pub count: u64,
    /// The preview text.
    pub preview: String,
    /// Entries in the preview.
    pub shown: u64,
}

/// What a notification says (`TaskNotificationInput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNotificationInput {
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// What the task does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The file that holds the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_file: Option<String>,
    /// A workflow run's reported items (absent: no `<reports>` section).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<TaskNotificationPreview>,
    /// A workflow run's artifacts published for the user (absent: no `<artifacts>` section).
    /// Not the run's `result` (its top-level return value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<TaskNotificationPreview>,
    /// Workflow runs only: the presentation guidance after the XML (the legacy `Workflow` tool's
    /// notification stays byte for byte, so the caller turns this on by dispatch name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_guidance: Option<bool>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The tracker's status word.
    pub status: String,
    /// A workflow run's real terminal word (`completed`, `errored`, `stopped`); it wins over
    /// `status` in the `<status>` line and the guidance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_status: Option<DynamicWorkflowRunLifecycleStatus>,
    /// Why a workflow run stopped (only with `run_status` stopped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<DynamicWorkflowRunStopReason>,
    /// A workflow run's script file as the model should see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// A workflow run's structured failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<DynamicWorkflowRunError>,
    /// The standard error file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_file: Option<String>,
    /// The standard output file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_file: Option<String>,
    /// The subagent type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_type: Option<String>,
    /// One sentence.
    pub summary: String,
    /// The task.
    pub task_id: String,
    /// The kind of task.
    pub task_type: RuntimeTaskType,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    /// Usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<RuntimeTaskUsageSnapshot>,
}

impl TaskNotificationInput {
    /// The four required fields; every optional one absent.
    pub fn new(
        task_id: impl Into<String>,
        task_type: RuntimeTaskType,
        status: impl Into<String>,
        summary: impl Into<String>,
    ) -> TaskNotificationInput {
        TaskNotificationInput {
            agent_id: None,
            description: None,
            error: None,
            output_file: None,
            reports: None,
            artifacts: None,
            delivery_guidance: None,
            result: None,
            status: status.into(),
            run_status: None,
            stop_reason: None,
            script_path: None,
            failure: None,
            stderr_file: None,
            stdout_file: None,
            subagent_type: None,
            summary: summary.into(),
            task_id: task_id.into(),
            task_type,
            tool_use_id: None,
            usage: None,
        }
    }
}

/// `formatTaskNotification`.
pub fn format_task_notification(input: &TaskNotificationInput) -> String {
    match input.task_type {
        RuntimeTaskType::LocalAgent => return format_local_agent_task_notification(input),
        RuntimeTaskType::LocalBash => return format_local_bash_task_notification(input),
        RuntimeTaskType::LocalWorkflow => return format_local_workflow_task_notification(input),
        RuntimeTaskType::LocalDynamicWorkflow | RuntimeTaskType::MonitorMcp => {}
    }
    let mut lines = vec![
        "<task-notification>".to_string(),
        format!("  <task-id>{}</task-id>", escape_xml(&input.task_id)),
    ];
    if let Some(id) = truthy(&input.tool_use_id) {
        lines.push(format!("  <tool-use-id>{}</tool-use-id>", escape_xml(id)));
    }
    lines.push(format!(
        "  <task-type>{}</task-type>",
        escape_xml(input.task_type.as_str())
    ));
    if let Some(id) = truthy(&input.agent_id) {
        lines.push(format!("  <agent-id>{}</agent-id>", escape_xml(id)));
    }
    if let Some(kind) = truthy(&input.subagent_type) {
        lines.push(format!(
            "  <subagent-type>{}</subagent-type>",
            escape_xml(kind)
        ));
    }
    if let Some(file) = truthy(&input.output_file) {
        lines.push(format!("  <output-file>{}</output-file>", escape_xml(file)));
    }
    if let Some(file) = truthy(&input.stdout_file) {
        lines.push(format!("  <stdout-file>{}</stdout-file>", escape_xml(file)));
    }
    if let Some(file) = truthy(&input.stderr_file) {
        lines.push(format!("  <stderr-file>{}</stderr-file>", escape_xml(file)));
    }
    lines.push(format!("  <status>{}</status>", escape_xml(&input.status)));
    if let Some(description) = truthy(&input.description) {
        lines.push(format!(
            "  <description>{}</description>",
            escape_xml(description)
        ));
    }
    lines.push(format!(
        "  <summary>{}</summary>",
        escape_xml(&input.summary)
    ));
    if let Some(result) = &input.result {
        lines.push(format!("  <result>{}</result>", escape_xml(result)));
    }
    if let Some(error) = &input.error {
        lines.push(format!("  <error>{}</error>", escape_xml(error)));
    }
    let usage = format_usage(input.usage.as_ref());
    if !usage.is_empty() {
        lines.push("  <usage>".to_string());
        lines.extend(usage.into_iter().map(|line| format!("    {line}")));
        lines.push("  </usage>".to_string());
    }
    lines.push("</task-notification>".to_string());
    truncate_task_notification(&lines.join("\n"))
}

fn format_local_bash_task_notification(input: &TaskNotificationInput) -> String {
    let mut lines = vec![
        "<task-notification>".to_string(),
        format!(
            "<task-id>{}</task-id>",
            escape_local_bash_xml(&input.task_id)
        ),
    ];
    if let Some(id) = truthy(&input.tool_use_id) {
        lines.push(format!(
            "<tool-use-id>{}</tool-use-id>",
            escape_local_bash_xml(id)
        ));
    }
    if let Some(file) = truthy(&input.output_file) {
        lines.push(format!(
            "<output-file>{}</output-file>",
            escape_local_bash_xml(file)
        ));
    }
    lines.push(format!(
        "<status>{}</status>",
        escape_local_bash_xml(&input.status)
    ));
    lines.push(format!(
        "<summary>{}</summary>",
        escape_local_bash_xml(&input.summary)
    ));
    lines.push("</task-notification>".to_string());
    lines.join("\n")
}

fn format_local_agent_task_notification(input: &TaskNotificationInput) -> String {
    let mut lines = vec![
        "<task-notification>".to_string(),
        format!("<task-id>{}</task-id>", escape_xml(&input.task_id)),
    ];
    if let Some(id) = truthy(&input.tool_use_id) {
        lines.push(format!("<tool-use-id>{}</tool-use-id>", escape_xml(id)));
    }
    if let Some(file) = truthy(&input.output_file) {
        lines.push(format!("<output-file>{}</output-file>", escape_xml(file)));
    }
    lines.push(format!("<status>{}</status>", escape_xml(&input.status)));
    lines.push(format!("<summary>{}</summary>", escape_xml(&input.summary)));
    if let Some(result) = &input.result {
        lines.push(format!("<result>{}</result>", escape_xml(result)));
    }
    if let Some(error) = &input.error {
        lines.push(format!("<error>{}</error>", escape_xml(error)));
    }
    if let Some(usage) = format_local_agent_usage(input.usage.as_ref()) {
        lines.push(usage);
    }
    lines.push("</task-notification>".to_string());
    truncate_task_notification(&lines.join("\n"))
}

fn format_local_workflow_task_notification(input: &TaskNotificationInput) -> String {
    let status = input
        .run_status
        .map_or_else(|| input.status.clone(), wire_name);
    let mut lines = vec![
        "<task-notification>".to_string(),
        format!("<task-id>{}</task-id>", escape_xml(&input.task_id)),
    ];
    if let Some(id) = truthy(&input.tool_use_id) {
        lines.push(format!("<tool-use-id>{}</tool-use-id>", escape_xml(id)));
    }
    if let Some(file) = truthy(&input.output_file) {
        lines.push(format!("<output-file>{}</output-file>", escape_xml(file)));
    }
    // A run's three terminal words win over the tracker's word (the legacy `Workflow` tool
    // carries no run status and stays byte for byte).
    lines.push(format!("<status>{}</status>", escape_xml(&status)));
    if let Some(reason) = input.stop_reason {
        lines.push(format!(
            "<stop-reason>{}</stop-reason>",
            escape_xml(&wire_name(reason))
        ));
    }
    if let Some(description) = truthy(&input.description) {
        lines.push(format!(
            "<description>{}</description>",
            escape_xml(description)
        ));
    }
    lines.push(format!("<summary>{}</summary>", escape_xml(&input.summary)));
    if let Some(result) = &input.result {
        lines.push(format!("<result>{}</result>", escape_xml(result)));
    }
    // The provider-stop block is not ported (module text): the plain error line for every run.
    if let Some(error) = &input.error {
        lines.push(format!("<error>{}</error>", escape_xml(error)));
    }
    // The reported items come after the result and the error: the run's ending is what the
    // model reads first; the 120k cap cuts this section before the result.
    if let Some(reports) = &input.reports {
        lines.push(format!(
            "<reports count=\"{}\"{}>",
            reports.count,
            shown(reports)
        ));
        lines.push(escape_xml(&reports.preview));
        lines.push("</reports>".to_string());
    }
    // The artifacts come after the reports: the items are the body, the artifact list an index
    // (the user already sees the cards); the cap cuts this section first.
    if let Some(artifacts) = &input.artifacts {
        lines.push(format!(
            "<artifacts count=\"{}\"{}>",
            artifacts.count,
            shown(artifacts)
        ));
        lines.push(escape_xml(&artifacts.preview));
        lines.push("</artifacts>".to_string());
    }
    lines.push("</task-notification>".to_string());
    // The guidance comes last: the cap cuts it before the items.
    if input.delivery_guidance == Some(true) {
        lines.push(String::new());
        lines.push(workflow_delivery_guidance(&WorkflowDeliveryGuidanceInput {
            status: &status,
            stop_reason: input.stop_reason,
            has_artifacts: input.artifacts.is_some(),
            run_id: &input.task_id,
            script_path: input.script_path.as_deref(),
        }));
    }
    truncate_task_notification(&lines.join("\n"))
}

/// ` shown="n"` when the preview is partial.
fn shown(preview: &TaskNotificationPreview) -> String {
    if preview.shown < preview.count {
        format!(" shown=\"{}\"", preview.shown)
    } else {
        String::new()
    }
}

struct WorkflowDeliveryGuidanceInput<'a> {
    status: &'a str,
    stop_reason: Option<DynamicWorkflowRunStopReason>,
    has_artifacts: bool,
    run_id: &'a str,
    script_path: Option<&'a str>,
}

/// The presentation guidance at the end of a workflow run's terminal notification: present the
/// run's outcome as a deliverable instead of restating JSON; one branch per terminal word and
/// per stop reason, each naming its next step.
fn workflow_delivery_guidance(input: &WorkflowDeliveryGuidanceInput<'_>) -> String {
    const DASH: &str = "\u{2014}";
    let run_id = input.run_id;
    // The artifacts sentence only when an `<artifacts>` section is really there.
    let artifacts_sentence: Vec<String> = if input.has_artifacts {
        vec!["Artifacts listed above are already in front of the user as cards; refer to them by title and do not paste their contents. The one marked primary is the deliverable: point the user to it first.".to_string()]
    } else {
        Vec::new()
    };
    let artifacts_short: Vec<String> = if input.has_artifacts {
        vec!["Artifacts listed above are already in front of the user.".to_string()]
    } else {
        Vec::new()
    };
    let join = |head: Vec<String>, tail: Vec<String>| -> String {
        head.into_iter()
            .chain(tail)
            .collect::<Vec<String>>()
            .join("\n")
    };
    if input.status == "completed" {
        let mut lines = vec![
            "The workflow completed. Present its outcome to the user as a deliverable, in this order: the conclusion; each finding with its evidence (path and line, or the command and output that showed it); which findings were confirmed by a deterministic check or an independent subagent and which are judged only; what the run did not cover.".to_string(),
            "The reported items above are individual findings: present them individually and keep their evidence. When the preview is partial (count greater than shown), say so and read the rest with GetWorkflowRun.".to_string(),
        ];
        lines.extend(artifacts_sentence);
        lines.push("Do not restate the phase graph or the script.".to_string());
        return lines.join("\n");
    }
    match input.stop_reason {
        // A run the user stopped is a decision, not an accident.
        Some(DynamicWorkflowRunStopReason::User) => {
            return join(
                vec![
                    "The user stopped this workflow on purpose. Do not resume it with ResumeWorkflowRun and do not amend or rebuild it unless the user asks you to.".to_string(),
                    format!("Present what it finished before it was stopped: the reported items above are finished findings {DASH} show them individually with their evidence. Then stop and wait for the user to say what happens next."),
                ],
                artifacts_short,
            );
        }
        Some(DynamicWorkflowRunStopReason::Model) => {
            let script = input.script_path.map_or_else(String::new, |path| {
                format!(" Its script is at {path}: edit that file and pass `path`.")
            });
            return join(
                vec![
                    format!(
                        "You stopped this workflow with TaskStop. If you stopped it to fix the script, do that now: call AmendWorkflow with this run's ID and the corrected script {DASH} everything that settled before the stop is imported as cache, and the sooner the fix runs the less it re-pays. (Next time, amend the running run directly: AmendWorkflow stops it for you.){script}"
                    ),
                    format!(
                        "Otherwise present what it finished: the reported items above are finished findings {DASH} show them individually with their evidence. Resume it unchanged only if that is what the user wants."
                    ),
                ],
                artifacts_short,
            );
        }
        Some(DynamicWorkflowRunStopReason::Provider) => {
            return join(
                vec![
                    format!(
                        "A provider-side error stopped this run; the <error> block above names the cause and the fix. Present what the run finished: the reported items above are finished findings {DASH} show them individually with their evidence."
                    ),
                    format!(
                        "Then resolve the cause with the user before calling ResumeWorkflowRun with run_id=\"{run_id}\" {DASH} finished steps replay from the journal. Do not rebuild the workflow."
                    ),
                ],
                artifacts_short,
            );
        }
        Some(DynamicWorkflowRunStopReason::Interrupted) => {
            return join(
                vec![
                    format!(
                        "The process that owned this run exited before it finished. Present what it finished: the reported items above are finished findings {DASH} show them individually with their evidence."
                    ),
                    format!(
                        "Then call ResumeWorkflowRun with run_id=\"{run_id}\" {DASH} finished steps replay from the journal and only the unfinished ones run again."
                    ),
                ],
                artifacts_short,
            );
        }
        // Normally unreachable (the coordinator suppresses a superseded run's notification);
        // kept so that an old port does not say "resume it".
        Some(DynamicWorkflowRunStopReason::Superseded) => {
            return join(
                vec!["This run was stopped because you amended it: a newer run supersedes it and is already running. Do not resume this run and do not amend it again; wait for the successor's notification.".to_string()],
                artifacts_short,
            );
        }
        None => {}
    }
    if input.status == "stopped" {
        // No reason (an old port): stopped and resumable, without guessing who stopped it.
        return join(
            vec![
                format!(
                    "This workflow was stopped before it finished. Present what it salvaged first: the reported items above are finished findings {DASH} show them individually with their evidence."
                ),
                format!(
                    "It can be continued with ResumeWorkflowRun (run_id=\"{run_id}\"); ask the user before resuming a run you did not stop yourself."
                ),
            ],
            artifacts_short,
        );
    }
    if input.status == "errored" {
        let mut lines = vec![format!(
            "The workflow script failed. Present what it salvaged first: the reported items above are finished findings {DASH} show them individually with their evidence. Then explain the failure and what it means for the user's request."
        )];
        lines.extend(artifacts_short);
        lines.push(match input.script_path {
            None => format!("Fix the script and submit it with AmendWorkflow (run_id=\"{run_id}\") so finished work is reused. ResumeWorkflowRun will refuse this run: replaying the same script would fail the same way."),
            Some(path) => format!("The run's script is at {path}. Edit that file in place, then call AmendWorkflow (run_id=\"{run_id}\", path=\"{path}\") so finished work is reused {DASH} do not paste the script inline. ResumeWorkflowRun will refuse this run: replaying the same script would fail the same way."),
        });
        return lines.join("\n");
    }
    // Fallback (the legacy `Workflow` tool's failed or killed, or an unknown word).
    let mut lines = vec![format!(
        "The workflow did not complete. Present what it salvaged first: the reported items above are finished findings {DASH} show them individually with their evidence. Then explain the failure and what it means for the user's request."
    )];
    lines.extend(artifacts_short);
    lines.push("If the script itself was wrong, a corrected script submitted with AmendWorkflow re-uses the finished work; if the process died (error code Interrupted), the run is resumable as-is.".to_string());
    lines.join("\n")
}

fn format_local_agent_usage(input: Option<&RuntimeTaskUsageSnapshot>) -> Option<String> {
    let input = input?;
    let mut segments = Vec::new();
    let total_tokens = input.total_tokens.or_else(|| {
        input
            .model_usage
            .as_ref()
            .and_then(|usage| usage.total_tokens)
            .map(|tokens| tokens as f64)
    });
    if let Some(tokens) = total_tokens {
        segments.push(format!(
            "<subagent_tokens>{}</subagent_tokens>",
            to_js_string(tokens)
        ));
    }
    if let Some(count) = input.tool_use_count {
        segments.push(format!("<tool_uses>{}</tool_uses>", to_js_string(count)));
    }
    if let Some(duration) = input.duration_ms {
        segments.push(format!(
            "<duration_ms>{}</duration_ms>",
            to_js_string(duration)
        ));
    }
    if segments.is_empty() {
        return None;
    }
    Some(format!("<usage>{}</usage>", segments.concat()))
}

fn format_usage(input: Option<&RuntimeTaskUsageSnapshot>) -> Vec<String> {
    let Some(input) = input else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if let Some(tokens) = input.total_tokens {
        lines.push(format!(
            "<total-tokens>{}</total-tokens>",
            to_js_string(tokens)
        ));
    }
    if let Some(count) = input.tool_use_count {
        lines.push(format!("<tool-uses>{}</tool-uses>", to_js_string(count)));
    }
    if let Some(duration) = input.duration_ms {
        lines.push(format!(
            "<duration-ms>{}</duration-ms>",
            to_js_string(duration)
        ));
    }
    if let Some(usage) = &input.model_usage {
        let fields = [
            ("input-tokens", usage.input_tokens),
            ("output-tokens", usage.output_tokens),
            ("cache-read-tokens", usage.cache_read_tokens),
            ("cache-write-tokens", usage.cache_write_tokens),
            ("reasoning-tokens", usage.reasoning_tokens),
        ];
        for (tag, value) in fields {
            if let Some(value) = value {
                lines.push(format!("<{tag}>{value}</{tag}>"));
            }
        }
    }
    lines
}

/// `truncateTaskNotification`: at most 120,000 UTF-16 units, then `\n[truncated]`.
pub fn truncate_task_notification(value: &str) -> String {
    if utf16::len(value) <= TASK_NOTIFICATION_MAX_CHARS {
        return value.to_string();
    }
    format!(
        "{}\n[truncated]",
        utf16::slice(value, 0, TASK_NOTIFICATION_MAX_CHARS as i64)
    )
}

/// `escapeXml`: `<`, `>`, `&`, `'` and `"`.
pub fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '&' => escaped.push_str("&amp;"),
            '\'' => escaped.push_str("&apos;"),
            '"' => escaped.push_str("&quot;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// `escapeLocalBashXml`: only `<`, `>` and `&` (quotes stay, so the model can copy them).
fn escape_local_bash_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '&' => escaped.push_str("&amp;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// A JavaScript truthiness test of an optional string (absent and empty are false).
fn truthy(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// The serde name of a string-literal enum.
fn wire_name<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    //! Every expected value was printed by the original (`./x js
    //! lanes/t2/runtime_task_probe.ts`, lines `note.*`: UTF-16 length and FNV-1a 64 of the UTF-8
    //! bytes; the inputs below are the probe's JSON, character for character).
    use super::*;

    /// FNV-1a 64 over the UTF-8 bytes, as the probe computes it.
    pub(crate) fn fnv(text: &str) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{hash:016x}")
    }

    const CASES: &str = r#"[
["bash_full", {"taskId":"exec_1","taskType":"local_bash","toolUseId":"call_<1>","outputFile":"/o/a&b<c>.log","status":"completed","summary":"Background command \"x 'y'\" completed (exit code 0)","description":"ignored","result":"ignored","error":"ignored"}],
["bash_minimal", {"taskId":"t","taskType":"local_bash","status":"killed","summary":"s"}],
["agent_full", {"taskId":"a&1","taskType":"local_agent","toolUseId":"call_2","outputFile":"/o/x.output","status":"completed","summary":"Agent \"q\" done","result":"r<1>'\"","error":"e&","usage":{"totalTokens":10,"toolUseCount":2,"durationMs":1500.5}}],
["agent_model_tokens", {"taskId":"a","taskType":"local_agent","status":"failed","summary":"s","result":"","usage":{"modelUsage":{"totalTokens":42}}}],
["agent_usage_empty", {"taskId":"a","taskType":"local_agent","status":"failed","summary":"s","usage":{}}],
["agent_usage_duration", {"taskId":"a","taskType":"local_agent","status":"running","summary":"s","usage":{"durationMs":0}}],
["generic_full", {"taskId":"m1","taskType":"monitor_mcp","toolUseId":"c<3>","agentId":"ag","subagentType":"st","outputFile":"o","stdoutFile":"so","stderrFile":"se","status":"running","description":"de\"s","summary":"su","result":"","error":"x","usage":{"totalTokens":1,"toolUseCount":2,"durationMs":3,"modelUsage":{"inputTokens":4,"outputTokens":5,"cacheReadTokens":6,"cacheWriteTokens":7,"reasoningTokens":8}}}],
["generic_minimal", {"taskId":"d1","taskType":"local_dynamic_workflow","status":"completed","summary":"s","usage":{"modelUsage":{"totalTokens":9}}}],
["wf_completed", {"taskId":"run_1","taskType":"local_workflow","toolUseId":"c","outputFile":"of","status":"completed","runStatus":"completed","description":"des","summary":"Workflow \"w\" completed.","result":"{\"a\":1}","error":"ignored-not","reports":{"count":3,"preview":"a<b\nc","shown":2},"artifacts":{"count":1,"preview":"- x","shown":1},"deliveryGuidance":true}],
["wf_completed_plain", {"taskId":"run_1","taskType":"local_workflow","status":"completed","summary":"s","deliveryGuidance":true}],
["wf_user", {"taskId":"run_2","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"user","summary":"s","artifacts":{"count":2,"preview":"p","shown":2},"deliveryGuidance":true}],
["wf_model_script", {"taskId":"run_3","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"model","scriptPath":"w/s.ts","summary":"s","deliveryGuidance":true}],
["wf_model_plain", {"taskId":"run_3","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"model","summary":"s","artifacts":{"count":5,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_provider", {"taskId":"run_4","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"provider","summary":"s","error":"boom","failure":{"code":"ProviderStop","message":"m"},"deliveryGuidance":true}],
["wf_interrupted", {"taskId":"run_5","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"interrupted","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_superseded", {"taskId":"run_6","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"superseded","summary":"s","deliveryGuidance":true}],
["wf_stopped", {"taskId":"run_7","taskType":"local_workflow","status":"killed","runStatus":"stopped","summary":"s","deliveryGuidance":true}],
["wf_errored_script", {"taskId":"run_8","taskType":"local_workflow","status":"failed","runStatus":"errored","scriptPath":"/abs/s.ts","summary":"s","error":"bad","deliveryGuidance":true}],
["wf_errored_plain", {"taskId":"run_8","taskType":"local_workflow","status":"failed","runStatus":"errored","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_fallback", {"taskId":"run_9","taskType":"local_workflow","status":"failed","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_no_guidance", {"taskId":"run_10","taskType":"local_workflow","status":"killed","stopReason":"user","summary":"s","reports":{"count":0,"preview":"","shown":0}}]
]"#;

    #[test]
    fn notifications_equal_the_original() {
        let expected = [
            ("bash_full", 256, "a1fa3c8da36e3ef8"),
            ("bash_minimal", 106, "291f699bfc132581"),
            ("agent_full", 383, "b1d10528834a9e50"),
            ("agent_model_tokens", 177, "905979eba1c36abb"),
            ("agent_usage_empty", 106, "785b5e6db319ea66"),
            ("agent_usage_duration", 151, "c944b99ca1e497ac"),
            ("generic_full", 752, "e51e902b0ba00567"),
            ("generic_minimal", 164, "4433b0973e64b900"),
            ("wf_completed", 1161, "d9f296419094b2f2"),
            ("wf_completed_plain", 695, "5c6a265ba4eefe38"),
            ("wf_user", 580, "b60df08d65b37f92"),
            ("wf_model_script", 732, "fe2aa2cfd49d6523"),
            ("wf_model_plain", 779, "1e681cb26d066828"),
            ("wf_provider", 546, "f47cca9cb3b06f52"),
            ("wf_interrupted", 552, "fa9f576d238c51b2"),
            ("wf_superseded", 334, "c0f1b96dd8317f2e"),
            ("wf_stopped", 406, "aee190b2130d0bde"),
            ("wf_errored_script", 621, "b26005a99a61b69a"),
            ("wf_errored_plain", 610, "043e4bb4c73ae829"),
            ("wf_fallback", 609, "5ef7511630e88067"),
            ("wf_no_guidance", 175, "30da492dea523c17"),
            ("trunc_agent_even", 120_012, "5122ab1c18b9a214"),
            ("trunc_agent_odd", 120_012, "0083dab43c2348cc"),
            ("trunc_generic", 120_012, "bb8d6e6b8aabcdc6"),
            ("trunc_bash_never", 130_108, "ff608fc941fe7f9e"),
            ("trunc_at_limit", 120_000, "80417e9448267096"),
            ("trunc_over_limit", 120_012, "52137a359d15fe0c"),
        ];
        let mut inputs: Vec<(String, TaskNotificationInput)> =
            serde_json::from_str(CASES).expect("the probe's cases parse");
        let astral = "\u{1d11e}";
        let long = |task_type: RuntimeTaskType, result: String| TaskNotificationInput {
            result: Some(result),
            ..TaskNotificationInput::new("t", task_type, "completed", "s")
        };
        let agent = RuntimeTaskType::LocalAgent;
        let monitor = RuntimeTaskType::MonitorMcp;
        // trunc.base 172: the generic notification of this shape with an empty result.
        let base = utf16::len(&format_task_notification(&long(monitor, String::new())));
        assert_eq!(base, 172);
        inputs.extend([
            (
                "trunc_agent_even".to_string(),
                long(agent, astral.repeat(60_000)),
            ),
            (
                "trunc_agent_odd".to_string(),
                long(agent, format!("a{}", astral.repeat(60_000))),
            ),
            (
                "trunc_generic".to_string(),
                long(monitor, "x".repeat(120_000)),
            ),
            (
                "trunc_bash_never".to_string(),
                TaskNotificationInput::new(
                    "t",
                    RuntimeTaskType::LocalBash,
                    "completed",
                    "y".repeat(130_000),
                ),
            ),
            (
                "trunc_at_limit".to_string(),
                long(monitor, "z".repeat(120_000 - base)),
            ),
            (
                "trunc_over_limit".to_string(),
                long(monitor, "z".repeat(120_001 - base)),
            ),
        ]);
        assert_eq!(inputs.len(), expected.len());
        for ((name, input), (expected_name, length, hash)) in inputs.iter().zip(expected) {
            assert_eq!(name, expected_name);
            let text = format_task_notification(input);
            assert_eq!(
                (utf16::len(&text), fnv(&text).as_str()),
                (length, hash),
                "{name}: {text:?}"
            );
        }
    }

    #[test]
    fn short_notifications_in_full() {
        let inputs: Vec<(String, TaskNotificationInput)> = serde_json::from_str(CASES).unwrap();
        let text = |name: &str| {
            format_task_notification(&inputs.iter().find(|(n, _)| n == name).unwrap().1)
        };
        assert_eq!(
            text("bash_full"),
            "<task-notification>\n<task-id>exec_1</task-id>\n<tool-use-id>call_&lt;1&gt;</tool-use-id>\n<output-file>/o/a&amp;b&lt;c&gt;.log</output-file>\n<status>completed</status>\n<summary>Background command \"x 'y'\" completed (exit code 0)</summary>\n</task-notification>"
        );
        assert_eq!(
            text("agent_full"),
            "<task-notification>\n<task-id>a&amp;1</task-id>\n<tool-use-id>call_2</tool-use-id>\n<output-file>/o/x.output</output-file>\n<status>completed</status>\n<summary>Agent &quot;q&quot; done</summary>\n<result>r&lt;1&gt;&apos;&quot;</result>\n<error>e&amp;</error>\n<usage><subagent_tokens>10</subagent_tokens><tool_uses>2</tool_uses><duration_ms>1500.5</duration_ms></usage>\n</task-notification>"
        );
        assert_eq!(
            text("generic_minimal"),
            "<task-notification>\n  <task-id>d1</task-id>\n  <task-type>local_dynamic_workflow</task-type>\n  <status>completed</status>\n  <summary>s</summary>\n</task-notification>"
        );
        // escapeXml, truncate.short
        assert_eq!(
            escape_xml("<a href='x'>&\"</a>"),
            "&lt;a href=&apos;x&apos;&gt;&amp;&quot;&lt;/a&gt;"
        );
        assert_eq!(truncate_task_notification("abc"), "abc");
    }
}

//! Port of `apps/zcode-cli/packages/core/src/runtime-task/workflow-notification-copy.ts` (372
//! lines): the in-run notifications of a workflow run (escalated question, hole, run-level
//! stall, the reminder of open decisions) and the provider-stop error text the terminal
//! notification and GetWorkflowRun share.
//!
//! Differences from the original:
//! - Numbers the original prints from JavaScript numbers are integers here where the value is
//!   one (`cap`, `line`, `ordinal`, `total`); `sinceMs` stays an `f64` (it is floored for
//!   `<since-ms>` and rounded for the minutes).
//! - `WorkflowBlockedNotificationInput.now` is an `i64` (epoch ms), the type of
//!   `WorkflowBlockedReminder.now` that the only caller passes; the questions' `askedAt` is an
//!   `i64` in the contracts.
//! - The non-ASCII characters of the texts (em-dash, ellipsis) are Rust escapes.

use zc_contracts::interfaces::dynamic_workflow_run_hole_port::DynamicWorkflowRunHole;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunError, DynamicWorkflowRunPendingQuestion, DynamicWorkflowRunProviderStopKind,
};
use zc_json::utf16;

use crate::runtime_task::notification::{escape_xml, truncate_task_notification};

/// The header every in-run notification shares, so that the model does not read a system
/// notification as user input.
const SYSTEM_NOTIFICATION_BANNER: [&str; 4] = [
    "[SYSTEM NOTIFICATION - NOT USER INPUT]",
    "This is an automated workflow event, NOT a message from the user.",
    "Do NOT interpret this as user acknowledgement, confirmation, or response to any pending \
     question.",
    "",
];

fn banner_lines() -> Vec<String> {
    SYSTEM_NOTIFICATION_BANNER
        .iter()
        .map(|line| line.to_string())
        .collect()
}

/// JavaScript's `Math.round` (halves round up).
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `formatWorkflowProviderStopError(failure, runId)`: the `<error>` block of `stopped(provider)`.
/// Two sentences chosen by `providerStop.kind`, then the fact line and the provider's raw line;
/// every placeholder has a fallback.
pub fn format_workflow_provider_stop_error(
    failure: &DynamicWorkflowRunError,
    run_id: &str,
) -> String {
    let Some(details) = failure.provider_stop.as_ref() else {
        return failure.message.clone();
    };
    let provider = details
        .provider_label
        .as_deref()
        .or(details.provider_id.as_deref())
        .unwrap_or("the provider");
    let provider_ref = match (
        details.provider_label.as_deref(),
        details.provider_id.as_deref(),
    ) {
        (Some(label), Some(id)) => format!("{label} ({id})"),
        _ => provider.to_string(),
    };
    let subagent = details
        .subagent_name
        .as_deref()
        .or(details.subagent.as_deref())
        .unwrap_or("a subagent");
    let phase = details
        .phase
        .as_ref()
        .map(|phase| format!(" (phase \"{phase}\")"))
        .unwrap_or_default();
    let model = details.model_id.as_deref().unwrap_or("the current model");
    let code = details
        .provider_code
        .as_deref()
        .unwrap_or(details.reason.as_str());
    let resume = format!("then call ResumeWorkflowRun with run_id=\"{run_id}\"");
    let (first, second) = match details.kind {
        DynamicWorkflowRunProviderStopKind::Auth => (
            format!(
                "Sign-in to {provider_ref} expired while subagent {subagent}{phase} was running."
            ),
            format!(
                "Ask the user to sign in to {provider} again, {resume}. Finished steps are kept."
            ),
        ),
        DynamicWorkflowRunProviderStopKind::NotConfigured => (
            format!(
                "Provider {} is not configured on this machine, so subagent {subagent}{phase} \
                 could not send its request.",
                details.provider_id.as_deref().unwrap_or(provider)
            ),
            format!(
                "Ask the user to configure the provider or switch this session to another \
                 model, {resume}."
            ),
        ),
        DynamicWorkflowRunProviderStopKind::ModelUnavailable => (
            format!(
                "Model {model} is not available on {provider} (not in the user's plan, or \
                 retired)."
            ),
            format!(
                "Ask the user to switch this session to a model the plan includes, {resume}. \
                 Subagents follow the session's model."
            ),
        ),
        DynamicWorkflowRunProviderStopKind::InvalidRequest => (
            format!(
                "{provider} rejected subagent {subagent}{phase}'s request as invalid (code \
                 {code})."
            ),
            format!(
                "Switching the session to another model usually clears this; {resume}. If it \
                 stops again with the same code, show the raw message to the user."
            ),
        ),
        DynamicWorkflowRunProviderStopKind::Quota => match details.reset_at {
            None => (
                format!("{provider} reports the user's quota is exhausted (code {code})."),
                format!(
                    "Ask the user to top up or upgrade the plan, or switch to another provider, \
                     {resume}."
                ),
            ),
            Some(reset_at) => (
                format!(
                    "{provider} reports the user's usage cap is reached (code {code}); it resets \
                     at {}.",
                    zc_json::date::to_iso(reset_at)
                ),
                format!(
                    "Tell the user; after the reset, call ResumeWorkflowRun with \
                     run_id=\"{run_id}\". Do not rebuild the workflow."
                ),
            ),
        },
        DynamicWorkflowRunProviderStopKind::Other => (
            format!(
                "{provider} refused subagent {subagent}{phase}'s request with a permanent error \
                 (code {code})."
            ),
            format!(
                "Resolve it with the user (the raw message below says what the provider wants), \
                 {resume}."
            ),
        ),
    };
    let mut facts = vec![
        format!(
            "provider={}",
            details.provider_id.as_deref().unwrap_or("unknown")
        ),
        format!("model={}", details.model_id.as_deref().unwrap_or("unknown")),
        format!(
            "subagent={}",
            details.subagent.as_deref().unwrap_or("unknown")
        ),
    ];
    if let Some(phase) = details.phase.as_ref() {
        facts.push(format!("phase={phase}"));
    }
    facts.push(format!("code={code}"));
    let mut lines = vec![first, second, facts.join(" ")];
    if let Some(raw) = details.raw_message.as_ref() {
        lines.push(format!("raw: {raw}"));
    }
    lines.join("\n")
}

/// `WorkflowStallNotificationInput`: the in-run notice of a run-level stall (no model request of
/// the run succeeded for 20 minutes).
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowStallNotificationInput {
    /// `runLabel`
    pub run_label: String,
    /// `runId`
    pub run_id: String,
    /// `sinceMs`
    pub since_ms: f64,
    /// `reason?`
    pub reason: Option<String>,
    /// `cap?`
    pub cap: Option<i64>,
}

/// `formatWorkflowStallNotification(input)`.
pub fn format_workflow_stall_notification(input: &WorkflowStallNotificationInput) -> String {
    let minutes = js_round(input.since_ms / 60_000.0).max(1.0) as i64;
    let mut lines = banner_lines();
    lines.extend([
        "<workflow-stall>".to_string(),
        format!("  <run-id>{}</run-id>", escape_xml(&input.run_id)),
        format!("  <run>{}</run>", escape_xml(&input.run_label)),
        format!(
            "  <since-ms>{}</since-ms>",
            input.since_ms.floor().max(0.0) as i64
        ),
    ]);
    if let Some(reason) = input.reason.as_ref() {
        lines.push(format!(
            "  <dominant-reason>{}</dominant-reason>",
            escape_xml(reason)
        ));
    }
    if let Some(cap) = input.cap {
        lines.push(format!("  <cap>{cap}</cap>"));
    }
    let reason_clause = match input.reason.as_ref() {
        None => "the provider keeps failing requests".to_string(),
        Some(reason) => format!("the provider keeps answering {reason}"),
    };
    let cap_clause = input
        .cap
        .map(|cap| format!(" (current fan-out {cap})"))
        .unwrap_or_default();
    lines.extend([
        "</workflow-stall>".to_string(),
        String::new(),
        format!(
            "Workflow run {} ({}) has not completed a model request in {minutes} minutes; \
             {reason_clause} and the run is retrying with backoff{cap_clause}.",
            input.run_label, input.run_id
        ),
        "It is still running and needs nothing from you. Tell the user if they are waiting on \
         it; they can stop it from the run card. Do not cancel or rebuild it on your own."
            .to_string(),
    ]);
    truncate_task_notification(&lines.join("\n"))
}

/// `WorkflowEscalationNotificationInput`: a blocking question an actor of a running run
/// escalated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowEscalationNotificationInput {
    /// `runLabel`: the run's display name (the caller falls back to the run id).
    pub run_label: String,
    /// `runId`
    pub run_id: String,
    /// `qid`
    pub qid: String,
    /// `actor`: the actor's readable name (the caller falls back to the structured ref).
    pub actor: String,
    /// `question`
    pub question: String,
    /// `context?`
    pub context: Option<String>,
}

/// `formatWorkflowEscalationNotification(input)`.
pub fn format_workflow_escalation_notification(
    input: &WorkflowEscalationNotificationInput,
) -> String {
    let mut lines = banner_lines();
    lines.extend([
        "<workflow-escalation>".to_string(),
        format!("  <run-id>{}</run-id>", escape_xml(&input.run_id)),
        format!("  <run>{}</run>", escape_xml(&input.run_label)),
        format!("  <question-id>{}</question-id>", escape_xml(&input.qid)),
        format!("  <subagent>{}</subagent>", escape_xml(&input.actor)),
        format!("  <question>{}</question>", escape_xml(&input.question)),
    ]);
    if let Some(context) = input.context.as_ref().filter(|context| !context.is_empty()) {
        lines.push(format!("  <context>{}</context>", escape_xml(context)));
    }
    lines.extend([
        "</workflow-escalation>".to_string(),
        String::new(),
        format!(
            "Subagent {} in workflow run {} ({}) escalated a blocking question and is parked on \
             that call waiting for your answer.",
            input.actor, input.run_label, input.run_id
        ),
        format!(
            "Next step: call ResolveWorkflowQuestion with question_id=\"{}\" and your answer.",
            input.qid
        ),
        "The run is still running: only the subagent that asked is parked \u{2014} every other \
         subagent and the script's control flow keep going. So do not drop what you are doing, \
         but do not leave it unanswered either: nothing times out on its behalf."
            .to_string(),
        "If this notification is ever lost, GetWorkflowRun lists the questions this run still \
         owes an answer to."
            .to_string(),
    ]);
    truncate_task_notification(&lines.join("\n"))
}

/// `WorkflowHoleNotificationInput`: the script reached a hole and waits for the main agent to
/// write its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowHoleNotificationInput {
    /// `runLabel`
    pub run_label: String,
    /// `runId`
    pub run_id: String,
    /// `holeId`
    pub hole_id: String,
    /// `name`
    pub name: String,
    /// `type`
    pub type_: String,
    /// `prompt?`
    pub prompt: Option<String>,
    /// `draftPath?`
    pub draft_path: Option<String>,
    /// `line?`
    pub line: Option<i64>,
    /// `before?`
    pub before: Option<String>,
    /// `after?`
    pub after: Option<String>,
}

/// `formatWorkflowHoleNotification(input)`.
pub fn format_workflow_hole_notification(input: &WorkflowHoleNotificationInput) -> String {
    let mut lines = banner_lines();
    lines.extend([
        "<workflow-hole>".to_string(),
        format!("  <run-id>{}</run-id>", escape_xml(&input.run_id)),
        format!("  <run>{}</run>", escape_xml(&input.run_label)),
        format!("  <hole-id>{}</hole-id>", escape_xml(&input.hole_id)),
        format!("  <name>{}</name>", escape_xml(&input.name)),
        format!("  <type>{}</type>", escape_xml(&input.type_)),
    ]);
    if let Some(prompt) = input.prompt.as_ref().filter(|prompt| !prompt.is_empty()) {
        lines.push(format!("  <prompt>{}</prompt>", escape_xml(prompt)));
    }
    if let Some(draft_path) = input.draft_path.as_ref() {
        lines.push(format!("  <draft>{}</draft>", escape_xml(draft_path)));
    }
    if let Some(line) = input.line {
        lines.push(format!("  <line>{line}</line>"));
    }
    if let Some(before) = input.before.as_ref() {
        lines.push(format!("  <before>{}</before>", escape_xml(before)));
    }
    if let Some(after) = input.after.as_ref() {
        lines.push(format!("  <after>{}</after>", escape_xml(after)));
    }
    let place = match (input.before.as_ref(), input.after.as_ref()) {
        (Some(before), Some(after)) => format!(" between phases \"{before}\" and \"{after}\""),
        (Some(before), None) => format!(" after phase \"{before}\""),
        (None, Some(after)) => format!(" before phase \"{after}\""),
        (None, None) => String::new(),
    };
    let draft = match input.draft_path.as_ref() {
        None => "Read the run's script with GetWorkflowRun for the context".to_string(),
        Some(draft_path) => format!(
            "Read the draft at {draft_path}{} for the context",
            input
                .line
                .map(|line| format!(" (the hole is on line {line})"))
                .unwrap_or_default()
        ),
    };
    lines.extend([
        "</workflow-hole>".to_string(),
        String::new(),
        format!(
            "Workflow run {} ({}) reached the hole \"{}\" ({}){place} and is waiting for you to \
             write its body.",
            input.run_label, input.run_id, input.name, input.hole_id
        ),
        format!(
            "Next step: {draft}, write the statements of the hole's function, and call \
             FillWorkflowHole with run_id=\"{}\" and hole_id=\"{}\" and the body as `script`.",
            input.run_id, input.hole_id
        ),
        format!(
            "The body is compiled where the hole stands and sees every binding declared before \
             it; it must return a value of type `{type_}` \u{2014} or, when the next step is not \
             known yet, do one step and end with a new tail hole of the same type named for the \
             next step (`return await hole<{type_}>(\"\u{2026}\", \u{2026})`); the last fill \
             returns. Write only the statements \u{2014} not the hole call, not an arrow, not the \
             script around it.",
            type_ = input.type_
        ),
        "Only this branch of the script is parked \u{2014} every other subagent and the rest of \
         the control flow keep going. So do not drop what you are doing, but do not leave it \
         unfilled either: nothing times out on its behalf."
            .to_string(),
        "If this notification is ever lost, GetWorkflowRun lists the holes this run is still \
         waiting at."
            .to_string(),
    ]);
    truncate_task_notification(&lines.join("\n"))
}

/// `WorkflowBlockedNotificationInput`: the reminder sent while the main agent is idle and the
/// run still owes decisions; it lists every decision still open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatWorkflowBlockedNotificationInput {
    /// `runLabel`
    pub run_label: String,
    /// `runId`
    pub run_id: String,
    /// `ordinal`: which reminder this is (from 1).
    pub ordinal: usize,
    /// `total`: the limit.
    pub total: usize,
    /// `now`: the moment of minting (epoch ms); every waiting time is measured against it.
    pub now: i64,
    /// `questions`
    pub questions: Vec<DynamicWorkflowRunPendingQuestion>,
    /// `holes`: only the holes still waiting.
    pub holes: Vec<DynamicWorkflowRunHole>,
    /// `draftPath?`
    pub draft_path: Option<String>,
}

/// The original's name of [`FormatWorkflowBlockedNotificationInput`].
pub type WorkflowBlockedNotificationInput = FormatWorkflowBlockedNotificationInput;

/// How many decisions of each kind the reminder lists; `count` != `shown` tells the truth about
/// the rest, which GetWorkflowRun lists.
const WORKFLOW_BLOCKED_MAX_LISTED: usize = 8;
/// The bound of a question or context text in the reminder (the original notification has the
/// full text).
const WORKFLOW_BLOCKED_TEXT_MAX_CHARS: usize = 2_000;
const MS_PER_MINUTE: f64 = 60_000.0;

fn bound_blocked_text(value: &str) -> String {
    if utf16::len(value) <= WORKFLOW_BLOCKED_TEXT_MAX_CHARS {
        return value.to_string();
    }
    format!(
        "{}\u{2026}",
        utf16::slice(value, 0, (WORKFLOW_BLOCKED_TEXT_MAX_CHARS - 1) as i64)
    )
}

fn waited_ms(now: i64, since: Option<i64>) -> i64 {
    since.map_or(0, |since| now.saturating_sub(since).max(0))
}

fn count_noun(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// `formatWorkflowBlockedNotification(input)`.
pub fn format_workflow_blocked_notification(
    input: FormatWorkflowBlockedNotificationInput,
) -> String {
    let FormatWorkflowBlockedNotificationInput {
        run_label,
        run_id,
        ordinal,
        total: reminder_total,
        now,
        questions,
        holes,
        draft_path,
    } = input;
    let mut lines = banner_lines();
    lines.extend([
        "<workflow-blocked>".to_string(),
        format!("  <run-id>{}</run-id>", escape_xml(&run_id)),
        format!("  <run>{}</run>", escape_xml(&run_label)),
        format!("  <reminder>{ordinal} of {reminder_total}</reminder>"),
    ]);
    let shown_questions = &questions[..questions.len().min(WORKFLOW_BLOCKED_MAX_LISTED)];
    if !questions.is_empty() {
        lines.push(format!(
            "  <open-questions count=\"{}\" shown=\"{}\">",
            questions.len(),
            shown_questions.len()
        ));
        for question in shown_questions {
            // An anonymous subagent falls back to the structured ref, as the escalation does.
            let subagent = question.actor_name.as_deref().unwrap_or(&question.actor);
            lines.push(format!(
                "    <question id=\"{}\" subagent=\"{}\" waited-ms=\"{}\">",
                escape_xml(&question.qid),
                escape_xml(subagent),
                waited_ms(now, Some(question.asked_at))
            ));
            lines.push(format!(
                "      <text>{}</text>",
                escape_xml(&bound_blocked_text(&question.question))
            ));
            if let Some(context) = question
                .context
                .as_ref()
                .filter(|context| !context.is_empty())
            {
                lines.push(format!(
                    "      <context>{}</context>",
                    escape_xml(&bound_blocked_text(context))
                ));
            }
            lines.push("    </question>".to_string());
        }
        lines.push("  </open-questions>".to_string());
    }
    let shown_holes = &holes[..holes.len().min(WORKFLOW_BLOCKED_MAX_LISTED)];
    if !holes.is_empty() {
        lines.push(format!(
            "  <open-holes count=\"{}\" shown=\"{}\">",
            holes.len(),
            shown_holes.len()
        ));
        for hole in shown_holes {
            let line = hole
                .line
                .map(|line| format!(" line=\"{line}\""))
                .unwrap_or_default();
            lines.push(format!(
                "    <hole id=\"{}\" name=\"{}\" type=\"{}\"{line} waited-ms=\"{}\"/>",
                escape_xml(&hole.site_id),
                escape_xml(&hole.name),
                escape_xml(&hole.type_),
                waited_ms(now, hole.since)
            ));
        }
        lines.push("  </open-holes>".to_string());
    }
    if let Some(draft_path) = draft_path.as_ref() {
        lines.push(format!("  <draft>{}</draft>", escape_xml(draft_path)));
    }
    lines.push("</workflow-blocked>".to_string());
    lines.push(String::new());

    let total = questions.len() + holes.len();
    let oldest = questions
        .iter()
        .map(|question| waited_ms(now, Some(question.asked_at)))
        .chain(holes.iter().map(|hole| waited_ms(now, hole.since)))
        .fold(0, i64::max);
    let minutes = js_round(oldest as f64 / MS_PER_MINUTE).max(1.0) as i64;
    let mut what: Vec<String> = Vec::new();
    if !questions.is_empty() {
        what.push(count_noun(questions.len(), "question"));
    }
    if !holes.is_empty() {
        what.push(count_noun(holes.len(), "hole"));
    }
    let what = what.join(" and ");
    lines.push(if total == 1 {
        format!(
            "Workflow run {run_label} ({run_id}) is still waiting on you: {what} is open, for \
             {minutes} minutes, and you have not acted on it since your last turn ended."
        )
    } else {
        format!(
            "Workflow run {run_label} ({run_id}) is still waiting on you: {what} are open, the \
             oldest for {minutes} minutes, and you have not acted on them since your last turn \
             ended."
        )
    });
    if !questions.is_empty() {
        lines.push(
            "Next step for each question: call ResolveWorkflowQuestion with its id as question_id \
             and your answer."
                .to_string(),
        );
    }
    if !holes.is_empty() {
        let context = match draft_path.as_ref() {
            None => format!("read the run's script with GetWorkflowRun (run_id=\"{run_id}\")"),
            Some(draft_path) => format!("read the draft at {draft_path}"),
        };
        lines.push(format!(
            "Next step for each hole: {context} for the context, write only the statements of the \
             hole's function returning its type, and call FillWorkflowHole with \
             run_id=\"{run_id}\" and its id as hole_id and the body as `script`."
        ));
    }
    if questions.len() > shown_questions.len() || holes.len() > shown_holes.len() {
        lines.push(format!(
            "GetWorkflowRun lists the ones not shown here (run_id=\"{run_id}\")."
        ));
    }
    lines.push(
        "If a decision needs the user, tell the user exactly what you need from them and end your \
         turn; do not guess an answer to make the reminders stop."
            .to_string(),
    );
    lines.push(if ordinal < reminder_total {
        "One more reminder follows if nothing changes.".to_string()
    } else {
        "This is the last reminder: nothing further is sent until the user writes or this run's \
         open decisions change."
            .to_string()
    });
    lines.push(
        "Either way the parked branches keep waiting; nothing times out on their behalf."
            .to_string(),
    );
    truncate_task_notification(&lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The probe prints each text as a JSON string; non-ASCII characters are written as JSON
    /// `\u` escapes here.
    fn pinned(json_text: &str) -> String {
        serde_json::from_str(json_text).expect("pinned text")
    }

    fn stop(provider_stop: Value) -> String {
        let failure: DynamicWorkflowRunError = serde_json::from_value(json!({
            "code": "ProviderStop", "message": "plain <m>", "providerStop": provider_stop,
        }))
        .expect("failure");
        format_workflow_provider_stop_error(&failure, "run-1")
    }

    fn full(kind: &str) -> Value {
        json!({
            "kind": kind, "reason": "why", "providerId": "acme", "providerLabel": "Acme",
            "modelId": "m-1", "providerCode": "E42", "subagent": "s-ref", "subagentName": "Scout",
            "phase": "plan", "rawMessage": "raw <text>",
        })
    }

    // Pinned by `lanes/t8/step9_probe.ts` (lines `stop_*`).
    #[test]
    fn provider_stop_errors_match_the_original() {
        let plain: DynamicWorkflowRunError =
            serde_json::from_value(json!({"code": "X", "message": "plain <m>"})).expect("failure");
        assert_eq!(
            format_workflow_provider_stop_error(&plain, "run-1"),
            "plain <m>"
        );
        let facts_full =
            "provider=acme model=m-1 subagent=s-ref phase=plan code=E42\nraw: raw <text>";
        let facts_bare = "provider=unknown model=unknown subagent=unknown code=why";
        let cases = [
            (
                "auth",
                r#""Sign-in to Acme (acme) expired while subagent Scout (phase \"plan\") was running.\nAsk the user to sign in to Acme again, then call ResumeWorkflowRun with run_id=\"run-1\". Finished steps are kept.""#,
                r#""Sign-in to the provider expired while subagent a subagent was running.\nAsk the user to sign in to the provider again, then call ResumeWorkflowRun with run_id=\"run-1\". Finished steps are kept.""#,
            ),
            (
                "not_configured",
                r#""Provider acme is not configured on this machine, so subagent Scout (phase \"plan\") could not send its request.\nAsk the user to configure the provider or switch this session to another model, then call ResumeWorkflowRun with run_id=\"run-1\".""#,
                r#""Provider the provider is not configured on this machine, so subagent a subagent could not send its request.\nAsk the user to configure the provider or switch this session to another model, then call ResumeWorkflowRun with run_id=\"run-1\".""#,
            ),
            (
                "model_unavailable",
                r#""Model m-1 is not available on Acme (not in the user's plan, or retired).\nAsk the user to switch this session to a model the plan includes, then call ResumeWorkflowRun with run_id=\"run-1\". Subagents follow the session's model.""#,
                r#""Model the current model is not available on the provider (not in the user's plan, or retired).\nAsk the user to switch this session to a model the plan includes, then call ResumeWorkflowRun with run_id=\"run-1\". Subagents follow the session's model.""#,
            ),
            (
                "invalid_request",
                r#""Acme rejected subagent Scout (phase \"plan\")'s request as invalid (code E42).\nSwitching the session to another model usually clears this; then call ResumeWorkflowRun with run_id=\"run-1\". If it stops again with the same code, show the raw message to the user.""#,
                r#""the provider rejected subagent a subagent's request as invalid (code why).\nSwitching the session to another model usually clears this; then call ResumeWorkflowRun with run_id=\"run-1\". If it stops again with the same code, show the raw message to the user.""#,
            ),
            (
                "quota",
                r#""Acme reports the user's quota is exhausted (code E42).\nAsk the user to top up or upgrade the plan, or switch to another provider, then call ResumeWorkflowRun with run_id=\"run-1\".""#,
                r#""the provider reports the user's quota is exhausted (code why).\nAsk the user to top up or upgrade the plan, or switch to another provider, then call ResumeWorkflowRun with run_id=\"run-1\".""#,
            ),
            (
                "other",
                r#""Acme refused subagent Scout (phase \"plan\")'s request with a permanent error (code E42).\nResolve it with the user (the raw message below says what the provider wants), then call ResumeWorkflowRun with run_id=\"run-1\".""#,
                r#""the provider refused subagent a subagent's request with a permanent error (code why).\nResolve it with the user (the raw message below says what the provider wants), then call ResumeWorkflowRun with run_id=\"run-1\".""#,
            ),
        ];
        for (kind, with_all, bare) in cases {
            assert_eq!(
                stop(full(kind)),
                format!("{}\n{facts_full}", pinned(with_all)),
                "{kind}"
            );
            assert_eq!(
                stop(json!({"kind": kind, "reason": "why"})),
                format!("{}\n{facts_bare}", pinned(bare)),
                "{kind}"
            );
        }
        assert_eq!(
            stop(
                json!({"kind": "quota", "reason": "why", "providerId": "acme", "resetAt": 1_767_225_600_123_i64})
            ),
            pinned(
                r#""acme reports the user's usage cap is reached (code why); it resets at 2026-01-01T00:00:00.123Z.\nTell the user; after the reset, call ResumeWorkflowRun with run_id=\"run-1\". Do not rebuild the workflow.\nprovider=acme model=unknown subagent=unknown code=why""#
            )
        );
        assert_eq!(
            stop(
                json!({"kind": "auth", "reason": "why", "providerLabel": "Acme", "subagent": "s-ref"})
            ),
            pinned(
                r#""Sign-in to Acme expired while subagent s-ref was running.\nAsk the user to sign in to Acme again, then call ResumeWorkflowRun with run_id=\"run-1\". Finished steps are kept.\nprovider=unknown model=unknown subagent=s-ref code=why""#
            )
        );
    }

    const BANNER: &str = "[SYSTEM NOTIFICATION - NOT USER INPUT]\nThis is an automated workflow event, NOT a message from the user.\nDo NOT interpret this as user acknowledgement, confirmation, or response to any pending question.\n\n";

    // Pinned by `lanes/t8/step9_probe.ts` (lines `stall_*`, `esc_*`).
    #[test]
    fn stall_and_escalation_notifications_match_the_original() {
        let stall =
            |since_ms: f64, reason: Option<&str>, cap: Option<i64>, label: &str, id: &str| {
                format_workflow_stall_notification(&WorkflowStallNotificationInput {
                    run_label: label.to_string(),
                    run_id: id.to_string(),
                    since_ms,
                    reason: reason.map(str::to_string),
                    cap,
                })
            };
        let tail = "\nIt is still running and needs nothing from you. Tell the user if they are waiting on it; they can stop it from the run card. Do not cancel or rebuild it on your own.";
        assert_eq!(
            stall(29_999.7, None, None, "Run <A>", "r&1"),
            format!(
                "{BANNER}<workflow-stall>\n  <run-id>r&amp;1</run-id>\n  <run>Run &lt;A&gt;</run>\n  <since-ms>29999</since-ms>\n</workflow-stall>\n\nWorkflow run Run <A> (r&1) has not completed a model request in 1 minutes; the provider keeps failing requests and the run is retrying with backoff.{tail}"
            )
        );
        assert_eq!(
            stall(1_530_000.0, Some("429 \"busy\""), Some(3), "Run A", "r1"),
            format!(
                "{BANNER}<workflow-stall>\n  <run-id>r1</run-id>\n  <run>Run A</run>\n  <since-ms>1530000</since-ms>\n  <dominant-reason>429 &quot;busy&quot;</dominant-reason>\n  <cap>3</cap>\n</workflow-stall>\n\nWorkflow run Run A (r1) has not completed a model request in 26 minutes; the provider keeps answering 429 \"busy\" and the run is retrying with backoff (current fan-out 3).{tail}"
            )
        );

        let escalation = |qid: &str, question: &str, context: Option<&str>| {
            format_workflow_escalation_notification(&WorkflowEscalationNotificationInput {
                run_label: "L".to_string(),
                run_id: "r1".to_string(),
                qid: qid.to_string(),
                actor: "Scout".to_string(),
                question: question.to_string(),
                context: context.map(str::to_string),
            })
        };
        let rest = |qid: &str| {
            format!(
                "</workflow-escalation>\n\nSubagent Scout in workflow run L (r1) escalated a blocking question and is parked on that call waiting for your answer.\nNext step: call ResolveWorkflowQuestion with question_id=\"{qid}\" and your answer.\nThe run is still running: only the subagent that asked is parked \u{2014} every other subagent and the script's control flow keep going. So do not drop what you are doing, but do not leave it unanswered either: nothing times out on its behalf.\nIf this notification is ever lost, GetWorkflowRun lists the questions this run still owes an answer to."
            )
        };
        assert_eq!(
            escalation("q'1", "Why <now>?", None),
            format!(
                "{BANNER}<workflow-escalation>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <question-id>q&apos;1</question-id>\n  <subagent>Scout</subagent>\n  <question>Why &lt;now&gt;?</question>\n{}",
                rest("q'1")
            )
        );
        assert_eq!(
            escalation("q1", "Q", Some("ctx & more")),
            format!(
                "{BANNER}<workflow-escalation>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <question-id>q1</question-id>\n  <subagent>Scout</subagent>\n  <question>Q</question>\n  <context>ctx &amp; more</context>\n{}",
                rest("q1")
            )
        );
        assert_eq!(
            escalation("q1", "Q", Some("")),
            format!(
                "{BANNER}<workflow-escalation>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <question-id>q1</question-id>\n  <subagent>Scout</subagent>\n  <question>Q</question>\n{}",
                rest("q1")
            )
        );
    }

    // Pinned by `lanes/t8/step9_probe.ts` (lines `hole_*`).
    #[test]
    fn hole_notifications_match_the_original() {
        let hole = |prompt: Option<&str>,
                    draft: Option<&str>,
                    line: Option<i64>,
                    before: Option<&str>,
                    after: Option<&str>| {
            format_workflow_hole_notification(&WorkflowHoleNotificationInput {
                run_label: "L".to_string(),
                run_id: "r1".to_string(),
                hole_id: "hole#1".to_string(),
                name: "pick".to_string(),
                type_: "Verdict<A>".to_string(),
                prompt: prompt.map(str::to_string),
                draft_path: draft.map(str::to_string),
                line,
                before: before.map(str::to_string),
                after: after.map(str::to_string),
            })
        };
        let head = format!(
            "{BANNER}<workflow-hole>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <hole-id>hole#1</hole-id>\n  <name>pick</name>\n  <type>Verdict&lt;A&gt;</type>\n"
        );
        let tail = "\nThe body is compiled where the hole stands and sees every binding declared before it; it must return a value of type `Verdict<A>` \u{2014} or, when the next step is not known yet, do one step and end with a new tail hole of the same type named for the next step (`return await hole<Verdict<A>>(\"\u{2026}\", \u{2026})`); the last fill returns. Write only the statements \u{2014} not the hole call, not an arrow, not the script around it.\nOnly this branch of the script is parked \u{2014} every other subagent and the rest of the control flow keep going. So do not drop what you are doing, but do not leave it unfilled either: nothing times out on its behalf.\nIf this notification is ever lost, GetWorkflowRun lists the holes this run is still waiting at.";
        let next = |draft: &str| {
            format!(
                "Next step: {draft} for the context, write the statements of the hole's function, and call FillWorkflowHole with run_id=\"r1\" and hole_id=\"hole#1\" and the body as `script`."
            )
        };
        assert_eq!(
            hole(None, None, None, None, None),
            format!(
                "{head}</workflow-hole>\n\nWorkflow run L (r1) reached the hole \"pick\" (hole#1) and is waiting for you to write its body.\n{}{tail}",
                next("Read the run's script with GetWorkflowRun")
            )
        );
        assert_eq!(
            hole(
                Some("do it"),
                Some("/d/x.ts"),
                Some(12),
                Some("a"),
                Some("b")
            ),
            format!(
                "{head}  <prompt>do it</prompt>\n  <draft>/d/x.ts</draft>\n  <line>12</line>\n  <before>a</before>\n  <after>b</after>\n</workflow-hole>\n\nWorkflow run L (r1) reached the hole \"pick\" (hole#1) between phases \"a\" and \"b\" and is waiting for you to write its body.\n{}{tail}",
                next("Read the draft at /d/x.ts (the hole is on line 12)")
            )
        );
        assert_eq!(
            hole(Some(""), Some("/d/x.ts"), None, Some("a"), None),
            format!(
                "{head}  <draft>/d/x.ts</draft>\n  <before>a</before>\n</workflow-hole>\n\nWorkflow run L (r1) reached the hole \"pick\" (hole#1) after phase \"a\" and is waiting for you to write its body.\n{}{tail}",
                next("Read the draft at /d/x.ts")
            )
        );
        assert_eq!(
            hole(None, None, Some(3), None, Some("b")),
            format!(
                "{head}  <line>3</line>\n  <after>b</after>\n</workflow-hole>\n\nWorkflow run L (r1) reached the hole \"pick\" (hole#1) before phase \"b\" and is waiting for you to write its body.\n{}{tail}",
                next("Read the run's script with GetWorkflowRun")
            )
        );
    }

    fn question(i: usize, extra: Value) -> DynamicWorkflowRunPendingQuestion {
        let mut base = json!({"qid": format!("q{i}"), "actor": format!("actor{i}"), "question": format!("Question {i}?"), "askedAt": 1_000_000});
        if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
            base.extend(extra);
        }
        serde_json::from_value(base).expect("question")
    }

    fn hole(i: usize, extra: Value) -> DynamicWorkflowRunHole {
        let mut base = json!({"siteId": format!("hole#{i}"), "ordinal": 1, "name": format!("h{i}"), "type": "T", "state": "waiting"});
        if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
            base.extend(extra);
        }
        serde_json::from_value(base).expect("hole")
    }

    fn blocked(
        ordinal: usize,
        total: usize,
        now: i64,
        questions: Vec<DynamicWorkflowRunPendingQuestion>,
        holes: Vec<DynamicWorkflowRunHole>,
        draft_path: Option<&str>,
    ) -> String {
        format_workflow_blocked_notification(FormatWorkflowBlockedNotificationInput {
            run_label: "L".to_string(),
            run_id: "r1".to_string(),
            ordinal,
            total,
            now,
            questions,
            holes,
            draft_path: draft_path.map(str::to_string),
        })
    }

    const USER_LINE: &str = "If a decision needs the user, tell the user exactly what you need from them and end your turn; do not guess an answer to make the reminders stop.";
    const MORE: &str = "One more reminder follows if nothing changes.\nEither way the parked branches keep waiting; nothing times out on their behalf.";
    const LAST: &str = "This is the last reminder: nothing further is sent until the user writes or this run's open decisions change.\nEither way the parked branches keep waiting; nothing times out on their behalf.";
    const ANSWER: &str = "Next step for each question: call ResolveWorkflowQuestion with its id as question_id and your answer.";

    // Pinned by `lanes/t8/step9_probe.ts` (lines `blocked_*`; the probe's `now` has a fraction
    // of 0.9 ms that `waitedMs` floors away).
    #[test]
    fn blocked_notifications_match_the_original() {
        let now = 1_000_000 + 7 * 60_000;
        assert_eq!(
            blocked(
                1,
                2,
                now,
                vec![question(
                    1,
                    json!({"actorName": "Scout", "context": "c<1>"})
                )],
                vec![],
                None
            ),
            format!(
                "{BANNER}<workflow-blocked>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <reminder>1 of 2</reminder>\n  <open-questions count=\"1\" shown=\"1\">\n    <question id=\"q1\" subagent=\"Scout\" waited-ms=\"420000\">\n      <text>Question 1?</text>\n      <context>c&lt;1&gt;</context>\n    </question>\n  </open-questions>\n</workflow-blocked>\n\nWorkflow run L (r1) is still waiting on you: 1 question is open, for 7 minutes, and you have not acted on it since your last turn ended.\n{ANSWER}\n{USER_LINE}\n{MORE}"
            )
        );
        assert_eq!(
            blocked(
                2,
                2,
                now,
                vec![],
                vec![hole(1, json!({"since": 1_000_000, "line": 9}))],
                Some("/d/x.ts")
            ),
            format!(
                "{BANNER}<workflow-blocked>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <reminder>2 of 2</reminder>\n  <open-holes count=\"1\" shown=\"1\">\n    <hole id=\"hole#1\" name=\"h1\" type=\"T\" line=\"9\" waited-ms=\"420000\"/>\n  </open-holes>\n  <draft>/d/x.ts</draft>\n</workflow-blocked>\n\nWorkflow run L (r1) is still waiting on you: 1 hole is open, for 7 minutes, and you have not acted on it since your last turn ended.\nNext step for each hole: read the draft at /d/x.ts for the context, write only the statements of the hole's function returning its type, and call FillWorkflowHole with run_id=\"r1\" and its id as hole_id and the body as `script`.\n{USER_LINE}\n{LAST}"
            )
        );
        let hole_step = "Next step for each hole: read the run's script with GetWorkflowRun (run_id=\"r1\") for the context, write only the statements of the hole's function returning its type, and call FillWorkflowHole with run_id=\"r1\" and its id as hole_id and the body as `script`.";
        assert_eq!(
            blocked(
                1,
                3,
                5,
                vec![question(1, json!({"askedAt": 10, "context": ""}))],
                vec![hole(1, json!({})), hole(2, json!({"since": 2}))],
                None
            ),
            format!(
                "{BANNER}<workflow-blocked>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <reminder>1 of 3</reminder>\n  <open-questions count=\"1\" shown=\"1\">\n    <question id=\"q1\" subagent=\"actor1\" waited-ms=\"0\">\n      <text>Question 1?</text>\n    </question>\n  </open-questions>\n  <open-holes count=\"2\" shown=\"2\">\n    <hole id=\"hole#1\" name=\"h1\" type=\"T\" waited-ms=\"0\"/>\n    <hole id=\"hole#2\" name=\"h2\" type=\"T\" waited-ms=\"3\"/>\n  </open-holes>\n</workflow-blocked>\n\nWorkflow run L (r1) is still waiting on you: 1 question and 2 holes are open, the oldest for 1 minutes, and you have not acted on them since your last turn ended.\n{ANSWER}\n{hole_step}\n{USER_LINE}\n{MORE}"
            )
        );
        let many_questions: Vec<_> = (0..9)
            .map(|i| question(i, json!({"askedAt": 1_000_000 - i as i64 * 60_000})))
            .collect();
        let many_holes: Vec<_> = (0..9).map(|i| hole(i, json!({}))).collect();
        let mut expected = format!(
            "{BANNER}<workflow-blocked>\n  <run-id>r1</run-id>\n  <run>L</run>\n  <reminder>1 of 2</reminder>\n  <open-questions count=\"9\" shown=\"8\">\n"
        );
        for i in 0..8 {
            expected.push_str(&format!("    <question id=\"q{i}\" subagent=\"actor{i}\" waited-ms=\"{}\">\n      <text>Question {i}?</text>\n    </question>\n", 420_000 + i * 60_000));
        }
        expected.push_str("  </open-questions>\n  <open-holes count=\"9\" shown=\"8\">\n");
        for i in 0..8 {
            expected.push_str(&format!(
                "    <hole id=\"hole#{i}\" name=\"h{i}\" type=\"T\" waited-ms=\"0\"/>\n"
            ));
        }
        expected.push_str(&format!("  </open-holes>\n</workflow-blocked>\n\nWorkflow run L (r1) is still waiting on you: 9 questions and 9 holes are open, the oldest for 15 minutes, and you have not acted on them since your last turn ended.\n{ANSWER}\n{hole_step}\nGetWorkflowRun lists the ones not shown here (run_id=\"r1\").\n{USER_LINE}\n{MORE}"));
        assert_eq!(
            blocked(1, 2, now, many_questions, many_holes, None),
            expected
        );

        let long = "x".repeat(2_500);
        let text = blocked(
            1,
            2,
            now,
            vec![question(1, json!({"question": long, "context": long}))],
            vec![],
            None,
        );
        assert_eq!(utf16::len(&text), 5002);
        let text_line = text
            .split('\n')
            .find(|line| line.contains("<text>"))
            .expect("text line");
        assert_eq!(utf16::len(text_line), 2019);
        assert!(text_line.ends_with("x\u{2026}</text>"));
    }
}

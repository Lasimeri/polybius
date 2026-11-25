//! Golden tests of the JSON Schema emitters against what ZCodium really emits.
//!
//! Every expected value below is the output of the real code, observed with bun:
//!
//! * the `tool_*` cases are the `*InputJsonSchema` exports of
//!   `ZCodium/apps/zcode-cli/packages/contracts/src/tools/*.ts` (`./x js lanes/f05/obs-tools.mjs
//!   lines-input`): `toToolJsonSchema` = zod-to-json-schema 3.25.2 on zod 3.25.76 plus
//!   `normalizeToolJsonSchema`; the schema of each case is the TypeScript definition written with
//!   `zc_schema` in the same combinator order;
//! * the `lib_*` and `native_*` cases are probes (`lanes/f05/obs-combinators.mjs`,
//!   `lanes/f05/obs-native.mjs`): the library with its defaults, the tool path, and zod 4
//!   `z.toJSONSchema`.
//!
//! A case passes when the emitted `Value` serialises to the same text as the observed JSON, so
//! key order is part of the comparison. Descriptions that contain an em dash are written with
//! `\u{2014}` in the schemas and with the token `@EM@` in the expected JSON text, which
//! `assert_golden` turns into the character before parsing (the repository has no literal em
//! dash characters).

use serde_json::Value;
use zc_regex::js_regex::JsRegex;
use zc_schema::json_schema::{
    DateStrategies, DateStrategy, JsonSchemaOptions, NameStrategy, PipeStrategy, RefStrategy,
    Target, normalize_tool_json_schema, to_json_schema, to_json_schema_native, to_tool_json_schema,
};
use zc_schema::schema::{
    Schema, array, boolean, date, discriminated_union, enum_, int, intersection, literal, null,
    number, object, preprocess, record, string, tuple, union, unknown,
};

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Fails with the first difference when the two JSON texts differ (order sensitive).
fn assert_golden(name: &str, actual: &Value, expected: &str) {
    let expected = expected.replace("@EM@", "\u{2014}");
    let parsed: Value = serde_json::from_str(&expected)
        .unwrap_or_else(|error| panic!("{name}: the golden text is not JSON: {error}"));
    let want = serde_json::to_string(&parsed).expect("a Value serialises");
    let got = serde_json::to_string(actual).expect("a Value serialises");
    if want == got {
        return;
    }
    let at = want
        .bytes()
        .zip(got.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let from = at.saturating_sub(60);
    let slice = |text: &str| {
        text.get(from..(at + 100).min(text.len()))
            .unwrap_or("")
            .to_string()
    };
    panic!(
        "{name}: JSON differs at byte {at}\n  expected ...{}\n  actual   ...{}",
        slice(&want),
        slice(&got)
    );
}

/// The `semanticBoolean()` of bash.ts and edit.ts: a preprocess in front of `z.boolean()`.
fn semantic_boolean() -> Schema {
    preprocess(|value| value.clone(), boolean())
}

/// The `semanticNumber(schema)` of bash.ts.
fn semantic_number(schema: Schema) -> Schema {
    preprocess(|value| value.clone(), schema)
}

/// `nonEmptyString` of automation.ts and off-peak.ts.
fn non_empty_string() -> Schema {
    string().trim().min(1)
}

fn empty_strict_object() -> Schema {
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// `{ ...json, required: [...] }`: the spread overrides of task-output.ts and tool-search.ts.
fn with_required(mut json: Value, names: &[&str]) -> Value {
    if let Value::Object(map) = &mut json {
        map.insert("required".to_string(), Value::from(names.to_vec()));
    }
    json
}

macro_rules! tool_case {
    ($name:ident, $schema:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let schema = $schema;
            assert_golden(stringify!($name), &to_tool_json_schema(&schema), $expected);
        }
    };
}

// ---- agent.ts -------------------------------------------------------------------------------

tool_case!(
    tool_agent_input,
    object([
        ("description", string().describe("A short (3-5 word) description of the task")),
        ("prompt", string().describe("The task for the agent to perform")),
        (
            "subagent_type",
            string().optional().describe("The type of specialized agent to use for this task")
        ),
        (
            "run_in_background",
            boolean().optional().describe(
                "Set to true to run this agent in the background. You will be notified when it completes."
            )
        ),
    ]),
    r##"{"type":"object","properties":{"description":{"type":"string","description":"A short (3-5 word) description of the task"},"prompt":{"type":"string","description":"The task for the agent to perform"},"subagent_type":{"type":"string","description":"The type of specialized agent to use for this task"},"run_in_background":{"type":"boolean","description":"Set to true to run this agent in the background. You will be notified when it completes."}},"required":["description","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- amend-workflow.ts ----------------------------------------------------------------------

tool_case!(
    tool_amend_workflow_input,
    object([
        (
            "run_id",
            string().min(1).describe(
                "ID of the run to amend (from a result, a notification, GetWorkflowRun or ListWorkflowRuns)."
            )
        ),
        (
            "script",
            string().min(1).optional().describe(
                "The whole revised script, inline. This OR `path`, never both; omit both to keep the predecessor's script."
            )
        ),
        (
            "path",
            string().min(1).optional().describe(
                "The revised script's file, usually the predecessor's own script file edited in place. This OR `script`, never both."
            )
        ),
        (
            "name",
            string().min(1).optional().describe("Display label for the new run; defaults to the predecessor's.")
        ),
        (
            "max_concurrency",
            number().int().positive().nullable().optional().describe(
                "Omit to keep the predecessor's limit, null to return to the default, a number to set one above or below it (only when the user asks)."
            )
        ),
        (
            "subagent_model",
            string().trim().min(1).nullable().optional().describe(
                "Omit to keep the predecessor's choice, null for the session model, a model id to set one (only when the user asks, never a model under another provider the user did not name \u{2014} ask them first if one would help)."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"ID of the run to amend (from a result, a notification, GetWorkflowRun or ListWorkflowRuns)."},"script":{"type":"string","minLength":1,"description":"The whole revised script, inline. This OR `path`, never both; omit both to keep the predecessor's script."},"path":{"type":"string","minLength":1,"description":"The revised script's file, usually the predecessor's own script file edited in place. This OR `script`, never both."},"name":{"type":"string","minLength":1,"description":"Display label for the new run; defaults to the predecessor's."},"max_concurrency":{"description":"Omit to keep the predecessor's limit, null to return to the default, a number to set one above or below it (only when the user asks).","oneOf":[{"type":"integer","exclusiveMinimum":0},{"type":"null"}]},"subagent_model":{"description":"Omit to keep the predecessor's choice, null for the session model, a model id to set one (only when the user asks, never a model under another provider the user did not name @EM@ ask them first if one would help).","oneOf":[{"type":"string","minLength":1},{"type":"null"}]}},"required":["run_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- apply-patch.ts -------------------------------------------------------------------------

tool_case!(
    tool_apply_patch_input,
    object([(
        "patch_text",
        string().describe("The full structured patch text to apply")
    )])
    .strict(),
    r##"{"type":"object","properties":{"patch_text":{"type":"string","description":"The full structured patch text to apply"}},"required":["patch_text"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- ask-user-question.ts (with withRequiredDefaultedMultiSelect) ---------------------------

fn ask_user_question_option() -> Schema {
    object([
        (
            "label",
            string().describe(
                "The display text for this option that the user will see and select. Should be concise (1-5 words) and clearly describe the choice."
            ),
        ),
        (
            "description",
            string().describe(
                "Explanation of what this option means or what will happen if chosen. Useful for providing context about trade-offs or implications."
            ),
        ),
        (
            "preview",
            string().optional().describe(
                "Optional preview content rendered when this option is focused. Use for mockups, code snippets, or visual comparisons that help users compare options. See the tool description for the expected content format."
            ),
        ),
    ])
    .strict()
    .super_refine(|_value, _ctx| {})
}

fn ask_user_question_question() -> Schema {
    object([
        (
            "question",
            string().describe(
                "The complete question to ask the user. Should be clear, specific, and end with a question mark. Example: \"Which library should we use for date formatting?\" If multiSelect is true, phrase it accordingly, e.g. \"Which features do you want to enable?\"",
            ),
        ),
        (
            "header",
            string().describe(
                "Very short label displayed as a chip/tag (max 12 chars). Examples: \"Auth method\", \"Library\", \"Approach\".",
            ),
        ),
        (
            "options",
            array(ask_user_question_option()).min(2).max(4).describe(
                "The available choices for this question. Must have 2-4 options. Each option should be a distinct, mutually exclusive choice (unless multiSelect is enabled). There should be no 'Other' option, that will be provided automatically.",
            ),
        ),
        (
            "multiSelect",
            boolean().default_(false).describe(
                "Set to true to allow the user to select multiple options instead of just one. Use when choices are not mutually exclusive.",
            ),
        ),
    ])
    .strict()
    .super_refine(|_value, _ctx| {})
}

fn ask_user_question_input() -> Schema {
    let annotation = object([
        (
            "preview",
            string().optional().describe(
                "The preview content of the selected option, if the question used previews.",
            ),
        ),
        (
            "notes",
            string()
                .optional()
                .describe("Free-text notes the user added to their selection."),
        ),
    ])
    .strict();
    let metadata = object([(
        "source",
        string().optional().describe(
            "Optional identifier for the source of this question (e.g., \"remember\" for /remember command). Used for analytics tracking.",
        ),
    )])
    .strict();
    object([
        (
            "questions",
            array(ask_user_question_question())
                .min(1)
                .max(4)
                .describe("Questions to ask the user (1-4 questions)"),
        ),
        (
            "answers",
            record(string(), string())
                .optional()
                .describe("User answers collected by the permission component"),
        ),
        (
            "annotations",
            record(string(), annotation).optional().describe(
                "Optional per-question annotations from the user (e.g., notes on preview selections). Keyed by question text.",
            ),
        ),
        (
            "metadata",
            metadata.optional().describe(
                "Optional metadata for tracking and analytics purposes. Not displayed to user.",
            ),
        ),
    ])
    .strict()
    .super_refine(|_value, _ctx| {})
}

#[test]
fn tool_ask_user_question_input() {
    let mut json = to_tool_json_schema(&ask_user_question_input());
    if let Some(Value::Array(required)) = json.pointer_mut("/properties/questions/items/required")
        && !required.iter().any(|name| name == "multiSelect")
    {
        required.push(Value::from("multiSelect"));
    }
    assert_golden(
        "tool_ask_user_question_input",
        &json,
        r##"{"type":"object","properties":{"questions":{"type":"array","items":{"type":"object","properties":{"question":{"type":"string","description":"The complete question to ask the user. Should be clear, specific, and end with a question mark. Example: \"Which library should we use for date formatting?\" If multiSelect is true, phrase it accordingly, e.g. \"Which features do you want to enable?\""},"header":{"type":"string","description":"Very short label displayed as a chip/tag (max 12 chars). Examples: \"Auth method\", \"Library\", \"Approach\"."},"options":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string","description":"The display text for this option that the user will see and select. Should be concise (1-5 words) and clearly describe the choice."},"description":{"type":"string","description":"Explanation of what this option means or what will happen if chosen. Useful for providing context about trade-offs or implications."},"preview":{"type":"string","description":"Optional preview content rendered when this option is focused. Use for mockups, code snippets, or visual comparisons that help users compare options. See the tool description for the expected content format."}},"required":["label","description"],"additionalProperties":false},"minItems":2,"maxItems":4,"description":"The available choices for this question. Must have 2-4 options. Each option should be a distinct, mutually exclusive choice (unless multiSelect is enabled). There should be no 'Other' option, that will be provided automatically."},"multiSelect":{"type":"boolean","default":false,"description":"Set to true to allow the user to select multiple options instead of just one. Use when choices are not mutually exclusive."}},"required":["question","header","options","multiSelect"],"additionalProperties":false},"minItems":1,"maxItems":4,"description":"Questions to ask the user (1-4 questions)"},"answers":{"type":"object","additionalProperties":{"type":"string"},"description":"User answers collected by the permission component","propertyNames":{"type":"string"}},"annotations":{"type":"object","additionalProperties":{"type":"object","properties":{"preview":{"type":"string","description":"The preview content of the selected option, if the question used previews."},"notes":{"type":"string","description":"Free-text notes the user added to their selection."}},"additionalProperties":false},"description":"Optional per-question annotations from the user (e.g., notes on preview selections). Keyed by question text.","propertyNames":{"type":"string"}},"metadata":{"type":"object","properties":{"source":{"type":"string","description":"Optional identifier for the source of this question (e.g., \"remember\" for /remember command). Used for analytics tracking."}},"additionalProperties":false,"description":"Optional metadata for tracking and analytics purposes. Not displayed to user."}},"required":["questions"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

// ---- automation.ts --------------------------------------------------------------------------

fn cron_interval_unit(description: &str) -> Schema {
    enum_(&["minute", "hourly", "daily", "weekly", "monthly", "yearly"])
        .optional()
        .describe(description)
}

fn cron_interval(description: &str) -> Schema {
    number()
        .int()
        .min(1)
        .max(200)
        .optional()
        .describe(description)
}

tool_case!(
    tool_cron_create_input,
    object([
        (
            "cron",
            non_empty_string().optional().describe(
                "Standard 5-field cron expression in the user's local timezone: minute hour day-of-month month day-of-week. Use it only for an absolute named date/time or a recurring schedule; required unless delayMinutes is set. For any relative delay such as 'in 8 minutes'/'8分钟后' or 'in 2 hours'/'2小时后', omit cron and use delayMinutes instead \u{2014} never convert a relative phrase into a fixed clock time or calendar date, because a just-passed one-shot time silently rolls a full year forward. Examples: '*/20 * * * *' means every 20 minutes, '0 * * * *' means hourly, and '0 9 * * 1-5' means weekdays at 09:00. Do not convert to UTC."
            )
        ),
        (
            "delayMinutes",
            number().int().positive().max(525_600).nullable().optional().describe(
                "For any relative delay from now \u{2014} 'in 3 minutes' (3), '8分钟后' (8), 'in 2 hours' (120), 'later'/'稍后' \u{2014} set the exact positive delay in whole minutes and omit cron. The host calculates the future local schedule from its real current clock, so never compute an absolute time or cron yourself. For an absolute named date/time or a recurring schedule, omit it (or set null) and provide cron."
            )
        ),
        (
            "prompt",
            non_empty_string().describe(
                "Complete prompt to send at every scheduled fire. Include all instructions needed when the automation runs. Describe the final work directly; do not ask it to create or schedule another automation or call CronCreate."
            )
        ),
        (
            "title",
            non_empty_string().describe(
                "Concise automation title that preserves the user's natural-language schedule phrase verbatim. For example, for '每20分钟提醒我喝水', use '每20分钟喝水提醒', not '喝水提醒'."
            )
        ),
        (
            "recurring",
            boolean().optional().describe(
                "true (default) repeats until paused or deleted. false creates a finite automation; without maxRuns it runs once."
            )
        ),
        (
            "maxRuns",
            number().int().positive().optional().describe(
                "Maximum successful scheduled dispatch count. Use only with recurring=false; omit for a one-shot automation (defaults to 1)."
            )
        ),
        (
            "intervalUnit",
            cron_interval_unit(
                "Custom recurring interval unit for every N minutes/hours/days/weeks/months/years. Pair with interval (1-200) for every N-unit request, even if cron can express N; submit a legal compatible cron whose time/day slots are used by the scheduleRule. Omit both for ordinary calendar cron schedules."
            )
        ),
        (
            "interval",
            cron_interval(
                "Integer interval from 1 to 200 paired with intervalUnit. The host carries the real interval via scheduleRule; the compatible cron is only a legal display expression. Must be set together with intervalUnit."
            )
        ),
    ])
    .strict()
    .refine(|_| true, "cron is required when delayMinutes is not set")
    .refine(|_| true, "a relative delay must omit cron")
    .refine(|_| true, "a relative delay cannot use recurring=true")
    .refine(|_| true, "a relative delay runs once and cannot use maxRuns")
    .refine(|_| true, "intervalUnit cannot combine with a relative delayMinutes")
    .refine(|_| true, "intervalUnit and interval must be set together")
    .refine(|_| true, "intervalUnit requires recurring=true")
    .refine(|_| true, "intervalUnit cannot combine with maxRuns"),
    r##"{"type":"object","properties":{"cron":{"type":"string","minLength":1,"description":"Standard 5-field cron expression in the user's local timezone: minute hour day-of-month month day-of-week. Use it only for an absolute named date/time or a recurring schedule; required unless delayMinutes is set. For any relative delay such as 'in 8 minutes'/'8分钟后' or 'in 2 hours'/'2小时后', omit cron and use delayMinutes instead @EM@ never convert a relative phrase into a fixed clock time or calendar date, because a just-passed one-shot time silently rolls a full year forward. Examples: '*/20 * * * *' means every 20 minutes, '0 * * * *' means hourly, and '0 9 * * 1-5' means weekdays at 09:00. Do not convert to UTC."},"delayMinutes":{"description":"For any relative delay from now @EM@ 'in 3 minutes' (3), '8分钟后' (8), 'in 2 hours' (120), 'later'/'稍后' @EM@ set the exact positive delay in whole minutes and omit cron. The host calculates the future local schedule from its real current clock, so never compute an absolute time or cron yourself. For an absolute named date/time or a recurring schedule, omit it (or set null) and provide cron.","oneOf":[{"type":"integer","exclusiveMinimum":0,"maximum":525600},{"type":"null"}]},"prompt":{"type":"string","minLength":1,"description":"Complete prompt to send at every scheduled fire. Include all instructions needed when the automation runs. Describe the final work directly; do not ask it to create or schedule another automation or call CronCreate."},"title":{"type":"string","minLength":1,"description":"Concise automation title that preserves the user's natural-language schedule phrase verbatim. For example, for '每20分钟提醒我喝水', use '每20分钟喝水提醒', not '喝水提醒'."},"recurring":{"type":"boolean","description":"true (default) repeats until paused or deleted. false creates a finite automation; without maxRuns it runs once."},"maxRuns":{"type":"integer","exclusiveMinimum":0,"description":"Maximum successful scheduled dispatch count. Use only with recurring=false; omit for a one-shot automation (defaults to 1)."},"intervalUnit":{"type":"string","enum":["minute","hourly","daily","weekly","monthly","yearly"],"description":"Custom recurring interval unit for every N minutes/hours/days/weeks/months/years. Pair with interval (1-200) for every N-unit request, even if cron can express N; submit a legal compatible cron whose time/day slots are used by the scheduleRule. Omit both for ordinary calendar cron schedules."},"interval":{"type":"integer","minimum":1,"maximum":200,"description":"Integer interval from 1 to 200 paired with intervalUnit. The host carries the real interval via scheduleRule; the compatible cron is only a legal display expression. Must be set together with intervalUnit."}},"required":["prompt","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_cron_delete_input,
    object([(
        "id",
        non_empty_string().describe("Automation id returned by CronCreate or CronList")
    )])
    .strict(),
    r##"{"type":"object","properties":{"id":{"type":"string","minLength":1,"description":"Automation id returned by CronCreate or CronList"}},"required":["id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_cron_list_input,
    empty_strict_object(),
    r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_cron_update_input,
    object([
        ("id", non_empty_string().describe("Automation id returned by CronCreate or CronList")),
        (
            "cron",
            non_empty_string().optional().describe(
                "Replacement standard 5-field cron expression in the user's local timezone. Omit to preserve the existing schedule. Do not convert to UTC."
            )
        ),
        (
            "prompt",
            non_empty_string().optional().describe(
                "Replacement prompt for future scheduled fires. Omit to preserve the existing prompt."
            )
        ),
        (
            "title",
            non_empty_string().describe(
                "Required synchronized automation title describing the task after this update. Keep the user's natural-language schedule phrase consistent with cron (for example, changing every 5 minutes to every 6 minutes must also change the title), and update the title when the prompt meaning changes."
            )
        ),
        (
            "recurring",
            boolean().optional().describe(
                "Replacement recurrence mode. true repeats indefinitely and clears any old finite maxRuns limit; false is finite. Do not combine true with a numeric maxRuns."
            )
        ),
        (
            "maxRuns",
            number().int().positive().nullable().optional().describe(
                "Replacement maximum successful scheduled dispatch count for recurring=false. null clears the existing limit and is valid only when recurring=true is included in the same update; when recurring=true is supplied without maxRuns, the service clears the old limit automatically."
            )
        ),
        (
            "intervalUnit",
            cron_interval_unit(
                "Switch this automation to a long recurring interval whose step exceeds a cron field ceiling (hourly N>24, daily N>31, etc.). Pair with interval and submit a legal compatible cron (omit cron to keep the existing schedule's minute)."
            )
        ),
        (
            "interval",
            cron_interval(
                "Positive integer interval paired with intervalUnit. Must be set together with intervalUnit."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"id":{"type":"string","minLength":1,"description":"Automation id returned by CronCreate or CronList"},"cron":{"type":"string","minLength":1,"description":"Replacement standard 5-field cron expression in the user's local timezone. Omit to preserve the existing schedule. Do not convert to UTC."},"prompt":{"type":"string","minLength":1,"description":"Replacement prompt for future scheduled fires. Omit to preserve the existing prompt."},"title":{"type":"string","minLength":1,"description":"Required synchronized automation title describing the task after this update. Keep the user's natural-language schedule phrase consistent with cron (for example, changing every 5 minutes to every 6 minutes must also change the title), and update the title when the prompt meaning changes."},"recurring":{"type":"boolean","description":"Replacement recurrence mode. true repeats indefinitely and clears any old finite maxRuns limit; false is finite. Do not combine true with a numeric maxRuns."},"maxRuns":{"description":"Replacement maximum successful scheduled dispatch count for recurring=false. null clears the existing limit and is valid only when recurring=true is included in the same update; when recurring=true is supplied without maxRuns, the service clears the old limit automatically.","oneOf":[{"type":"integer","exclusiveMinimum":0},{"type":"null"}]},"intervalUnit":{"type":"string","enum":["minute","hourly","daily","weekly","monthly","yearly"],"description":"Switch this automation to a long recurring interval whose step exceeds a cron field ceiling (hourly N>24, daily N>31, etc.). Pair with interval and submit a legal compatible cron (omit cron to keep the existing schedule's minute)."},"interval":{"type":"integer","minimum":1,"maximum":200,"description":"Positive integer interval paired with intervalUnit. Must be set together with intervalUnit."}},"required":["id","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- bash.ts --------------------------------------------------------------------------------

tool_case!(
    tool_bash_input,
    object([
        ("command", string().describe("The command to execute")),
        (
            "timeout",
            semantic_number(number())
                .optional()
                .describe("Optional timeout in milliseconds (max 600000)")
        ),
        (
            "description",
            string().optional().describe(
                "Clear, concise description of what this command does in active voice. Never use words like \"complex\" or \"risk\" in the description - just describe what it does.\n\nFor simple commands (git, npm, standard CLI tools), keep it brief (5-10 words):\n- ls → \"List files in current directory\"\n- git status → \"Show working tree status\"\n- npm install → \"Install package dependencies\"\n\nFor commands that are harder to parse at a glance (piped commands, obscure flags, etc.), add enough context to clarify what it does:\n- find . -name \"*.tmp\" -exec rm {} \\; → \"Find and delete all .tmp files recursively\"\n- git reset --hard origin/main → \"Discard all local changes and match remote main\"\n- curl -s url | jq '.data[]' → \"Fetch JSON from URL and extract data array elements\""
            )
        ),
        (
            "run_in_background",
            semantic_boolean()
                .optional()
                .describe("Set to true to run this command in the background.")
        ),
        (
            "dangerouslyDisableSandbox",
            semantic_boolean().optional().describe(
                "Set this to true to dangerously override sandbox mode and run commands without sandboxing."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"command":{"type":"string","description":"The command to execute"},"timeout":{"type":"number","description":"Optional timeout in milliseconds (max 600000)"},"description":{"type":"string","description":"Clear, concise description of what this command does in active voice. Never use words like \"complex\" or \"risk\" in the description - just describe what it does.\n\nFor simple commands (git, npm, standard CLI tools), keep it brief (5-10 words):\n- ls → \"List files in current directory\"\n- git status → \"Show working tree status\"\n- npm install → \"Install package dependencies\"\n\nFor commands that are harder to parse at a glance (piped commands, obscure flags, etc.), add enough context to clarify what it does:\n- find . -name \"*.tmp\" -exec rm {} \\; → \"Find and delete all .tmp files recursively\"\n- git reset --hard origin/main → \"Discard all local changes and match remote main\"\n- curl -s url | jq '.data[]' → \"Fetch JSON from URL and extract data array elements\""},"run_in_background":{"type":"boolean","description":"Set to true to run this command in the background."},"dangerouslyDisableSandbox":{"type":"boolean","description":"Set this to true to dangerously override sandbox mode and run commands without sandboxing."}},"required":["command"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- create-workflow.ts ---------------------------------------------------------------------

tool_case!(
    tool_create_workflow_input,
    object([
        (
            "name",
            string().min(1).optional().describe(
                "Short run label in the user's language. Always pass it for an inline script; defaults to the saved workflow's name."
            )
        ),
        (
            "script",
            string().optional().describe(
                "The whole workflow script, inline. Exactly one of `script`, `saved` and `path`."
            )
        ),
        (
            "saved",
            object([
                (
                    "name",
                    string()
                        .min(1)
                        .max(64)
                        .describe("Name of a saved workflow (see ListSavedWorkflows).")
                ),
                (
                    "args",
                    record(string(), unknown())
                        .optional()
                        .describe("Values for the arguments the saved workflow declares.")
                ),
                ("path", string().min(1).optional()),
                (
                    "scope",
                    enum_(&["project", "global"]).optional().describe(
                        "Which archive to take it from; omit for the normal lookup order."
                    )
                ),
            ])
            .strict()
            .optional()
            .describe(
                "A saved workflow to run, by name. Exactly one of `script`, `saved` and `path`."
            )
        ),
        (
            "path",
            string().min(1).optional().describe(
                "A script file on disk (relative or absolute), usually the file a previous result named. Exactly one of `script`, `saved` and `path`."
            )
        ),
        (
            "args",
            record(string(), unknown())
                .optional()
                .describe("Values for the arguments a `path` file declares. Only with `path`.")
        ),
        (
            "max_concurrency",
            number().int().positive().optional().describe(
                "Subagents working at once, above or below the default. Only when the user asks for more or less parallelism; never as a reaction to provider errors."
            )
        ),
        (
            "subagent_model",
            string().trim().min(1).optional().describe(
                "Model for the subagents (`providerId/modelId` or a model id). Only when the user asks, and never a model under another provider the user did not name \u{2014} ask them first if one would help; you stay on the session model."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"name":{"type":"string","minLength":1,"description":"Short run label in the user's language. Always pass it for an inline script; defaults to the saved workflow's name."},"script":{"type":"string","description":"The whole workflow script, inline. Exactly one of `script`, `saved` and `path`."},"saved":{"type":"object","properties":{"name":{"type":"string","minLength":1,"maxLength":64,"description":"Name of a saved workflow (see ListSavedWorkflows)."},"args":{"type":"object","additionalProperties":{},"description":"Values for the arguments the saved workflow declares.","propertyNames":{"type":"string"}},"path":{"type":"string","minLength":1},"scope":{"type":"string","enum":["project","global"],"description":"Which archive to take it from; omit for the normal lookup order."}},"required":["name"],"additionalProperties":false,"description":"A saved workflow to run, by name. Exactly one of `script`, `saved` and `path`."},"path":{"type":"string","minLength":1,"description":"A script file on disk (relative or absolute), usually the file a previous result named. Exactly one of `script`, `saved` and `path`."},"args":{"type":"object","additionalProperties":{},"description":"Values for the arguments a `path` file declares. Only with `path`.","propertyNames":{"type":"string"}},"max_concurrency":{"type":"integer","exclusiveMinimum":0,"description":"Subagents working at once, above or below the default. Only when the user asks for more or less parallelism; never as a reaction to provider errors."},"subagent_model":{"type":"string","minLength":1,"description":"Model for the subagents (`providerId/modelId` or a model id). Only when the user asks, and never a model under another provider the user did not name @EM@ ask them first if one would help; you stay on the session model."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- deferred-tool-call.ts (zodToJsonSchema with the library defaults) ----------------------

#[test]
fn lib_deferred_tool_call_input() {
    let schema = object([
        ("name", string().min(1)),
        ("input", record(string(), unknown())),
    ])
    .strict();
    assert_golden(
        "lib_deferred_tool_call_input",
        &to_json_schema(&schema, &JsonSchemaOptions::default()),
        r##"{"type":"object","properties":{"name":{"type":"string","minLength":1},"input":{"type":"object","additionalProperties":{}}},"required":["name","input"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

// ---- edit.ts --------------------------------------------------------------------------------

tool_case!(
    tool_edit_input,
    object([
        (
            "file_path",
            string().describe("The absolute path to the file to modify")
        ),
        ("old_string", string().describe("The text to replace")),
        (
            "new_string",
            string().describe("The text to replace it with (must be different from old_string)")
        ),
        (
            "replace_all",
            semantic_boolean()
                .optional()
                .default_(false)
                .describe("Replace all occurrences of old_string (default false)")
        ),
    ]),
    r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to modify"},"old_string":{"type":"string","description":"The text to replace"},"new_string":{"type":"string","description":"The text to replace it with (must be different from old_string)"},"replace_all":{"type":"boolean","default":false,"description":"Replace all occurrences of old_string (default false)"}},"required":["file_path","old_string","new_string"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- escalate.ts ----------------------------------------------------------------------------

tool_case!(
    tool_escalate_input,
    object([
        (
            "question",
            string().min(1).describe(
                "The single focused question that unblocks you. One question per call, answerable in a sentence."
            )
        ),
        (
            "context",
            string().optional().describe(
                "What you already tried and where exactly you are stuck \u{2014} the evidence the answerer needs."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"question":{"type":"string","minLength":1,"description":"The single focused question that unblocks you. One question per call, answerable in a sentence."},"context":{"type":"string","description":"What you already tried and where exactly you are stuck @EM@ the evidence the answerer needs."}},"required":["question"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- eval-workflow-snippet.ts ---------------------------------------------------------------

tool_case!(
    tool_eval_workflow_snippet_input,
    object([
        (
            "code",
            string()
                .min(1)
                .optional()
                .describe("The snippet, inline. This OR `path`, never both.")
        ),
        (
            "path",
            string()
                .min(1)
                .optional()
                .describe("A file holding the snippet, read whole. This OR `code`, never both.")
        ),
        (
            "timeoutMs",
            number().int().min(1_000).max(600_000).optional().describe(
                "Wall clock for the whole snippet, in ms. Default 60000, at most 600000."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"code":{"type":"string","minLength":1,"description":"The snippet, inline. This OR `path`, never both."},"path":{"type":"string","minLength":1,"description":"A file holding the snippet, read whole. This OR `code`, never both."},"timeoutMs":{"type":"integer","minimum":1000,"maximum":600000,"description":"Wall clock for the whole snippet, in ms. Default 60000, at most 600000."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- fill-workflow-hole.ts ------------------------------------------------------------------

tool_case!(
    tool_fill_workflow_hole_input,
    object([
        (
            "run_id",
            string().min(1).describe(
                "ID of the run that is waiting at the hole (from the hole notification)."
            )
        ),
        (
            "hole_id",
            string().min(1).describe(
                "The hole's site id from the notification or from GetWorkflowRun's holes, e.g. `hole#21b40fca`."
            )
        ),
        (
            "script",
            string().min(1).optional().describe(
                "The body: only the statements of the hole's function, inline. This OR `path`, never both. It is compiled where the hole stands and sees every binding declared before it; it must return the hole's type."
            )
        ),
        (
            "path",
            string().min(1).optional().describe(
                "A file holding those statements \u{2014} usually the fill file named by a rejected attempt, edited in place. This OR `script`, never both."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"ID of the run that is waiting at the hole (from the hole notification)."},"hole_id":{"type":"string","minLength":1,"description":"The hole's site id from the notification or from GetWorkflowRun's holes, e.g. `hole#21b40fca`."},"script":{"type":"string","minLength":1,"description":"The body: only the statements of the hole's function, inline. This OR `path`, never both. It is compiled where the hole stands and sees every binding declared before it; it must return the hole's type."},"path":{"type":"string","minLength":1,"description":"A file holding those statements @EM@ usually the fill file named by a rejected attempt, edited in place. This OR `script`, never both."}},"required":["run_id","hole_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- get-workflow-run.ts, glob.ts -----------------------------------------------------------

tool_case!(
    tool_get_workflow_run_input,
    object([(
        "run_id",
        string().min(1).describe(
            "The workflow run ID to inspect (as returned by CreateWorkflow or ListWorkflowRuns)"
        )
    )])
    .strict(),
    r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"The workflow run ID to inspect (as returned by CreateWorkflow or ListWorkflowRuns)"}},"required":["run_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_glob_input,
    object([
        ("pattern", string().describe("The glob pattern to match files against")),
        (
            "path",
            string().optional().describe(
                "The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided."
            )
        ),
    ]),
    r##"{"type":"object","properties":{"pattern":{"type":"string","description":"The glob pattern to match files against"},"path":{"type":"string","description":"The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- grep.ts --------------------------------------------------------------------------------

tool_case!(
    tool_grep_input,
    object([
        (
            "pattern",
            string().describe("The regular expression pattern to search for in file contents")
        ),
        (
            "path",
            string().optional().describe(
                "File or directory to search in (rg PATH). Defaults to current working directory."
            )
        ),
        (
            "glob",
            string().optional().describe(
                "Glob pattern to filter files (e.g. \"*.js\", \"*.{ts,tsx}\") - maps to rg --glob"
            )
        ),
        (
            "output_mode",
            enum_(&["content", "files_with_matches", "count"]).optional().describe(
                "Output mode: \"content\" shows matching lines (supports -A/-B/-C context, -n line numbers, head_limit), \"files_with_matches\" shows file paths (supports head_limit), \"count\" shows match counts (supports head_limit). Defaults to \"files_with_matches\"."
            )
        ),
        (
            "-B",
            number().optional().describe(
                "Number of lines to show before each match (rg -B). Requires output_mode: \"content\", ignored otherwise."
            )
        ),
        (
            "-A",
            number().optional().describe(
                "Number of lines to show after each match (rg -A). Requires output_mode: \"content\", ignored otherwise."
            )
        ),
        ("-C", number().optional().describe("Alias for context.")),
        (
            "context",
            number().optional().describe(
                "Number of lines to show before and after each match (rg -C). Requires output_mode: \"content\", ignored otherwise."
            )
        ),
        (
            "-n",
            boolean().optional().describe(
                "Show line numbers in output (rg -n). Requires output_mode: \"content\", ignored otherwise. Defaults to true."
            )
        ),
        ("-i", boolean().optional().describe("Case insensitive search (rg -i)")),
        (
            "-o",
            boolean().optional().describe(
                "Print only the matched (non-empty) parts of each matching line, one match per output line (rg -o / --only-matching). Requires output_mode: \"content\", ignored otherwise. Defaults to false."
            )
        ),
        (
            "type",
            string().optional().describe(
                "File type to search (rg --type). Common types: js, py, rust, go, java, etc. More efficient than include for standard file types."
            )
        ),
        (
            "head_limit",
            number().optional().describe(
                "Limit output to first N lines/entries, equivalent to \"| head -N\". Works across all output modes: content (limits output lines), files_with_matches (limits file paths), count (limits count entries). Defaults to 250 when unspecified. Pass 0 for unlimited (use sparingly \u{2014} large result sets waste context)."
            )
        ),
        (
            "offset",
            number().optional().describe(
                "Skip first N lines/entries before applying head_limit, equivalent to \"| tail -n +N | head -N\". Works across all output modes. Defaults to 0."
            )
        ),
        (
            "multiline",
            boolean().optional().describe(
                "Enable multiline mode where . matches newlines and patterns can span lines (rg -U --multiline-dotall). Default: false."
            )
        ),
    ]),
    r##"{"type":"object","properties":{"pattern":{"type":"string","description":"The regular expression pattern to search for in file contents"},"path":{"type":"string","description":"File or directory to search in (rg PATH). Defaults to current working directory."},"glob":{"type":"string","description":"Glob pattern to filter files (e.g. \"*.js\", \"*.{ts,tsx}\") - maps to rg --glob"},"output_mode":{"type":"string","enum":["content","files_with_matches","count"],"description":"Output mode: \"content\" shows matching lines (supports -A/-B/-C context, -n line numbers, head_limit), \"files_with_matches\" shows file paths (supports head_limit), \"count\" shows match counts (supports head_limit). Defaults to \"files_with_matches\"."},"-B":{"type":"number","description":"Number of lines to show before each match (rg -B). Requires output_mode: \"content\", ignored otherwise."},"-A":{"type":"number","description":"Number of lines to show after each match (rg -A). Requires output_mode: \"content\", ignored otherwise."},"-C":{"type":"number","description":"Alias for context."},"context":{"type":"number","description":"Number of lines to show before and after each match (rg -C). Requires output_mode: \"content\", ignored otherwise."},"-n":{"type":"boolean","description":"Show line numbers in output (rg -n). Requires output_mode: \"content\", ignored otherwise. Defaults to true."},"-i":{"type":"boolean","description":"Case insensitive search (rg -i)"},"-o":{"type":"boolean","description":"Print only the matched (non-empty) parts of each matching line, one match per output line (rg -o / --only-matching). Requires output_mode: \"content\", ignored otherwise. Defaults to false."},"type":{"type":"string","description":"File type to search (rg --type). Common types: js, py, rust, go, java, etc. More efficient than include for standard file types."},"head_limit":{"type":"number","description":"Limit output to first N lines/entries, equivalent to \"| head -N\". Works across all output modes: content (limits output lines), files_with_matches (limits file paths), count (limits count entries). Defaults to 250 when unspecified. Pass 0 for unlimited (use sparingly @EM@ large result sets waste context)."},"offset":{"type":"number","description":"Skip first N lines/entries before applying head_limit, equivalent to \"| tail -n +N | head -N\". Works across all output modes. Defaults to 0."},"multiline":{"type":"boolean","description":"Enable multiline mode where . matches newlines and patterns can span lines (rg -U --multiline-dotall). Default: false."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- the empty-object tools -----------------------------------------------------------------

const EMPTY_TOOL_INPUT: &str = r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;

tool_case!(
    tool_list_models_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);
tool_case!(
    tool_list_saved_workflows_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);
tool_case!(
    tool_off_peak_list_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);
tool_case!(
    tool_enter_plan_mode_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);
tool_case!(
    tool_goal_read_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);
tool_case!(
    tool_todo_read_input,
    empty_strict_object(),
    EMPTY_TOOL_INPUT
);

// ---- list-workflow-runs.ts ------------------------------------------------------------------

tool_case!(
    tool_list_workflow_runs_input,
    object([
        (
            "limit",
            preprocess(
                |value| value.clone(),
                number().int().min(1).max(50).default_(20)
            )
            .describe(
                "Maximum number of runs to return (1-50, default 20). Most recently updated runs come first."
            )
        ),
        (
            "statuses",
            array(enum_(&["completed", "errored", "pending", "running", "stopped"]))
                .optional()
                .describe(
                    "Optional status filter. Omit to see every run in this project. Pass [\"running\", \"pending\"] to see only what is still in flight."
                )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":50,"default":20,"description":"Maximum number of runs to return (1-50, default 20). Most recently updated runs come first."},"statuses":{"type":"array","items":{"type":"string","enum":["completed","errored","pending","running","stopped"]},"description":"Optional status filter. Omit to see every run in this project. Pass [\"running\", \"pending\"] to see only what is still in flight."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- node-repl.ts ---------------------------------------------------------------------------

tool_case!(
    tool_js_input,
    object([
        ("code", string().describe("JavaScript code to execute in the Node REPL session")),
        (
            "timeout_ms",
            number().int().positive().max(120_000).optional().describe(
                "Per-call timeout in milliseconds. You MUST provide this when the code is expected to run longer than 30000 ms, including all awaited operations. Set it to at least the estimated total runtime plus 15000 ms. If that exceeds the 120000 ms maximum, split the work into multiple calls."
            )
        ),
        (
            "title",
            string().min(1).max(120).describe(
                "Required short user-facing title in the user's language that describes the intended action without implementation terms such as js, JavaScript, or node_repl"
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"code":{"type":"string","description":"JavaScript code to execute in the Node REPL session"},"timeout_ms":{"type":"integer","exclusiveMinimum":0,"maximum":120000,"description":"Per-call timeout in milliseconds. You MUST provide this when the code is expected to run longer than 30000 ms, including all awaited operations. Set it to at least the estimated total runtime plus 15000 ms. If that exceeds the 120000 ms maximum, split the work into multiple calls."},"title":{"type":"string","minLength":1,"maxLength":120,"description":"Required short user-facing title in the user's language that describes the intended action without implementation terms such as js, JavaScript, or node_repl"}},"required":["code","title"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- off-peak.ts ----------------------------------------------------------------------------

tool_case!(
    tool_off_peak_create_input,
    object([
        (
            "title",
            non_empty_string().describe(
                "Concise idle-time task title describing the deferred work, for example '重构 utils 目录' or 'Fix flaky auth tests'. Keep it short and do not include file paths."
            )
        ),
        (
            "prompt",
            non_empty_string().describe(
                "Instructions for the deferred run, which later continues THIS conversation unattended with the full history available, so it may refer to context already established here. State the expected deliverable explicitly (nobody will answer questions during the run); never ask the run to create, schedule, or configure another idle-time task or automation."
            )
        ),
        (
            "permissionMode",
            enum_(&["build", "edit", "plan", "yolo", "guarded"]).optional().describe(
                "Unattended run permission mode. Omit for the default full-automatic mode (yolo). Set only when the user explicitly asks for confirmation-gated execution: 'build' pauses for approval before changes, 'edit' auto-applies edits, 'plan' is read-only planning, 'guarded' runs like yolo but pauses once for explicitly recognized dangerous shell commands (rm -rf, git reset --hard, force push, rsync --delete, etc.)."
            )
        ),
        (
            "model",
            non_empty_string().optional().describe(
                "Idle-plan model id. Must be one of the idle-time allowed models; omit to use the default (the newest allowed model). Set only when the user names a specific model."
            )
        ),
        (
            "thoughtLevel",
            non_empty_string().optional().describe(
                "Reasoning effort level for the chosen model. Omit to use the default (the highest level). Set only when the user explicitly asks for a lower reasoning effort."
            )
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"title":{"type":"string","minLength":1,"description":"Concise idle-time task title describing the deferred work, for example '重构 utils 目录' or 'Fix flaky auth tests'. Keep it short and do not include file paths."},"prompt":{"type":"string","minLength":1,"description":"Instructions for the deferred run, which later continues THIS conversation unattended with the full history available, so it may refer to context already established here. State the expected deliverable explicitly (nobody will answer questions during the run); never ask the run to create, schedule, or configure another idle-time task or automation."},"permissionMode":{"type":"string","enum":["build","edit","plan","yolo","guarded"],"description":"Unattended run permission mode. Omit for the default full-automatic mode (yolo). Set only when the user explicitly asks for confirmation-gated execution: 'build' pauses for approval before changes, 'edit' auto-applies edits, 'plan' is read-only planning, 'guarded' runs like yolo but pauses once for explicitly recognized dangerous shell commands (rm -rf, git reset --hard, force push, rsync --delete, etc.)."},"model":{"type":"string","minLength":1,"description":"Idle-plan model id. Must be one of the idle-time allowed models; omit to use the default (the newest allowed model). Set only when the user names a specific model."},"thoughtLevel":{"type":"string","minLength":1,"description":"Reasoning effort level for the chosen model. Omit to use the default (the highest level). Set only when the user explicitly asks for a lower reasoning effort."}},"required":["title","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- plan-mode.ts ---------------------------------------------------------------------------

tool_case!(
    tool_exit_plan_mode_input,
    object([
        (
            "plan",
            string()
                .min(1)
                .max(20_000)
                .refine(|_| true, "String must contain at least 1 character(s)")
                .describe("The implementation plan to present to the user for approval.")
        ),
        (
            "allowedPrompts",
            array(
                object([
                    ("tool", enum_(&["Bash"]).describe("The tool this prompt applies to")),
                    (
                        "prompt",
                        string().describe(
                            "Semantic description of the action, e.g. \"run tests\", \"install dependencies\""
                        )
                    ),
                ])
                .strict()
            )
            .optional()
            .describe(
                "Prompt-based permissions needed to implement the plan. These describe categories of actions rather than specific commands."
            )
        ),
    ])
    .catchall(unknown()),
    r##"{"type":"object","properties":{"plan":{"type":"string","minLength":1,"maxLength":20000,"description":"The implementation plan to present to the user for approval."},"allowedPrompts":{"type":"array","items":{"type":"object","properties":{"tool":{"type":"string","enum":["Bash"],"description":"The tool this prompt applies to"},"prompt":{"type":"string","description":"Semantic description of the action, e.g. \"run tests\", \"install dependencies\""}},"required":["tool","prompt"],"additionalProperties":false},"description":"Prompt-based permissions needed to implement the plan. These describe categories of actions rather than specific commands."}},"required":["plan"],"additionalProperties":{},"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- read-session-context.ts ----------------------------------------------------------------

tool_case!(
    tool_read_session_context_input,
    object([
        (
            "sessionId",
            string()
                .regex(
                    JsRegex::new("^(?:current|sess_[A-Za-z0-9._-]+)$", "")
                        .expect("a valid session id pattern")
                )
                .with_message("Session id must be current or use the sess_* format.")
                .optional()
                .default_("current")
                .describe(
                    "For topic strategy omit this field to use the current task. Other strategies require an explicit sess_* target."
                )
        ),
        (
            "query",
            string().min(1).max(4000).describe(
                "Focused natural-language description of the context needed from the target session."
            )
        ),
        (
            "strategy",
            enum_(&["relevant", "handoff", "topic"]).optional().default_("relevant").describe(
                "Use relevant for focused session retrieval, handoff for a continuation summary, or topic for original archived discussion in the current session."
            )
        ),
        (
            "cursor",
            number()
                .int()
                .nonnegative()
                .optional()
                .describe("Topic archive page offset returned by the previous call.")
        ),
        (
            "attachment",
            object([
                (
                    "inputId",
                    string().min(1).max(256).optional().describe(
                        "Snapshot inputId from the topic history file; selects only an admitted input in this task."
                    )
                ),
                ("messageId", string().min(1).max(256)),
                ("index", number().int().nonnegative().optional()),
            ])
            .strict()
            .optional()
            .describe(
                "With topic strategy, download an archived message attachment to a managed local file. Index selects a resource in rich text, starting at zero."
            )
        ),
        (
            "maxTokens",
            number()
                .int()
                .positive()
                .max(12_000)
                .optional()
                .describe("Approximate maximum tokens to return to the model.")
        ),
    ])
    .strict()
    .refine(|_| true, "Non-topic strategies require an explicit session id")
    .refine(|_| true, "Attachments require topic strategy"),
    r##"{"type":"object","properties":{"sessionId":{"type":"string","pattern":"^(?:current|sess_[A-Za-z0-9._-]+)$","default":"current","description":"For topic strategy omit this field to use the current task. Other strategies require an explicit sess_* target."},"query":{"type":"string","minLength":1,"maxLength":4000,"description":"Focused natural-language description of the context needed from the target session."},"strategy":{"type":"string","enum":["relevant","handoff","topic"],"default":"relevant","description":"Use relevant for focused session retrieval, handoff for a continuation summary, or topic for original archived discussion in the current session."},"cursor":{"type":"integer","minimum":0,"description":"Topic archive page offset returned by the previous call."},"attachment":{"type":"object","properties":{"inputId":{"type":"string","minLength":1,"maxLength":256,"description":"Snapshot inputId from the topic history file; selects only an admitted input in this task."},"messageId":{"type":"string","minLength":1,"maxLength":256},"index":{"type":"integer","minimum":0}},"required":["messageId"],"additionalProperties":false,"description":"With topic strategy, download an archived message attachment to a managed local file. Index selects a resource in rich text, starting at zero."},"maxTokens":{"type":"integer","exclusiveMinimum":0,"maximum":12000,"description":"Approximate maximum tokens to return to the model."}},"required":["query"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- read.ts --------------------------------------------------------------------------------

fn read_provider_input_base() -> Schema {
    object([
        ("file_path", string().describe("The absolute path to the file to read")),
        (
            "offset",
            number().int().nonnegative().max(MAX_SAFE).optional().describe(
                "The line number to start reading from. Only provide if the file is too large to read at once"
            )
        ),
        (
            "limit",
            number().int().positive().max(MAX_SAFE).optional().describe(
                "The number of lines to read. Only provide if the file is too large to read at once."
            )
        ),
    ])
}

tool_case!(
    tool_read_input,
    read_provider_input_base(),
    r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to read"},"offset":{"type":"integer","minimum":0,"maximum":9007199254740991,"description":"The line number to start reading from. Only provide if the file is too large to read at once"},"limit":{"type":"integer","exclusiveMinimum":0,"maximum":9007199254740991,"description":"The number of lines to read. Only provide if the file is too large to read at once."}},"required":["file_path"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_read_pdf_input,
    read_provider_input_base().extend([(
        "pages",
        string().optional().describe(
            "Page range for PDF files (e.g., \"1-5\", \"3\", \"10-20\"). Only applicable to PDF files. Maximum 20 pages per request."
        )
    )]),
    r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to read"},"offset":{"type":"integer","minimum":0,"maximum":9007199254740991,"description":"The line number to start reading from. Only provide if the file is too large to read at once"},"limit":{"type":"integer","exclusiveMinimum":0,"maximum":9007199254740991,"description":"The number of lines to read. Only provide if the file is too large to read at once."},"pages":{"type":"string","description":"Page range for PDF files (e.g., \"1-5\", \"3\", \"10-20\"). Only applicable to PDF files. Maximum 20 pages per request."}},"required":["file_path"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- resolve-workflow-question.ts, respond-to-coordinator.ts, resume-workflow-run.ts -------

tool_case!(
    tool_resolve_workflow_question_input,
    object([
        (
            "question_id",
            string().min(1).describe(
                "The question ID from the escalation notification, or from GetWorkflowRun's pending questions (looks like `dwfq-...`)"
            )
        ),
        (
            "answer",
            string().min(1).describe("The answer text, delivered verbatim to the subagent that asked")
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"question_id":{"type":"string","minLength":1,"description":"The question ID from the escalation notification, or from GetWorkflowRun's pending questions (looks like `dwfq-...`)"},"answer":{"type":"string","minLength":1,"description":"The answer text, delivered verbatim to the subagent that asked"}},"required":["question_id","answer"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_respond_to_coordinator_input,
    object([
        (
            "summary",
            string()
                .min(1)
                .max(200)
                .describe("Short summary of the response.")
        ),
        (
            "message",
            string()
                .min(1)
                .max(20_000)
                .describe("Response or progress update for the coordinator.")
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"summary":{"type":"string","minLength":1,"maxLength":200,"description":"Short summary of the response."},"message":{"type":"string","minLength":1,"maxLength":20000,"description":"Response or progress update for the coordinator."}},"required":["summary","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_resume_workflow_run_input,
    object([(
        "run_id",
        string().min(1).describe(
            "The workflow run ID to resume \u{2014} a cancelled run or one that failed with code `Interrupted`, as seen with GetWorkflowRun or ListWorkflowRuns"
        )
    )])
    .strict(),
    r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"The workflow run ID to resume @EM@ a cancelled run or one that failed with code `Interrupted`, as seen with GetWorkflowRun or ListWorkflowRuns"}},"required":["run_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- save-workflow.ts -----------------------------------------------------------------------

tool_case!(
    tool_save_workflow_input,
    object([
        (
            "name",
            string().min(1).max(64).describe(
                "File-safe identifier: letters, digits, dot, dash and underscore."
            )
        ),
        ("description", string().min(1).describe("One line saying what the workflow does.")),
        (
            "whenToUse",
            string().min(1).optional().describe("When this workflow is the right answer.")
        ),
        (
            "args",
            record(
                string(),
                object([
                    (
                        "type",
                        enum_(&["string", "number", "boolean", "json"]).describe(
                            "Value type. \"json\" accepts any JSON value without further checking."
                        )
                    ),
                    (
                        "description",
                        string().optional().describe(
                            "What this argument means, for whoever calls the workflow later."
                        )
                    ),
                    (
                        "required",
                        boolean().optional().describe(
                            "When true the workflow cannot run without this argument."
                        )
                    ),
                    (
                        "default",
                        unknown()
                            .optional()
                            .describe("Value used when the caller omits this argument.")
                    ),
                ])
                .strict()
            )
            .optional()
            .describe("Argument declarations the script reads off `args`.")
        ),
        (
            "script",
            string().optional().describe(
                "The script body, inline, without a metadata block. This OR `script_path`, never both."
            )
        ),
        (
            "script_path",
            string().min(1).optional().describe(
                "A file holding the script body, usually a draft a result named. This OR `script`, never both."
            )
        ),
        (
            "scope",
            enum_(&["project", "global"]).describe(
                "\"project\" when the script depends on this repository; \"global\" when it depends on nothing in it. Required, no default."
            )
        ),
        (
            "run_id",
            string().min(1).optional().describe(
                "Provenance only: the id of the run this workflow was distilled from, when saving a workflow that just ran. Pass it whenever you know it; it does not change what is saved."
            )
        ),
        ("path", string().min(1).optional()),
        ("overwrite", boolean().optional()),
        ("shadowing", enum_(&["hides_global", "hidden_by_project"]).optional()),
    ])
    .strict(),
    r##"{"type":"object","properties":{"name":{"type":"string","minLength":1,"maxLength":64,"description":"File-safe identifier: letters, digits, dot, dash and underscore."},"description":{"type":"string","minLength":1,"description":"One line saying what the workflow does."},"whenToUse":{"type":"string","minLength":1,"description":"When this workflow is the right answer."},"args":{"type":"object","additionalProperties":{"type":"object","properties":{"type":{"type":"string","enum":["string","number","boolean","json"],"description":"Value type. \"json\" accepts any JSON value without further checking."},"description":{"type":"string","description":"What this argument means, for whoever calls the workflow later."},"required":{"type":"boolean","description":"When true the workflow cannot run without this argument."},"default":{"description":"Value used when the caller omits this argument."}},"required":["type"],"additionalProperties":false},"description":"Argument declarations the script reads off `args`.","propertyNames":{"type":"string"}},"script":{"type":"string","description":"The script body, inline, without a metadata block. This OR `script_path`, never both."},"script_path":{"type":"string","minLength":1,"description":"A file holding the script body, usually a draft a result named. This OR `script`, never both."},"scope":{"type":"string","enum":["project","global"],"description":"\"project\" when the script depends on this repository; \"global\" when it depends on nothing in it. Required, no default."},"run_id":{"type":"string","minLength":1,"description":"Provenance only: the id of the run this workflow was distilled from, when saving a workflow that just ran. Pass it whenever you know it; it does not change what is saved."},"path":{"type":"string","minLength":1},"overwrite":{"type":"boolean"},"shadowing":{"type":"string","enum":["hides_global","hidden_by_project"]}},"required":["name","description","scope"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- send-message.ts, skill.ts, submit-result.ts --------------------------------------------

tool_case!(
    tool_send_message_input,
    object([
        (
            "to",
            string()
                .min(1)
                .max(200)
                .describe("Recipient: local agent ID returned by Agent (format agent_<uuid>).")
        ),
        (
            "summary",
            string()
                .min(1)
                .max(200)
                .describe("A 5-10 word summary shown as a preview in the UI.")
        ),
        (
            "message",
            string()
                .min(1)
                .max(20_000)
                .describe("Plain text message content")
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"to":{"type":"string","minLength":1,"maxLength":200,"description":"Recipient: local agent ID returned by Agent (format agent_<uuid>)."},"summary":{"type":"string","minLength":1,"maxLength":200,"description":"A 5-10 word summary shown as a preview in the UI."},"message":{"type":"string","minLength":1,"maxLength":20000,"description":"Plain text message content"}},"required":["to","summary","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_skill_input,
    object([
        (
            "skill",
            string().describe(
                "The name of a skill from the available-skills list. Do not guess names."
            )
        ),
        (
            "args",
            string()
                .optional()
                .describe("Optional arguments for the skill")
        ),
    ]),
    r##"{"type":"object","properties":{"skill":{"type":"string","description":"The name of a skill from the available-skills list. Do not guess names."},"args":{"type":"string","description":"Optional arguments for the skill"}},"required":["skill"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_submit_result_input,
    object([(
        "result",
        unknown().describe(
            "The structured result for this ask, matching the JSON schema given in the ask instructions."
        )
    )])
    .strict(),
    r##"{"type":"object","properties":{"result":{"description":"The structured result for this ask, matching the JSON schema given in the ask instructions."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- task-output.ts (with its `required` override) ------------------------------------------

#[test]
fn tool_task_output_input() {
    let schema = object([
        (
            "task_id",
            string().describe("The task ID to get output from"),
        ),
        (
            "block",
            preprocess(|value| value.clone(), boolean().default_(true))
                .describe("Whether to wait for completion"),
        ),
        (
            "timeout",
            number()
                .min(0)
                .max(600_000)
                .default_(30_000)
                .describe("Max wait time in ms"),
        ),
    ])
    .strict();
    let json = with_required(
        to_tool_json_schema(&schema),
        &["task_id", "block", "timeout"],
    );
    assert_golden(
        "tool_task_output_input",
        &json,
        r##"{"type":"object","properties":{"task_id":{"type":"string","description":"The task ID to get output from"},"block":{"type":"boolean","default":true,"description":"Whether to wait for completion"},"timeout":{"type":"number","minimum":0,"maximum":600000,"default":30000,"description":"Max wait time in ms"}},"required":["task_id","block","timeout"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

// ---- task-stop.ts, todo.ts ------------------------------------------------------------------

tool_case!(
    tool_task_stop_input,
    object([
        (
            "task_id",
            string()
                .optional()
                .describe("The ID of the background task to stop")
        ),
        (
            "shell_id",
            string()
                .optional()
                .describe("Deprecated: use task_id instead")
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"task_id":{"type":"string","description":"The ID of the background task to stop"},"shell_id":{"type":"string","description":"Deprecated: use task_id instead"}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_todo_write_input,
    object([(
        "todos",
        array(object([
            (
                "content",
                string().min(1).describe("Brief description of the task")
            ),
            (
                "status",
                enum_(&["pending", "in_progress", "completed"])
                    .describe("Current status of the task")
            ),
            (
                "priority",
                enum_(&["high", "medium", "low"]).describe("Priority level of the task")
            ),
        ]))
        .describe("The complete updated todo list. At most one item may be in_progress at a time.")
    )])
    .strict(),
    r##"{"type":"object","properties":{"todos":{"type":"array","items":{"type":"object","properties":{"content":{"type":"string","minLength":1,"description":"Brief description of the task"},"status":{"type":"string","enum":["pending","in_progress","completed"],"description":"Current status of the task"},"priority":{"type":"string","enum":["high","medium","low"],"description":"Priority level of the task"}},"required":["content","status","priority"],"additionalProperties":false},"description":"The complete updated todo list. At most one item may be in_progress at a time."}},"required":["todos"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---- tool-search.ts (zodToJsonSchema with the library defaults, `required` overridden) ------

#[test]
fn lib_tool_search_input() {
    let schema = object([
        (
            "query",
            string().describe(
                "Query to find deferred tools. Use \"select:<tool_name>\" for direct selection, or keywords to search.",
            ),
        ),
        (
            "max_results",
            number()
                .optional()
                .default_(5)
                .describe("Maximum number of results to return (default: 5)"),
        ),
    ]);
    let json = with_required(
        to_json_schema(&schema, &JsonSchemaOptions::default()),
        &["query", "max_results"],
    );
    assert_golden(
        "lib_tool_search_input",
        &json,
        r##"{"type":"object","properties":{"query":{"type":"string","description":"Query to find deferred tools. Use \"select:<tool_name>\" for direct selection, or keywords to search."},"max_results":{"type":"number","default":5,"description":"Maximum number of results to return (default: 5)"}},"required":["query","max_results"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

// ---- webfetch.ts, websearch.ts, workflow.ts, write.ts ---------------------------------------

tool_case!(
    tool_webfetch_input,
    object([
        (
            "url",
            string().url().describe("The URL to fetch content from")
        ),
        (
            "prompt",
            string().describe("The prompt to run on the fetched content")
        ),
    ]),
    r##"{"type":"object","properties":{"url":{"type":"string","format":"uri","description":"The URL to fetch content from"},"prompt":{"type":"string","description":"The prompt to run on the fetched content"}},"required":["url","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_websearch_input,
    object([
        ("query", string().min(2).describe("The search query to use")),
        (
            "allowed_domains",
            array(string())
                .optional()
                .describe("Only include search results from these domains")
        ),
        (
            "blocked_domains",
            array(string())
                .optional()
                .describe("Never include search results from these domains")
        ),
    ])
    .strict(),
    r##"{"type":"object","properties":{"query":{"type":"string","minLength":2,"description":"The search query to use"},"allowed_domains":{"type":"array","items":{"type":"string"},"description":"Only include search results from these domains"},"blocked_domains":{"type":"array","items":{"type":"string"},"description":"Never include search results from these domains"}},"required":["query"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_workflow_input,
    object([
        (
            "args",
            unknown().optional().describe(
                "Optional input value exposed to the script as the global `args`, verbatim. Pass arrays/objects as actual JSON values, NOT as a JSON-encoded string \u{2014} a stringified list breaks `args.filter`/`args.map` in the script. Use for parameterized named workflows (e.g. a research question)."
            )
        ),
        (
            "description",
            string().optional().describe(
                "Ignored \u{2014} set the workflow description in the script's `meta` block."
            )
        ),
        (
            "name",
            string().min(1).optional().describe(
                "Name of a predefined workflow (built-in or from .zcode/workflows/). Resolves to a self-contained script."
            )
        ),
        (
            "resumeFromRunId",
            string()
                .regex(JsRegex::new("^wf_[a-z0-9-]{6,}$", "").expect("a valid run id pattern"))
                .optional()
                .describe(
                    "Run ID of a prior Workflow invocation to resume from. Completed agent() calls with unchanged (prompt, opts) return their cached results instantly; only edited or new calls re-run. Same-session only. Stop the prior run first (TaskStop) before resuming."
                )
        ),
        (
            "script",
            string().max(524_288).optional().describe(
                "Self-contained workflow script. Must begin with `export const meta = { name, description, phases }` (pure literal, no computed values) followed by the script body using agent()/parallel()/pipeline()/phase()."
            )
        ),
        (
            "scriptPath",
            string().min(1).optional().describe(
                "Path to a workflow script file on disk. Every Workflow invocation persists its script under the session directory and returns the path in the tool result. To iterate, edit that file with Write/Edit and re-invoke Workflow with the same `scriptPath` instead of re-sending the full script. Takes precedence over `script` and `name`."
            )
        ),
        (
            "title",
            string().optional().describe(
                "Ignored \u{2014} set the workflow title in the script's `meta` block."
            )
        ),
    ])
    .strict()
    .super_refine(|_value, _ctx| {}),
    r##"{"type":"object","properties":{"args":{"description":"Optional input value exposed to the script as the global `args`, verbatim. Pass arrays/objects as actual JSON values, NOT as a JSON-encoded string @EM@ a stringified list breaks `args.filter`/`args.map` in the script. Use for parameterized named workflows (e.g. a research question)."},"description":{"type":"string","description":"Ignored @EM@ set the workflow description in the script's `meta` block."},"name":{"type":"string","minLength":1,"description":"Name of a predefined workflow (built-in or from .zcode/workflows/). Resolves to a self-contained script."},"resumeFromRunId":{"type":"string","pattern":"^wf_[a-z0-9-]{6,}$","description":"Run ID of a prior Workflow invocation to resume from. Completed agent() calls with unchanged (prompt, opts) return their cached results instantly; only edited or new calls re-run. Same-session only. Stop the prior run first (TaskStop) before resuming."},"script":{"type":"string","maxLength":524288,"description":"Self-contained workflow script. Must begin with `export const meta = { name, description, phases }` (pure literal, no computed values) followed by the script body using agent()/parallel()/pipeline()/phase()."},"scriptPath":{"type":"string","minLength":1,"description":"Path to a workflow script file on disk. Every Workflow invocation persists its script under the session directory and returns the path in the tool result. To iterate, edit that file with Write/Edit and re-invoke Workflow with the same `scriptPath` instead of re-sending the full script. Takes precedence over `script` and `name`."},"title":{"type":"string","description":"Ignored @EM@ set the workflow title in the script's `meta` block."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

tool_case!(
    tool_write_input,
    object([
        (
            "file_path",
            string().describe(
                "The absolute path to the file to write (must be absolute, not relative)"
            )
        ),
        (
            "content",
            string().describe("The content to write to the file")
        ),
    ]),
    r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to write (must be absolute, not relative)"},"content":{"type":"string","description":"The content to write to the file"}},"required":["file_path","content"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
);

// ---------------------------------------------------------------------------------------------
// The library and the tool path on a battery of combinators (lanes/f05/obs-combinators.mjs)
// ---------------------------------------------------------------------------------------------

fn lib_options() -> JsonSchemaOptions {
    JsonSchemaOptions::default()
}

fn regex(source: &str) -> JsRegex {
    JsRegex::new(source, "").expect("a valid pattern")
}

fn refined(schema: Schema) -> Schema {
    schema.refine(|_| true, "refined")
}

/// The same schema through `zodToJsonSchema(schema)` and through `toToolJsonSchema(schema)`.
fn check_both(name: &str, schema: &Schema, default_json: &str, tool_json: &str) {
    assert_golden(
        &format!("{name} (library defaults)"),
        &to_json_schema(schema, &lib_options()),
        default_json,
    );
    assert_golden(
        &format!("{name} (tool path)"),
        &to_tool_json_schema(schema),
        tool_json,
    );
}

/// A case whose two outputs differ only in the final `$schema`.
fn check_same(name: &str, schema: &Schema, default_json: &str) {
    let tool_json = default_json.replace(
        "\"$schema\":\"http://json-schema.org/draft-07/schema#\"",
        "\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"",
    );
    check_both(name, schema, default_json, &tool_json);
}

#[test]
fn lib_string_checks() {
    let schema = object([
        ("a", string().min(1).max(5)),
        ("b", string().length(3)),
        ("c", string().email()),
        ("d", string().url()),
        ("e", string().uuid()),
        ("f", string().regex(regex("^a+$"))),
        ("g", string().starts_with("ab")),
        ("h", string().ends_with("x.y")),
        ("i", string().includes("a-b")),
        ("j", string().datetime()),
        ("k", string().trim().to_lower_case()),
        ("l", string().min(2).min(4).max(9).max(7)),
    ])
    .strict();
    check_same(
        "lib_string_checks",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1,"maxLength":5},"b":{"type":"string","minLength":3,"maxLength":3},"c":{"type":"string","format":"email"},"d":{"type":"string","format":"uri"},"e":{"type":"string","format":"uuid"},"f":{"type":"string","pattern":"^a+$"},"g":{"type":"string","pattern":"^ab"},"h":{"type":"string","pattern":"x\\.y$"},"i":{"type":"string","pattern":"a\\-b"},"j":{"type":"string","format":"date-time"},"k":{"type":"string"},"l":{"type":"string","minLength":4,"maxLength":7}},"required":["a","b","c","d","e","f","g","h","i","j","k","l"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_second_format_and_pattern_become_any_of_and_all_of() {
    let schema = object([
        (
            "a",
            string()
                .regex(regex("a"))
                .regex(regex("b"))
                .regex(regex("c")),
        ),
        ("b", string().email().url()),
        (
            "c",
            string().regex(JsRegex::new("^x", "i").expect("a valid pattern")),
        ),
    ])
    .strict();
    check_both(
        "lib_second_format_and_pattern",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","allOf":[{"pattern":"a"},{"pattern":"b"},{"pattern":"c"}]},"b":{"type":"string","anyOf":[{"format":"email"},{"format":"uri"}]},"c":{"type":"string","pattern":"^x"}},"required":["a","b","c"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"string","allOf":[{"pattern":"a"},{"pattern":"b"},{"pattern":"c"}]},"b":{"type":"string","oneOf":[{"format":"email"},{"format":"uri"}]},"c":{"type":"string","pattern":"^x"}},"required":["a","b","c"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_number_checks() {
    let schema = object([
        ("a", number().int()),
        ("b", number().gt(1).lt(5)),
        ("c", number().gte(1).lte(5)),
        ("d", number().multiple_of(3)),
        ("e", number().positive()),
        ("f", number().negative()),
        ("g", number().nonnegative()),
        ("h", number().finite()),
        ("i", number().int().min(1).max(10)),
        ("j", number().min(1).min(3).max(9).max(8)),
    ])
    .strict();
    check_same(
        "lib_number_checks",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"number","exclusiveMinimum":1,"exclusiveMaximum":5},"c":{"type":"number","minimum":1,"maximum":5},"d":{"type":"number","multipleOf":3},"e":{"type":"number","exclusiveMinimum":0},"f":{"type":"number","exclusiveMaximum":0},"g":{"type":"number","minimum":0},"h":{"type":"number"},"i":{"type":"integer","minimum":1,"maximum":10},"j":{"type":"number","minimum":3,"maximum":8}},"required":["a","b","c","d","e","f","g","h","i","j"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_primitive_literal_and_enum_unions() {
    let schema = object([
        ("a", union(vec![string(), number()])),
        ("b", union(vec![string(), null()])),
        ("c", union(vec![literal("a"), literal("b")])),
        ("d", union(vec![literal("a"), literal(1)])),
        ("e", union(vec![enum_(&["a", "b"]), enum_(&["b", "c"])])),
        ("f", union(vec![string().min(1), number()])),
        (
            "g",
            union(vec![object([("x", string())]).strict(), string()]),
        ),
        ("h", union(vec![string(), string()])),
        ("i", union(vec![boolean(), literal(true)])),
    ])
    .strict();
    check_both(
        "lib_primitive_literal_and_enum_unions",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":["string","number"]},"b":{"type":["string","null"]},"c":{"type":"string","enum":["a","b"]},"d":{"type":["string","number"],"enum":["a",1]},"e":{"type":"string","enum":["a","b","c"]},"f":{"anyOf":[{"type":"string","minLength":1},{"type":"number"}]},"g":{"anyOf":[{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false},{"type":"string"}]},"h":{"type":"string"},"i":{"anyOf":[{"type":"boolean"},{"type":"boolean","const":true}]}},"required":["a","b","c","d","e","f","g","h","i"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":["string","number"]},"b":{"type":["string","null"]},"c":{"type":"string","enum":["a","b"]},"d":{"type":["string","number"],"enum":["a",1]},"e":{"type":"string","enum":["a","b","c"]},"f":{"oneOf":[{"type":"string","minLength":1},{"type":"number"}]},"g":{"oneOf":[{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false},{"type":"string"}]},"h":{"type":"string"},"i":{"oneOf":[{"type":"boolean"},{"type":"boolean","const":true}]}},"required":["a","b","c","d","e","f","g","h","i"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_nullables() {
    let schema = object([
        ("a", string().nullable()),
        ("b", string().min(1).nullable()),
        ("c", object([("x", number())]).strict().nullable()),
        ("d", number().nullable().optional()),
        ("e", null()),
        ("f", boolean().nullable()),
        ("g", array(string()).nullable()),
    ])
    .strict();
    check_both(
        "lib_nullables",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":["string","null"]},"b":{"anyOf":[{"type":"string","minLength":1},{"type":"null"}]},"c":{"anyOf":[{"type":"object","properties":{"x":{"type":"number"}},"required":["x"],"additionalProperties":false},{"type":"null"}]},"d":{"type":["number","null"]},"e":{"type":"null"},"f":{"type":["boolean","null"]},"g":{"anyOf":[{"type":"array","items":{"type":"string"}},{"type":"null"}]}},"required":["a","b","c","e","f","g"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":["string","null"]},"b":{"oneOf":[{"type":"string","minLength":1},{"type":"null"}]},"c":{"oneOf":[{"type":"object","properties":{"x":{"type":"number"}},"required":["x"],"additionalProperties":false},{"type":"null"}]},"d":{"type":["number","null"]},"e":{"type":"null"},"f":{"type":["boolean","null"]},"g":{"oneOf":[{"type":"array","items":{"type":"string"}},{"type":"null"}]}},"required":["a","b","c","e","f","g"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_optional_outside_a_property_is_any_of_not_any() {
    check_both(
        "lib_optional_forms",
        &string().optional(),
        r##"{"anyOf":[{"not":{}},{"type":"string"}],"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"oneOf":[{"not":{}},{"type":"string"}],"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
    check_both(
        "lib_optional_in_array",
        &array(string().optional()),
        r##"{"type":"array","items":{"anyOf":[{"not":{}},{"type":"string"}]},"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"array","items":{"oneOf":[{"not":{}},{"type":"string"}]},"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_defaults_catch_and_readonly() {
    let schema = object([
        ("a", string().default_("x")),
        ("b", number().default_(3)),
        ("c", boolean().default_(false)),
        ("d", string().catch_("x")),
        ("e", array(string()).default_(serde_json::json!([]))),
        (
            "f",
            object([("x", string())])
                .strict()
                .default_(serde_json::json!({"x": "a"}))
                .readonly(),
        ),
        ("g", string().optional().default_("y")),
        ("h", enum_(&["a", "b"]).default_("a")),
    ])
    .strict();
    check_same(
        "lib_defaults_catch_and_readonly",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","default":"x"},"b":{"type":"number","default":3},"c":{"type":"boolean","default":false},"d":{"type":"string"},"e":{"type":"array","items":{"type":"string"},"default":[]},"f":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false,"default":{"x":"a"}},"g":{"type":"string","default":"y"},"h":{"type":"string","enum":["a","b"],"default":"a"}},"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_arrays_and_tuples() {
    let schema = object([
        ("a", array(string()).min(1).max(3)),
        ("b", array(number()).length(2)),
        ("c", array(zc_schema::schema::any())),
        ("d", array(unknown())),
        ("e", array(string()).nonempty()),
        ("f", tuple(vec![string(), number()])),
        ("g", array(array(string().min(1)))),
        ("h", array(string()).min(1).max(3).describe("many")),
    ])
    .strict();
    check_both(
        "lib_arrays_and_tuples",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":3},"b":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},"c":{"type":"array"},"d":{"type":"array","items":{}},"e":{"type":"array","items":{"type":"string"},"minItems":1},"f":{"type":"array","minItems":2,"maxItems":2,"items":[{"type":"string"},{"type":"number"}]},"g":{"type":"array","items":{"type":"array","items":{"type":"string","minLength":1}}},"h":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":3,"description":"many"}},"required":["a","b","c","d","e","f","g","h"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":3},"b":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},"c":{"type":"array","items":{}},"d":{"type":"array","items":{}},"e":{"type":"array","items":{"type":"string"},"minItems":1},"f":{"type":"array","minItems":2,"maxItems":2,"items":[{"type":"string"},{"type":"number"}]},"g":{"type":"array","items":{"type":"array","items":{"type":"string","minLength":1}}},"h":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":3,"description":"many"}},"required":["a","b","c","d","e","f","g","h"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_records() {
    let schema = object([
        ("a", record(string(), string())),
        ("b", record(string(), number())),
        ("c", record(enum_(&["a", "b"]), number())),
        ("d", record(string().min(2), number())),
        ("e", record(string(), unknown())),
        ("f", record(string(), object([("x", string())]).strict())),
    ])
    .strict();
    check_both(
        "lib_records",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"object","additionalProperties":{"type":"string"}},"b":{"type":"object","additionalProperties":{"type":"number"}},"c":{"type":"object","additionalProperties":{"type":"number"},"propertyNames":{"enum":["a","b"]}},"d":{"type":"object","additionalProperties":{"type":"number"},"propertyNames":{"minLength":2}},"e":{"type":"object","additionalProperties":{}},"f":{"type":"object","additionalProperties":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false}}},"required":["a","b","c","d","e","f"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"object","additionalProperties":{"type":"string"},"propertyNames":{"type":"string"}},"b":{"type":"object","additionalProperties":{"type":"number"},"propertyNames":{"type":"string"}},"c":{"type":"object","additionalProperties":{"type":"number"},"propertyNames":{"enum":["a","b"]}},"d":{"type":"object","additionalProperties":{"type":"number"},"propertyNames":{"minLength":2}},"e":{"type":"object","additionalProperties":{},"propertyNames":{"type":"string"}},"f":{"type":"object","additionalProperties":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false},"propertyNames":{"type":"string"}}},"required":["a","b","c","d","e","f"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_literals_including_the_null_quirk() {
    let schema = object([
        ("a", literal("x")),
        ("b", literal(3)),
        ("c", literal(true)),
        ("d", literal(Value::Null)),
        ("e", literal(1.5)),
    ])
    .strict();
    check_both(
        "lib_literals",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","const":"x"},"b":{"type":"number","const":3},"c":{"type":"boolean","const":true},"d":{"type":"object"},"e":{"type":"number","const":1.5}},"required":["a","b","c","d","e"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"string","const":"x"},"b":{"type":"number","const":3},"c":{"type":"boolean","const":true},"d":{"type":"object","properties":{}},"e":{"type":"number","const":1.5}},"required":["a","b","c","d","e"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
    check_both(
        "lib_top_literal_null",
        &literal(Value::Null),
        r##"{"type":"object","$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{},"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_intersections_drop_the_closed_additional_properties() {
    let schema = object([
        (
            "a",
            intersection(
                object([("a", string())]).strict(),
                object([("b", number())]).strict(),
            ),
        ),
        (
            "b",
            object([("a", string())]).and(object([("b", number())])),
        ),
        (
            "c",
            object([("a", string())])
                .strict()
                .and(object([("b", number())]).strict())
                .and(object([("c", boolean())]).strict()),
        ),
    ])
    .strict();
    check_same(
        "lib_intersections",
        &schema,
        r##"{"type":"object","properties":{"a":{"allOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"]}]},"b":{"allOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"]}]},"c":{"allOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"]},{"type":"object","properties":{"c":{"type":"boolean"}},"required":["c"]}]}},"required":["a","b","c"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_discriminated_union_is_any_of_then_one_of() {
    let schema = object([(
        "a",
        discriminated_union(
            "kind",
            vec![
                object([("kind", literal("one")), ("x", string())]).strict(),
                object([("kind", literal("two")), ("y", number().optional())]).strict(),
            ],
        ),
    )])
    .strict();
    check_both(
        "lib_discriminated_union",
        &schema,
        r##"{"type":"object","properties":{"a":{"anyOf":[{"type":"object","properties":{"kind":{"type":"string","const":"one"},"x":{"type":"string"}},"required":["kind","x"],"additionalProperties":false},{"type":"object","properties":{"kind":{"type":"string","const":"two"},"y":{"type":"number"}},"required":["kind"],"additionalProperties":false}]}},"required":["a"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"oneOf":[{"type":"object","properties":{"kind":{"type":"string","const":"one"},"x":{"type":"string"}},"required":["kind","x"],"additionalProperties":false},{"type":"object","properties":{"kind":{"type":"string","const":"two"},"y":{"type":"number"}},"required":["kind"],"additionalProperties":false}]}},"required":["a"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_dates() {
    let schema = object([("a", date()), ("b", date().optional())]).strict();
    check_same(
        "lib_dates",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","format":"date-time"},"b":{"type":"string","format":"date-time"}},"required":["a"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_effects_pass_through_to_the_input_schema() {
    let schema = object([
        ("a", refined(string())),
        ("b", string().transform(|value| value.clone())),
        ("c", preprocess(|value| value.clone(), int())),
        ("d", string().super_refine(|_value, _ctx| {}).describe("sr")),
        ("e", refined(string().describe("inner"))),
        ("f", refined(string()).optional()),
        ("g", preprocess(|value| value.clone(), string()).optional()),
    ])
    .strict();
    check_same(
        "lib_effects",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string"},"b":{"type":"string"},"c":{"type":"integer"},"d":{"type":"string","description":"sr"},"e":{"type":"string","description":"inner"},"f":{"type":"string"},"g":{"type":"string"}},"required":["a","b","c","d","e"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_descriptions_follow_the_zod3_copy_rules() {
    let schema = object([
        ("a", string().describe("a").optional()),
        ("b", string().optional().describe("b")),
        ("c", string().describe("c").nullable()),
        ("d", string().describe("d").default_("x")),
        ("e", array(string().describe("item")).describe("list")),
        (
            "f",
            object([("x", string().describe("x"))])
                .strict()
                .describe("obj"),
        ),
        ("g", string().describe("inner").optional().describe("outer")),
        ("h", number().int().min(0).describe("n").nullable()),
        ("i", string().describe("g").readonly()),
        ("j", enum_(&["a", "b"]).describe("e").optional()),
        ("k", union(vec![string(), number()]).describe("u")),
        ("l", string().describe("t").transform(|value| value.clone())),
    ])
    .strict();
    check_both(
        "lib_descriptions",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","description":"a"},"b":{"type":"string","description":"b"},"c":{"type":["string","null"],"description":"c"},"d":{"type":"string","description":"d","default":"x"},"e":{"type":"array","items":{"type":"string","description":"item"},"description":"list"},"f":{"type":"object","properties":{"x":{"type":"string","description":"x"}},"required":["x"],"additionalProperties":false,"description":"obj"},"g":{"type":"string","description":"outer"},"h":{"anyOf":[{"type":"integer","minimum":0,"description":"n"},{"type":"null"}],"description":"n"},"i":{"type":"string","description":"g"},"j":{"type":"string","enum":["a","b"],"description":"e"},"k":{"type":["string","number"],"description":"u"},"l":{"type":"string","description":"t"}},"required":["c","e","f","h","i","k","l"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"string","description":"a"},"b":{"type":"string","description":"b"},"c":{"type":["string","null"],"description":"c"},"d":{"type":"string","description":"d","default":"x"},"e":{"type":"array","items":{"type":"string","description":"item"},"description":"list"},"f":{"type":"object","properties":{"x":{"type":"string","description":"x"}},"required":["x"],"additionalProperties":false,"description":"obj"},"g":{"type":"string","description":"outer"},"h":{"description":"n","oneOf":[{"type":"integer","minimum":0,"description":"n"},{"type":"null"}]},"i":{"type":"string","description":"g"},"j":{"type":"string","enum":["a","b"],"description":"e"},"k":{"type":["string","number"],"description":"u"},"l":{"type":"string","description":"t"}},"required":["c","e","f","h","i","k","l"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_top_level_description_comes_after_additional_properties() {
    let schema = object([("a", string())]).strict().describe("top");
    check_same(
        "lib_top_describe",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"],"additionalProperties":false,"description":"top","$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_any_unknown_never() {
    let schema = object([
        ("a", zc_schema::schema::any()),
        ("b", unknown()),
        ("c", zc_schema::schema::never()),
        ("d", zc_schema::schema::any().optional()),
    ])
    .strict();
    check_same(
        "lib_any_unknown_never",
        &schema,
        r##"{"type":"object","properties":{"a":{},"b":{},"c":{"not":{}},"d":{}},"required":["c"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_object_unknown_keys_and_partial() {
    let schema = object([
        ("c", object(Vec::<(&str, Schema)>::new()).catchall(string())),
        ("d", object([("x", string())]).strip()),
        ("e", object(Vec::<(&str, Schema)>::new())),
        ("f", object([("x", string())]).strict().partial()),
    ])
    .strict();
    check_same(
        "lib_loose_objects",
        &schema,
        r##"{"type":"object","properties":{"c":{"type":"object","properties":{},"additionalProperties":{"type":"string"}},"d":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false},"e":{"type":"object","properties":{},"additionalProperties":false},"f":{"type":"object","properties":{"x":{"type":"string"}},"additionalProperties":false}},"required":["c","d","e","f"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

/// `.passthrough()` emits `additionalProperties: true`, `.catchall(z.unknown())` emits `{}`; a later
/// `strict`, `strip` or `catchall` replaces the passthrough, `extend`, `partial`, `pick` and `omit`
/// keep it, `merge` takes it from its argument. Observed with `./x js lanes/o6/passthrough_probe.mjs`
/// (lane o6; this was f05's request 1).
#[test]
fn lib_passthrough_differs_from_a_catchall_of_unknown() {
    let empty = || object(Vec::<(&str, Schema)>::new());
    let xy = || object([("x", string()), ("y", number())]).passthrough();
    check_same(
        "lib_passthrough",
        &object([("x", string())]).passthrough(),
        r##"{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":true,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_catchall_unknown",
        &object([("x", string())]).catchall(unknown()),
        r##"{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":{},"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_passthrough_nested",
        &object([
            ("a", object([("y", number())]).passthrough()),
            ("b", empty().catchall(unknown())),
        ])
        .strict(),
        r##"{"type":"object","properties":{"a":{"type":"object","properties":{"y":{"type":"number"}},"required":["y"],"additionalProperties":true},"b":{"type":"object","properties":{},"additionalProperties":{}}},"required":["a","b"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_passthrough_then_strict",
        &object([("x", string())]).passthrough().strict(),
        r##"{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_passthrough_then_strip",
        &object([("x", string())]).passthrough().strip(),
        r##"{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_passthrough_then_catchall",
        &object([("x", string())]).passthrough().catchall(number()),
        r##"{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":{"type":"number"},"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_passthrough_extend_partial",
        &object([("x", string())])
            .passthrough()
            .extend([("y", number())])
            .partial(),
        r##"{"type":"object","properties":{"x":{"type":"string"},"y":{"type":"number"}},"additionalProperties":true,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_merge_into_passthrough",
        &object([("x", string())])
            .strict()
            .merge(&object([("y", number())]).passthrough()),
        r##"{"type":"object","properties":{"x":{"type":"string"},"y":{"type":"number"}},"required":["x","y"],"additionalProperties":true,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_pick_omit_passthrough",
        &object([("a", xy().pick(&["x"])), ("b", xy().omit(&["x"]))]).strict(),
        r##"{"type":"object","properties":{"a":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":true},"b":{"type":"object","properties":{"y":{"type":"number"}},"required":["y"],"additionalProperties":true}},"required":["a","b"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_object_operations() {
    let xy = || object([("x", string()), ("y", number())]).strict();
    let schema = object([
        ("a", xy().pick(&["x"])),
        ("b", xy().omit(&["x"])),
        (
            "c",
            object([("x", string())]).strict().extend([("y", number())]),
        ),
        (
            "d",
            object([("x", string())])
                .strict()
                .merge(&object([("y", number())]).strict()),
        ),
    ])
    .strict();
    check_same(
        "lib_object_operations",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"object","properties":{"x":{"type":"string"}},"required":["x"],"additionalProperties":false},"b":{"type":"object","properties":{"y":{"type":"number"}},"required":["y"],"additionalProperties":false},"c":{"type":"object","properties":{"x":{"type":"string"},"y":{"type":"number"}},"required":["x","y"],"additionalProperties":false},"d":{"type":"object","properties":{"x":{"type":"string"},"y":{"type":"number"}},"required":["x","y"],"additionalProperties":false}},"required":["a","b","c","d"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_a_shared_schema_is_a_ref_with_root_and_inline_on_the_tool_path() {
    let shared = string().min(1);
    let schema = object([
        ("a", shared.clone()),
        ("b", shared.clone()),
        ("c", array(shared.clone())),
    ])
    .strict();
    check_both(
        "lib_shared_instance",
        &schema,
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1},"b":{"$ref":"#/properties/a"},"c":{"type":"array","items":{"$ref":"#/properties/a"}}},"required":["a","b","c"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1},"b":{"type":"string","minLength":1},"c":{"type":"array","items":{"type":"string","minLength":1}}},"required":["a","b","c"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
}

#[test]
fn lib_top_level_shapes() {
    check_same(
        "lib_empty_object",
        &empty_strict_object(),
        r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_both(
        "lib_top_union",
        &union(vec![
            object([("a", string())]).strict(),
            object([("b", number())]).strict(),
        ]),
        r##"{"anyOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"],"additionalProperties":false},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"],"additionalProperties":false}],"$schema":"http://json-schema.org/draft-07/schema#"}"##,
        r##"{"oneOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"],"additionalProperties":false},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"],"additionalProperties":false}],"$schema":"https://json-schema.org/draft/2020-12/schema"}"##,
    );
    check_same(
        "lib_top_array",
        &array(string()),
        r##"{"type":"array","items":{"type":"string"},"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_top_string",
        &string().min(1),
        r##"{"type":"string","minLength":1,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    check_same(
        "lib_top_enum",
        &enum_(&["a", "b"]),
        r##"{"type":"string","enum":["a","b"],"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

#[test]
fn lib_properties_follow_javascript_key_order() {
    let schema = object([
        ("z", string()),
        ("a", string().optional()),
        ("-x", number()),
        ("10", boolean()),
        ("2", boolean().optional()),
    ])
    .strict();
    check_same(
        "lib_key_order",
        &schema,
        r##"{"type":"object","properties":{"2":{"type":"boolean"},"10":{"type":"boolean"},"z":{"type":"string"},"a":{"type":"string"},"-x":{"type":"number"}},"required":["10","z","-x"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
}

// ---- options of the library that other ports may use ----------------------------------------

#[test]
fn lib_options_name_title_and_targets() {
    let schema = object([("a", string().nullable()), ("b", date())]).strict();
    let named = JsonSchemaOptions {
        name: Some("Thing".to_string()),
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        serde_json::to_string(&to_json_schema(&schema, &named)).expect("serialises"),
        r##"{"$ref":"#/definitions/Thing","definitions":{"Thing":{"type":"object","properties":{"a":{"type":["string","null"]},"b":{"type":"string","format":"date-time"}},"required":["a","b"],"additionalProperties":false}},"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let titled = JsonSchemaOptions {
        name: Some("Thing".to_string()),
        name_strategy: NameStrategy::Title,
        ..JsonSchemaOptions::default()
    };
    let json = to_json_schema(&schema, &titled);
    assert_eq!(json["title"], "Thing");
    let open_api = JsonSchemaOptions {
        target: Target::OpenApi3,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        serde_json::to_string(&to_json_schema(&schema, &open_api)).expect("serialises"),
        r##"{"type":"object","properties":{"a":{"type":"string","nullable":true},"b":{"type":"string","format":"date-time"}},"required":["a","b"],"additionalProperties":false}"##
    );
    let dates = JsonSchemaOptions {
        date_strategy: DateStrategies::Many(vec![DateStrategy::FormatDate, DateStrategy::Integer]),
        pipe_strategy: PipeStrategy::Input,
        ref_strategy: RefStrategy::Seen,
        ..JsonSchemaOptions::default()
    };
    let json = to_json_schema(&object([("b", date())]).strict(), &dates);
    assert_eq!(
        serde_json::to_string(&json["properties"]["b"]).expect("serialises"),
        r##"{"anyOf":[{"type":"string","format":"date"},{"type":"integer","format":"unix-time"}]}"##
    );
}

/// The recursive tree of `lanes/f05/obs-options.mjs` (`const tree = z.object({ value, children:
/// z.array(z.lazy(() => tree)) })`): one shared node, so the lazy resolves to the schema that
/// contains it.
fn tree() -> Schema {
    static TREE: std::sync::OnceLock<Schema> = std::sync::OnceLock::new();
    TREE.get_or_init(|| {
        object([
            ("value", string()),
            ("children", array(zc_schema::schema::lazy(tree))),
        ])
        .strict()
    })
    .clone()
}

fn json_text(json: &Value) -> String {
    serde_json::to_string(json).expect("a Value serialises")
}

#[test]
fn lib_options_refs_lazy_pipeline_patterns() {
    let with = |ref_strategy: RefStrategy| JsonSchemaOptions {
        ref_strategy,
        ..JsonSchemaOptions::default()
    };
    let shared = string().min(1);
    assert_eq!(
        json_text(&to_json_schema(
            &object([("a", shared.clone()), ("b", array(shared.clone()))]).strict(),
            &with(RefStrategy::Relative)
        )),
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1},"b":{"type":"array","items":{"$ref":"2/a"}}},"required":["a","b"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let pair = object([("a", shared.clone()), ("b", shared.clone())]).strict();
    assert_eq!(
        json_text(&to_json_schema(&pair, &with(RefStrategy::Seen))),
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1},"b":{}},"required":["a","b"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    assert_eq!(
        json_text(&to_json_schema(&pair, &with(RefStrategy::None))),
        r##"{"type":"object","properties":{"a":{"type":"string","minLength":1},"b":{"type":"string","minLength":1}},"required":["a","b"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    assert_eq!(
        json_text(&to_json_schema(&tree(), &with(RefStrategy::Root))),
        r##"{"type":"object","properties":{"value":{"type":"string"},"children":{"type":"array","items":{"$ref":"#"}}},"required":["value","children"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    assert_eq!(
        json_text(&to_json_schema(&tree(), &with(RefStrategy::None))),
        r##"{"type":"object","properties":{"value":{"type":"string"},"children":{"type":"array","items":{}}},"required":["value","children"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );

    let piped = object([("a", string().pipe(string().min(1)))]).strict();
    assert_eq!(
        json_text(&to_json_schema(&piped, &lib_options())),
        r##"{"type":"object","properties":{"a":{"allOf":[{"type":"string"},{"type":"string","minLength":1}]}},"required":["a"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let strict_unions = JsonSchemaOptions {
        strict_unions: true,
        ..JsonSchemaOptions::default()
    };
    let with_empty = object([("a", union(vec![empty_strict_object(), string().min(1)]))]).strict();
    assert_eq!(
        json_text(&to_json_schema(&with_empty, &strict_unions)),
        r##"{"type":"object","properties":{"a":{"anyOf":[{"type":"object","properties":{},"additionalProperties":false},{"type":"string","minLength":1}]}},"required":["a"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let draft_2019 = JsonSchemaOptions {
        target: Target::JsonSchema2019_09,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        json_text(&to_json_schema(
            &intersection(
                object([("a", string())]).strict(),
                object([("b", number())]).strict()
            ),
            &draft_2019
        )),
        r##"{"allOf":[{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]},{"type":"object","properties":{"b":{"type":"number"}},"required":["b"]}],"unevaluatedProperties":false,"$schema":"https://json-schema.org/draft/2019-09/schema#"}"##
    );

    let idn = JsonSchemaOptions {
        email_strategy: zc_schema::json_schema::EmailStrategy::FormatIdnEmail,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        json_text(&to_json_schema(&string().email(), &idn)),
        r##"{"type":"string","format":"idn-email","$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let email_pattern = JsonSchemaOptions {
        email_strategy: zc_schema::json_schema::EmailStrategy::PatternZod,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        json_text(&to_json_schema(&string().email(), &email_pattern)),
        r##"{"type":"string","pattern":"^(?!\\.)(?!.*\\.\\.)([a-zA-Z0-9_'+\\-\\.]*)[a-zA-Z0-9_+-]@([a-zA-Z0-9][a-zA-Z0-9\\-]*\\.)+[a-zA-Z]{2,}$","$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let texts = string().starts_with("a/b").includes("w");
    assert_eq!(
        json_text(&to_json_schema(&texts, &lib_options())),
        r##"{"type":"string","allOf":[{"pattern":"^a\\/b"},{"pattern":"\\w"}],"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let preserve = JsonSchemaOptions {
        pattern_strategy: zc_schema::json_schema::PatternStrategy::Preserve,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        json_text(&to_json_schema(&texts, &preserve)),
        r##"{"type":"string","allOf":[{"pattern":"^a\\/b"},{"pattern":"w"}],"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
    let markdown = JsonSchemaOptions {
        markdown_description: true,
        ..JsonSchemaOptions::default()
    };
    assert_eq!(
        json_text(&to_json_schema(
            &object([("a", string().describe("hi"))]).strict(),
            &markdown
        )),
        r##"{"type":"object","properties":{"a":{"type":"string","description":"hi","markdownDescription":"hi"}},"required":["a"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
    );
}

#[test]
fn lib_tuple_rest_literal_sets_and_other_targets() {
    assert_golden(
        "lib_tuple_rest",
        &to_json_schema(
            &zc_schema::schema::tuple_with_rest(vec![string(), int()], boolean()),
            &lib_options(),
        ),
        r##"{"type":"array","minItems":2,"items":[{"type":"string"},{"type":"integer"}],"additionalItems":{"type":"boolean"},"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    // `z.literal(["a", 2, "a"])` of zod 4 is what zod 3 writes as a union of single literals.
    assert_golden(
        "lib_literal_set",
        &to_json_schema(
            &zc_schema::schema::literal_of(vec![
                Value::from("a"),
                Value::from(2),
                Value::from("a"),
            ]),
            &lib_options(),
        ),
        r##"{"type":["string","number"],"enum":["a",2],"$schema":"http://json-schema.org/draft-07/schema#"}"##,
    );
    let open_api = JsonSchemaOptions {
        target: Target::OpenApi3,
        ..JsonSchemaOptions::default()
    };
    assert_golden(
        "lib_open_api_record_over_an_enum",
        &to_json_schema(&record(enum_(&["a", "b"]), number()), &open_api),
        r##"{"type":"object","required":["a","b"],"properties":{"a":{"type":"number"},"b":{"$ref":"#/properties/a"}},"additionalProperties":false}"##,
    );
    assert_golden(
        "lib_open_api_literal_nullable_and_union",
        &to_json_schema(
            &object([
                ("a", literal("x")),
                ("b", string().nullable()),
                ("c", union(vec![string(), number()])),
            ])
            .strict(),
            &open_api,
        ),
        r##"{"type":"object","properties":{"a":{"type":"string","enum":["x"]},"b":{"type":"string","nullable":true},"c":{"anyOf":[{"type":"string"},{"type":"number"}]}},"required":["a","b","c"],"additionalProperties":false}"##,
    );
    assert_golden(
        "lib_open_api_numbers",
        &to_json_schema(&number().gt(1).lte(5), &open_api),
        r##"{"type":"number","exclusiveMinimum":true,"minimum":1,"maximum":5}"##,
    );
    let draft_2019 = JsonSchemaOptions {
        target: Target::JsonSchema2019_09,
        ..JsonSchemaOptions::default()
    };
    assert_golden(
        "lib_2019_09_numbers",
        &to_json_schema(&number().gt(1).lte(5), &draft_2019),
        r##"{"type":"number","exclusiveMinimum":true,"minimum":1,"maximum":5,"$schema":"https://json-schema.org/draft/2019-09/schema#"}"##,
    );
}

/// `z.json()` exists only in zod 4 (there is no zod 3 reference output); the emitter must at
/// least terminate on its recursion.
#[test]
fn lib_the_recursive_json_schema_terminates() {
    let json = to_tool_json_schema(&zc_schema::schema::json());
    let options = json["oneOf"].as_array().expect("a union of the JSON types");
    assert_eq!(options.len(), 6);
    assert_eq!(options[4]["type"], "array");
}

#[test]
fn normalize_is_idempotent_on_an_emitted_tool_schema() {
    let schema = object([
        ("a", union(vec![string().min(1), number()])),
        ("b", record(string(), unknown())),
    ])
    .strict();
    let mut once = to_tool_json_schema(&schema);
    let before = serde_json::to_string(&once).expect("serialises");
    normalize_tool_json_schema(&mut once);
    assert_eq!(
        serde_json::to_string(&once).expect("serialises"),
        before.replace(
            ",\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"",
            "",
        )
    );
}

// ---------------------------------------------------------------------------------------------
// zod 4 z.toJSONSchema (lanes/f05/obs-native.mjs)
// ---------------------------------------------------------------------------------------------

fn native(name: &str, schema: &Schema, expected: &str) {
    assert_golden(name, &to_json_schema_native(schema), expected);
}

#[test]
fn native_channel_reply_result_schema() {
    let delivery = object([
        (
            "status",
            enum_(&["sent", "failed", "unknown", "invalidated"]),
        ),
        ("deliveryId", string()),
        ("providerMessageId", string().optional()),
        ("error", string().optional()),
    ])
    .strict();
    let candidate = object([
        ("ref", string().max(200)),
        ("name", string().max(200)),
        ("label", string().max(250)),
        ("kind", enum_(&["user", "bot", "unknown"])),
    ])
    .strict();
    let unresolved = object([
        ("name", string().max(200)),
        (
            "reason",
            enum_(&["ambiguous", "not_found", "unavailable", "selection_expired"]),
        ),
        ("candidates", array(candidate).max(10)),
        ("truncated", boolean()),
    ])
    .strict();
    let clarification = object([
        ("status", literal("needs_clarification")),
        ("unresolved", array(unresolved).min(1).max(50)),
    ])
    .strict();
    native(
        "native_channel_reply_result_schema",
        &union(vec![delivery, clarification]),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","anyOf":[{"type":"object","properties":{"status":{"type":"string","enum":["sent","failed","unknown","invalidated"]},"deliveryId":{"type":"string"},"providerMessageId":{"type":"string"},"error":{"type":"string"}},"required":["status","deliveryId"],"additionalProperties":false},{"type":"object","properties":{"status":{"type":"string","const":"needs_clarification"},"unresolved":{"minItems":1,"maxItems":50,"type":"array","items":{"type":"object","properties":{"name":{"type":"string","maxLength":200},"reason":{"type":"string","enum":["ambiguous","not_found","unavailable","selection_expired"]},"candidates":{"maxItems":10,"type":"array","items":{"type":"object","properties":{"ref":{"type":"string","maxLength":200},"name":{"type":"string","maxLength":200},"label":{"type":"string","maxLength":250},"kind":{"type":"string","enum":["user","bot","unknown"]}},"required":["ref","name","label","kind"],"additionalProperties":false}},"truncated":{"type":"boolean"}},"required":["name","reason","candidates","truncated"],"additionalProperties":false}}},"required":["status","unresolved"],"additionalProperties":false}]}"##,
    );
}

#[test]
fn native_objects_wrappers_and_descriptions() {
    native(
        "native_plain_object",
        &object([("a", string()), ("b", number().optional())]),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string"},"b":{"type":"number"}},"required":["a"],"additionalProperties":false}"##,
    );
    native(
        "native_loose_object",
        &object([("a", string())]).passthrough(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string"}},"required":["a"],"additionalProperties":{}}"##,
    );
    native(
        "native_describe_and_default",
        &object([
            ("a", string().describe("A text")),
            ("b", boolean().default_(true)),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string","description":"A text"},"b":{"default":true,"type":"boolean"}},"required":["a","b"],"additionalProperties":false}"##,
    );
    native(
        "native_nullable",
        &object([
            ("a", string().nullable()),
            ("b", number().int().nullable().optional()),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":["string","null"]},"b":{"anyOf":[{"type":"integer","minimum":-9007199254740991,"maximum":9007199254740991},{"type":"null"}]}},"required":["a"],"additionalProperties":false}"##,
    );
    native(
        "native_catchall",
        &object([("a", string())]).catchall(number()),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string"}},"required":["a"],"additionalProperties":{"type":"number"}}"##,
    );
    native(
        "native_readonly_and_catch",
        &object([("a", string().readonly())]).strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"readOnly":true,"type":"string"}},"required":["a"],"additionalProperties":false}"##,
    );
    native(
        "native_catch",
        &object([("a", string().catch_("x"))]).strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"default":"x","type":"string"}},"required":["a"],"additionalProperties":false}"##,
    );
}

#[test]
fn native_numbers_strings_arrays_records_and_unions() {
    native(
        "native_ints",
        &object([
            ("a", number().int()),
            ("b", number().int().min(1).max(5)),
            ("c", number().positive()),
            ("d", number().nonnegative()),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"integer","minimum":-9007199254740991,"maximum":9007199254740991},"b":{"type":"integer","minimum":1,"maximum":5},"c":{"type":"number","exclusiveMinimum":0},"d":{"type":"number","minimum":0}},"required":["a","b","c","d"],"additionalProperties":false}"##,
    );
    native(
        "native_strings",
        &object([
            ("a", string().min(1).max(5)),
            ("b", string().regex(regex("^a+$"))),
            ("c", string().url()),
            ("d", string().email()),
            ("e", string().uuid()),
            ("f", string().datetime()),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string","minLength":1,"maxLength":5},"b":{"type":"string","pattern":"^a+$"},"c":{"type":"string","format":"uri"},"d":{"type":"string","format":"email","pattern":"^(?:[A-Za-z0-9_'+\\-]+\\.)*[A-Za-z0-9_'+\\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\\-]*\\.)+[A-Za-z]{2,}$"},"e":{"type":"string","format":"uuid","pattern":"^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$"},"f":{"type":"string","format":"date-time","pattern":"^(?:(?:\\d\\d[2468][048]|\\d\\d[13579][26]|\\d\\d0[48]|[02468][048]00|[13579][26]00)-02-29|\\d{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12]\\d|3[01])|(?:0[469]|11)-(?:0[1-9]|[12]\\d|30)|(?:02)-(?:0[1-9]|1\\d|2[0-8])))T(?:(?:[01]\\d|2[0-3]):[0-5]\\d:[0-5]\\d(?:\\.\\d+)?(?:Z))$"}},"required":["a","b","c","d","e","f"],"additionalProperties":false}"##,
    );
    native(
        "native_arrays",
        &object([
            ("a", array(string()).min(1).max(3)),
            ("b", array(number()).nonempty()),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"minItems":1,"maxItems":3,"type":"array","items":{"type":"string"}},"b":{"minItems":1,"type":"array","items":{"type":"number"}}},"required":["a","b"],"additionalProperties":false}"##,
    );
    native(
        "native_records",
        &object([
            ("a", record(string(), number())),
            ("b", record(string(), unknown())),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"object","propertyNames":{"type":"string"},"additionalProperties":{"type":"number"}},"b":{"type":"object","propertyNames":{"type":"string"},"additionalProperties":{}}},"required":["a","b"],"additionalProperties":false}"##,
    );
    native(
        "native_literals_enums_unions",
        &object([
            ("a", literal("x")),
            ("b", literal(3)),
            ("c", literal(true)),
            ("d", literal(Value::Null)),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string","const":"x"},"b":{"type":"number","const":3},"c":{"type":"boolean","const":true},"d":{"type":"null","const":null}},"required":["a","b","c","d"],"additionalProperties":false}"##,
    );
    native(
        "native_enum",
        &object([("a", enum_(&["a", "b"]))]).strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"string","enum":["a","b"]}},"required":["a"],"additionalProperties":false}"##,
    );
    native(
        "native_unions",
        &object([
            ("a", union(vec![string(), number()])),
            ("b", union(vec![literal("a"), literal("b")])),
        ])
        .strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":["string","number"]},"b":{"anyOf":[{"type":"string","const":"a"},{"type":"string","const":"b"}]}},"required":["a","b"],"additionalProperties":false}"##,
    );
    native(
        "native_tuple",
        &object([("a", tuple(vec![string(), number()]))]).strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{"type":"array","prefixItems":[{"type":"string"},{"type":"number"}],"items":false,"minItems":2,"maxItems":2}},"required":["a"],"additionalProperties":false}"##,
    );
    native(
        "native_unknown_and_any",
        &object([("a", unknown()), ("b", zc_schema::schema::any())]).strict(),
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"a":{},"b":{}},"required":["a","b"],"additionalProperties":false}"##,
    );
}

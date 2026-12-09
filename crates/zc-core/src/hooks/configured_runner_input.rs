//! Port of `apps/zcode-cli/packages/core/src/hooks/configured-runner-input.ts` (159 lines): the
//! stdin of a configured hook (the ZCode input plus the Claude-compatible snake_case aliases and a
//! transcript file), the plugin environment overlay, plugin variable expansion and the timeout.
//!
//! Differences: `createCompatibleHookStdin` takes the temporary root as a parameter
//! ([`create_compatible_hook_stdin_in`]); [`create_compatible_hook_stdin`] is the thin outer
//! function that passes `os.tmpdir()` (`std::env::temp_dir()`). `mkdtemp(join(root,
//! "zcode-hook-"))` is a fresh directory with mode 0700 named `zcode-hook-` plus six random
//! characters. The returned `{ cleanup, value }` is [`CompatibleHookStdin`] with a `cleanup`
//! method (`rm(dir, { force, recursive })`: a missing directory is no error). The thrown
//! configuration error of [`expand_plugin_variables`] is the `Err` (boxed, as lane t5's turn
//! machine returns `CoreError`); the first throwing match decides it, as in JavaScript.
//! `resolveHookTimeoutMs` hands the contracts `HookConfig` to the shared resolver, which reads
//! only the timeouts; the TypeScript passes the object structurally, Rust converts it
//! ([`workspace_hook_definition`], without the runtime-only `plugin` and `source` keys the
//! resolver never reads).

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::hooks::{HookConfig, HookInput, HookPluginContext, HookShell};
use zc_contracts::interfaces::execution_port::ExecutionEnvOverlay;
use zc_regex::JsRegex;
use zc_shared::workspace_hook_config::{
    WorkspaceHookCommandConfig, WorkspaceHookCommandShell, WorkspaceHookDefinition,
    WorkspaceHookProcessConfig, resolve_workspace_hook_timeout_ms,
};

const HOOK_TEMP_DIRECTORY_PREFIX: &str = "zcode-hook-";

/// What [`create_compatible_hook_stdin`] returns: the stdin text and the directory of the
/// transcript file it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatibleHookStdin {
    /// The JSON line written to the hook's stdin.
    pub value: String,
    temp_dir: PathBuf,
}

impl CompatibleHookStdin {
    /// `cleanup()`: removes the temporary directory with the transcript.
    pub fn cleanup(&self) -> io::Result<()> {
        match std::fs::remove_dir_all(&self.temp_dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

/// `createCompatibleHookStdin(input)` under `os.tmpdir()`.
pub fn create_compatible_hook_stdin(input: &HookInput) -> io::Result<CompatibleHookStdin> {
    create_compatible_hook_stdin_in(input, &std::env::temp_dir())
}

/// `createCompatibleHookStdin(input)` with the temporary root given.
pub fn create_compatible_hook_stdin_in(
    input: &HookInput,
    temp_root: &Path,
) -> io::Result<CompatibleHookStdin> {
    let base = input.base();
    let mut compatible = match serde_json::to_value(input).map_err(io::Error::other)? {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    if let Some(agent_name) = &base.agent_name {
        compatible.insert("agent_type".into(), Value::String(agent_name.clone()));
    }
    compatible.insert(
        "hook_event_name".into(),
        serde_json::to_value(input.hook_event_name()).map_err(io::Error::other)?,
    );
    compatible.insert(
        "permission_mode".into(),
        serde_json::to_value(base.mode).map_err(io::Error::other)?,
    );
    compatible.insert(
        "session_id".into(),
        serde_json::to_value(&base.session_id).map_err(io::Error::other)?,
    );
    let temp_dir = make_temp_dir(temp_root)?;
    let transcript_path = temp_dir.join("transcript.jsonl");
    std::fs::write(&transcript_path, format_transcript(input))?;
    let transcript = Value::String(transcript_path.to_string_lossy().into_owned());
    compatible.insert("transcript_path".into(), transcript.clone());
    compatible.insert("transcriptPath".into(), transcript);

    let tool = match input {
        HookInput::PreToolUse {
            tool_name,
            tool_input,
            tool_call_id,
            ..
        }
        | HookInput::PermissionRequest {
            tool_name,
            tool_input,
            tool_call_id,
            ..
        }
        | HookInput::PostToolUse {
            tool_name,
            tool_input,
            tool_call_id,
            ..
        }
        | HookInput::PostToolUseFailure {
            tool_name,
            tool_input,
            tool_call_id,
            ..
        } => Some((tool_name, tool_input, tool_call_id)),
        _ => None,
    };
    if let Some((tool_name, tool_input, tool_call_id)) = tool {
        // Only lossless aliases are added here; the ZCode camelCase fields stay the internal
        // primary contract.
        compatible.insert("tool_name".into(), Value::String(tool_name.clone()));
        compatible.insert("tool_input".into(), tool_input.clone());
        compatible.insert("tool_use_id".into(), Value::String(tool_call_id.clone()));
    }

    match input {
        HookInput::PermissionRequest {
            permission_suggestions,
            ..
        } => {
            if let Some(suggestions) = permission_suggestions {
                compatible.insert(
                    "permission_suggestions".into(),
                    serde_json::to_value(suggestions).map_err(io::Error::other)?,
                );
            }
        }
        HookInput::PostToolUse { tool_response, .. } => {
            compatible.insert("tool_response".into(), tool_response.clone());
        }
        HookInput::PostToolUseFailure {
            error,
            is_interrupt,
            ..
        } => {
            compatible.insert(
                "error_details".into(),
                serde_json::to_value(error).map_err(io::Error::other)?,
            );
            compatible.insert("error".into(), Value::String(error.message.clone()));
            if let Some(is_interrupt) = is_interrupt {
                compatible.insert("is_interrupt".into(), Value::Bool(*is_interrupt));
            }
        }
        HookInput::Stop {
            response_text,
            response_preview,
            stop_hook_active,
            ..
        } => {
            compatible.insert(
                "last_assistant_message".into(),
                Value::String(response_text.clone().unwrap_or(response_preview.clone())),
            );
            compatible.insert("stop_hook_active".into(), Value::Bool(*stop_hook_active));
        }
        HookInput::SessionStart { .. }
        | HookInput::UserPromptSubmit { .. }
        | HookInput::PreToolUse { .. } => {}
    }

    Ok(CompatibleHookStdin {
        value: format!(
            "{}\n",
            zc_json::stringify::to_string(&Value::Object(compatible))
        ),
        temp_dir,
    })
}

fn make_temp_dir(temp_root: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut last_error = io::Error::other("no temporary directory name was free");
    for _ in 0..16 {
        let suffix: String = zc_libs::ids::random_bytes(6)
            .into_iter()
            .map(|byte| char::from(ALPHABET[usize::from(byte) % ALPHABET.len()]))
            .collect();
        let candidate = temp_root.join(format!("{HOOK_TEMP_DIRECTORY_PREFIX}{suffix}"));
        match std::fs::DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last_error = error,
            Err(error) => return Err(error),
        }
    }
    Err(last_error)
}

/// `resolveHookTimeoutMs(hook, defaultTimeoutMs)`.
pub fn resolve_hook_timeout_ms(hook: &HookConfig, default_timeout_ms: f64) -> i64 {
    resolve_workspace_hook_timeout_ms(&workspace_hook_definition(hook), default_timeout_ms)
}

fn workspace_hook_definition(hook: &HookConfig) -> WorkspaceHookDefinition {
    match hook {
        HookConfig::Command(command) => {
            WorkspaceHookDefinition::Command(WorkspaceHookCommandConfig {
                command: command.command.clone(),
                enabled: command.enabled,
                async_: command.async_,
                shell: command.shell.as_ref().map(|shell| match shell {
                    HookShell::Default => WorkspaceHookCommandShell::Default(true),
                    HookShell::Path(path) => WorkspaceHookCommandShell::Path(path.clone()),
                }),
                timeout: command.timeout,
                timeout_ms: command.timeout_ms.map(|timeout_ms| timeout_ms as f64),
                status_message: command.status_message.clone(),
                extra: Map::new(),
            })
        }
        HookConfig::Process(process) => {
            WorkspaceHookDefinition::Process(WorkspaceHookProcessConfig {
                command: process.command.clone(),
                enabled: process.enabled,
                args: process.args.clone(),
                timeout_ms: process.timeout_ms.map(|timeout_ms| timeout_ms as f64),
                status_message: process.status_message.clone(),
                extra: Map::new(),
            })
        }
    }
}

fn base_replacements(input: &HookInput, working_directory: &str) -> Map<String, Value> {
    let base = input.base();
    let session_id = base.session_id.to_string();
    let project_dir = if base.cwd.is_empty() {
        working_directory.to_string()
    } else {
        base.cwd.clone()
    };
    let mut set = Map::new();
    set.insert(
        "CLAUDE_CODE_SESSION_ID".into(),
        Value::String(session_id.clone()),
    );
    set.insert(
        "CLAUDE_PROJECT_DIR".into(),
        Value::String(project_dir.clone()),
    );
    set.insert(
        "CLAUDE_SESSION_ID".into(),
        Value::String(session_id.clone()),
    );
    set.insert("ZCODE_PROJECT_DIR".into(), Value::String(project_dir));
    set.insert("ZCODE_SESSION_ID".into(), Value::String(session_id));
    set
}

/// `createPluginEnvOverlay(plugin, input, workingDirectory)`.
pub fn create_plugin_env_overlay(
    plugin: Option<&HookPluginContext>,
    input: &HookInput,
    working_directory: &str,
) -> ExecutionEnvOverlay {
    let mut set = base_replacements(input, working_directory);
    let Some(plugin) = plugin else {
        return ExecutionEnvOverlay {
            set: Some(set),
            ..ExecutionEnvOverlay::default()
        };
    };
    set.insert(
        "CLAUDE_PLUGIN_DATA".into(),
        Value::String(plugin.data_path.clone()),
    );
    set.insert(
        "CLAUDE_PLUGIN_ROOT".into(),
        Value::String(plugin.root_path.clone()),
    );
    set.insert(
        "ZCODE_PLUGIN_DATA".into(),
        Value::String(plugin.data_path.clone()),
    );
    set.insert("ZCODE_PLUGIN_ID".into(), Value::String(plugin.id.clone()));
    set.insert(
        "ZCODE_PLUGIN_NAME".into(),
        Value::String(plugin.name.clone()),
    );
    set.insert(
        "ZCODE_PLUGIN_ROOT".into(),
        Value::String(plugin.root_path.clone()),
    );
    ExecutionEnvOverlay {
        set: Some(set),
        ..ExecutionEnvOverlay::default()
    }
}

/// `expandPluginVariables(value, plugin, input, workingDirectory)`: replaces `${NAME}` of the
/// known variables; a skill directory variable is a configuration error.
pub fn expand_plugin_variables(
    value: &str,
    plugin: Option<&HookPluginContext>,
    input: &HookInput,
    working_directory: &str,
) -> Result<String, Box<CoreError>> {
    static VARIABLE: std::sync::OnceLock<JsRegex> = std::sync::OnceLock::new();
    let mut replacements = base_replacements(input, working_directory);
    if let Some(plugin) = plugin {
        replacements.insert(
            "CLAUDE_PLUGIN_DATA".into(),
            Value::String(plugin.data_path.clone()),
        );
        replacements.insert(
            "CLAUDE_PLUGIN_ROOT".into(),
            Value::String(plugin.root_path.clone()),
        );
        replacements.insert(
            "ZCODE_PLUGIN_DATA".into(),
            Value::String(plugin.data_path.clone()),
        );
        replacements.insert(
            "ZCODE_PLUGIN_ROOT".into(),
            Value::String(plugin.root_path.clone()),
        );
    }
    let variable = VARIABLE.get_or_init(|| {
        JsRegex::new(
            r"\$\{(CLAUDE_CODE_SESSION_ID|CLAUDE_PLUGIN_DATA|CLAUDE_PLUGIN_ROOT|CLAUDE_PROJECT_DIR|CLAUDE_SESSION_ID|CLAUDE_SKILL_DIR|ZCODE_PLUGIN_DATA|ZCODE_PLUGIN_ROOT|ZCODE_PROJECT_DIR|ZCODE_SESSION_ID|ZCODE_SKILL_DIR)\}",
            "gu",
        )
        .expect("the plugin variable expression is constant and valid")
    });
    let mut thrown: Option<CoreError> = None;
    let expanded = variable.replace_with(value, |captures| {
        let whole = captures.whole().as_str().to_string();
        let key = captures
            .get(1)
            .map(|key| key.as_str().to_string())
            .unwrap_or_default();
        if thrown.is_some() {
            return whole;
        }
        if key == "CLAUDE_SKILL_DIR" || key == "ZCODE_SKILL_DIR" {
            // A hook run has no "current skill", so the variable must not reach the shell and
            // expand to an empty string. Failing here lets plugin diagnostics and logs show the
            // missing context plainly.
            let mut context = Map::new();
            context.insert(
                "hookEventName".into(),
                serde_json::to_value(input.hook_event_name()).unwrap_or(Value::Null),
            );
            context.insert("variable".into(), Value::String(key.clone()));
            thrown = Some(create_core_error(
                CoreErrorType::ConfigurationError,
                &format!("Hook variable requires a skill context: {key}"),
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            ));
            return whole;
        }
        match replacements.get(&key) {
            Some(Value::String(replacement)) => replacement.clone(),
            _ => whole,
        }
    });
    match thrown {
        Some(error) => Err(Box::new(error)),
        None => Ok(expanded),
    }
}

fn format_transcript(input: &HookInput) -> String {
    match input {
        HookInput::Stop {
            response_text,
            response_preview,
            ..
        } => format_message_line(
            "assistant",
            response_text.as_deref().unwrap_or(response_preview),
        ),
        HookInput::UserPromptSubmit { prompt, .. } => format_message_line("user", prompt),
        _ => String::new(),
    }
}

fn format_message_line(role: &str, text: &str) -> String {
    let mut part = Map::new();
    part.insert("text".into(), Value::String(text.to_string()));
    part.insert("type".into(), Value::String("text".into()));
    let mut message = Map::new();
    message.insert("content".into(), Value::Array(vec![Value::Object(part)]));
    message.insert("role".into(), Value::String(role.to_string()));
    let mut line = Map::new();
    line.insert("message".into(), Value::Object(message));
    format!("{}\n", zc_json::stringify::to_string(&Value::Object(line)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base_input() -> Value {
        json!({
            "agentName": "main",
            "cwd": "",
            "mode": "build",
            "sessionId": "s-1",
            "timestamp": "2026-01-01T00:00:00.000Z",
            "traceId": "t-1"
        })
    }

    fn input_with(extra: Value) -> HookInput {
        let mut object = base_input();
        if let (Value::Object(object), Value::Object(extra)) = (&mut object, extra) {
            for (key, value) in extra {
                if value.is_null() {
                    object.remove(&key);
                } else {
                    object.insert(key, value);
                }
            }
        }
        serde_json::from_value(object).expect("the probe literal is a HookInput")
    }

    fn failure() -> HookInput {
        input_with(json!({
            "hookEventName": "PostToolUseFailure",
            "error": { "message": "boom", "type": "tool_error" },
            "isInterrupt": false,
            "toolCallId": "call-1",
            "toolInput": { "a": 1 },
            "toolName": "Bash"
        }))
    }

    fn plugin() -> HookPluginContext {
        HookPluginContext {
            data_path: "/data".into(),
            id: "p1".into(),
            name: "Plug".into(),
            root_path: "/root".into(),
            source_path: None,
        }
    }

    fn scratch_dir() -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable has a directory")
            .join(format!("t7-hook-stdin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the scratch directory can be made");
        dir
    }

    #[test]
    fn overlays_and_expansion_match_the_original() {
        // Pinned by lanes/t7/batch1_probe.ts ("# configured runner input").
        let overlay = create_plugin_env_overlay(None, &failure(), "/wd");
        assert_eq!(
            serde_json::to_value(&overlay).ok(),
            Some(
                json!({"set":{"CLAUDE_CODE_SESSION_ID":"s-1","CLAUDE_PROJECT_DIR":"/wd",
                "CLAUDE_SESSION_ID":"s-1","ZCODE_PROJECT_DIR":"/wd","ZCODE_SESSION_ID":"s-1"}})
            )
        );
        let with_cwd = input_with(json!({
            "hookEventName": "PostToolUseFailure",
            "cwd": "/cwd",
            "error": { "message": "boom", "type": "tool_error" },
            "isInterrupt": false,
            "toolCallId": "call-1",
            "toolInput": { "a": 1 },
            "toolName": "Bash"
        }));
        let overlay = create_plugin_env_overlay(Some(&plugin()), &with_cwd, "/wd");
        assert_eq!(
            serde_json::to_value(&overlay)
                .ok()
                .map(|value| zc_json::stringify::to_string(&value)),
            Some(
                "{\"set\":{\"CLAUDE_CODE_SESSION_ID\":\"s-1\",\"CLAUDE_PROJECT_DIR\":\"/cwd\",\
                 \"CLAUDE_SESSION_ID\":\"s-1\",\"ZCODE_PROJECT_DIR\":\"/cwd\",\
                 \"ZCODE_SESSION_ID\":\"s-1\",\"CLAUDE_PLUGIN_DATA\":\"/data\",\
                 \"CLAUDE_PLUGIN_ROOT\":\"/root\",\"ZCODE_PLUGIN_DATA\":\"/data\",\
                 \"ZCODE_PLUGIN_ID\":\"p1\",\"ZCODE_PLUGIN_NAME\":\"Plug\",\
                 \"ZCODE_PLUGIN_ROOT\":\"/root\"}}"
                    .to_string()
            )
        );
        assert_eq!(
            expand_plugin_variables(
                "${CLAUDE_PLUGIN_ROOT}/x ${ZCODE_SESSION_ID} ${CLAUDE_PROJECT_DIR} ${UNKNOWN} $HOME",
                Some(&plugin()),
                &failure(),
                "/wd",
            )
            .ok(),
            Some("/root/x s-1 /wd ${UNKNOWN} $HOME".to_string())
        );
        assert_eq!(
            expand_plugin_variables(
                "${ZCODE_PLUGIN_ROOT}:${CLAUDE_CODE_SESSION_ID}",
                None,
                &failure(),
                "/wd"
            )
            .ok(),
            Some("${ZCODE_PLUGIN_ROOT}:s-1".to_string())
        );
        let error = expand_plugin_variables("${ZCODE_SKILL_DIR}", None, &failure(), "/wd")
            .expect_err("a skill variable is a configuration error");
        assert_eq!(error.type_.as_str(), "configuration_error");
        assert_eq!(
            error.message,
            "Hook variable requires a skill context: ZCODE_SKILL_DIR"
        );
        assert_eq!(
            error.context.map(Value::Object),
            Some(json!({"hookEventName":"PostToolUseFailure","variable":"ZCODE_SKILL_DIR"}))
        );
        assert!(error.recoverable);
    }

    #[test]
    fn timeouts_match_the_original() {
        // Pinned by lanes/t7/batch1_probe.ts ("timeout ..."); the process case of the probe
        // used 1500.4 ms, which the contracts type (integer milliseconds) cannot hold: 1500.
        let cases = [
            (
                json!({"type":"process","command":"x","timeoutMs":1500}),
                60000.0,
                1500,
            ),
            (
                json!({"type":"command","command":"x","timeout":2.5}),
                60000.0,
                2500,
            ),
            (json!({"type":"command","command":"x"}), 0.2, 1),
        ];
        for (hook, default_timeout_ms, expected) in cases {
            let hook: HookConfig =
                serde_json::from_value(hook).expect("the probe literal is a HookConfig");
            assert_eq!(resolve_hook_timeout_ms(&hook, default_timeout_ms), expected);
        }
    }

    #[test]
    fn stdin_and_transcripts_match_the_original() {
        // Pinned by lanes/t7/batch1_probe.ts ("stdin ..." and "transcript ..."); compared as
        // values because the probe's key order follows its literal.
        let root = scratch_dir();
        let cases = [
            (
                failure(),
                json!({"agentName":"main","cwd":"","mode":"build","sessionId":"s-1",
                    "timestamp":"2026-01-01T00:00:00.000Z","traceId":"t-1",
                    "hookEventName":"PostToolUseFailure","error":"boom","isInterrupt":false,
                    "toolCallId":"call-1","toolInput":{"a":1},"toolName":"Bash",
                    "agent_type":"main","hook_event_name":"PostToolUseFailure",
                    "permission_mode":"build","session_id":"s-1","transcript_path":"<path>",
                    "transcriptPath":"<path>","tool_name":"Bash","tool_input":{"a":1},
                    "tool_use_id":"call-1","error_details":{"message":"boom","type":"tool_error"},
                    "is_interrupt":false}),
                "",
            ),
            (
                input_with(
                    json!({"agentName":null,"hookEventName":"Stop","responsePreview":"pre",
                    "stopHookActive":true,"toolCallCount":2}),
                ),
                json!({"cwd":"","mode":"build","sessionId":"s-1",
                    "timestamp":"2026-01-01T00:00:00.000Z","traceId":"t-1",
                    "hookEventName":"Stop","responsePreview":"pre","stopHookActive":true,
                    "toolCallCount":2,"hook_event_name":"Stop","permission_mode":"build",
                    "session_id":"s-1","transcript_path":"<path>","transcriptPath":"<path>",
                    "last_assistant_message":"pre","stop_hook_active":true}),
                "{\"message\":{\"content\":[{\"text\":\"pre\",\"type\":\"text\"}],\"role\":\"assistant\"}}\n",
            ),
            (
                input_with(json!({"hookEventName":"UserPromptSubmit","prompt":"hi \"there\""})),
                json!({"agentName":"main","cwd":"","mode":"build","sessionId":"s-1",
                    "timestamp":"2026-01-01T00:00:00.000Z","traceId":"t-1",
                    "hookEventName":"UserPromptSubmit","prompt":"hi \"there\"",
                    "agent_type":"main","hook_event_name":"UserPromptSubmit",
                    "permission_mode":"build","session_id":"s-1","transcript_path":"<path>",
                    "transcriptPath":"<path>"}),
                "{\"message\":{\"content\":[{\"text\":\"hi \\\"there\\\"\",\"type\":\"text\"}],\"role\":\"user\"}}\n",
            ),
            (
                input_with(json!({"hookEventName":"PermissionRequest","reason":"r",
                    "requestId":"q","riskLevel":"low","toolCallId":"c","toolInput":{},
                    "toolName":"Write"})),
                json!({"agentName":"main","cwd":"","mode":"build","sessionId":"s-1",
                    "timestamp":"2026-01-01T00:00:00.000Z","traceId":"t-1",
                    "hookEventName":"PermissionRequest","reason":"r","requestId":"q",
                    "riskLevel":"low","toolCallId":"c","toolInput":{},"toolName":"Write",
                    "agent_type":"main","hook_event_name":"PermissionRequest",
                    "permission_mode":"build","session_id":"s-1","transcript_path":"<path>",
                    "transcriptPath":"<path>","tool_name":"Write","tool_input":{},
                    "tool_use_id":"c"}),
                "",
            ),
        ];
        for (input, expected, expected_transcript) in cases {
            let stdin = create_compatible_hook_stdin_in(&input, &root)
                .expect("the stdin and its transcript can be written");
            assert!(stdin.value.ends_with('\n'));
            let mut parsed: Value =
                serde_json::from_str(stdin.value.trim_end()).expect("the stdin is JSON");
            let transcript_path = parsed["transcript_path"]
                .as_str()
                .map(PathBuf::from)
                .expect("the stdin names the transcript");
            assert_eq!(parsed["transcriptPath"], parsed["transcript_path"]);
            assert!(transcript_path.starts_with(&root));
            let transcript =
                std::fs::read_to_string(&transcript_path).expect("the transcript exists");
            assert_eq!(transcript, expected_transcript);
            parsed["transcript_path"] = json!("<path>");
            parsed["transcriptPath"] = json!("<path>");
            assert_eq!(parsed, expected);
            stdin.cleanup().expect("the directory can be removed");
            assert!(!transcript_path.exists());
            stdin.cleanup().expect("a removed directory is no error");
        }
        std::fs::remove_dir(&root).expect("the scratch directory is empty again");
    }
}

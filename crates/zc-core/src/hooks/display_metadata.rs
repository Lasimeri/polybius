//! Port of `apps/zcode-cli/packages/core/src/hooks/display-metadata.ts` (71 lines): the
//! client-safe descriptor of a hook execution and the redaction of secrets in the command text
//! shown to clients.
//!
//! Differences: the optional `expandDisplayValue` callback (identity by default) is an
//! `Option<&dyn Fn(&str) -> String>`. The seven redaction expressions are compiled once
//! (JavaScript compiles the literal ones once and the `new RegExp` ones per call; the matches are
//! the same). `MASK` is four U+2022 bullets, written as Rust escapes.

use std::sync::OnceLock;

use zc_contracts::hooks::{
    HookConfig, HookConfigSourceKind, HookExecutionDescriptor, HookExecutionMode,
    HookExecutionType, HookSourceKind,
};
use zc_regex::JsRegex;

const SENSITIVE_KEY: &str =
    "(?:access[_-]?token|api[_-]?key|credential|password|private[_-]?key|secret|token)";
const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}";

fn sensitive_identifier() -> String {
    format!("(?:[A-Za-z0-9]+[_-])*{SENSITIVE_KEY}(?:[_-][A-Za-z0-9]+)*")
}

/// `createHookExecutionDescriptor(hook, timeoutMs, expandDisplayValue = identity)`.
pub fn create_hook_execution_descriptor(
    hook: &HookConfig,
    timeout_ms: i64,
    expand_display_value: Option<&dyn Fn(&str) -> String>,
) -> HookExecutionDescriptor {
    let expand = |value: &str| match expand_display_value {
        Some(expand_display_value) => expand_display_value(value),
        None => value.to_string(),
    };
    let command_display = match hook {
        HookConfig::Process(process) => std::iter::once(&process.command)
            .chain(process.args.iter().flatten())
            .map(|part| expand(part))
            .map(|part| quote_command_part(&part))
            .collect::<Vec<_>>()
            .join(" "),
        HookConfig::Command(command) => expand(&command.command),
    };
    let (plugin, source, status_message) = match hook {
        HookConfig::Process(process) => (
            process.plugin.as_ref(),
            process.source.as_ref(),
            process.status_message.as_ref(),
        ),
        HookConfig::Command(command) => (
            command.plugin.as_ref(),
            command.source.as_ref(),
            command.status_message.as_ref(),
        ),
    };
    let source_kind = if plugin.is_some() {
        HookSourceKind::Plugin
    } else {
        match source.map(|source| source.kind) {
            Some(HookConfigSourceKind::User) => HookSourceKind::User,
            Some(HookConfigSourceKind::Project) => HookSourceKind::Project,
            Some(HookConfigSourceKind::Internal) | None => HookSourceKind::Internal,
        }
    };
    let plugin_source_path = plugin.and_then(|plugin| plugin.source_path.clone());
    let hook_source_path = source.and_then(|source| source.path.clone());
    let has_source_path = plugin_source_path
        .as_deref()
        .is_some_and(|path| !path.is_empty())
        || hook_source_path
            .as_deref()
            .is_some_and(|path| !path.is_empty());
    HookExecutionDescriptor {
        client_visible: source_kind != HookSourceKind::Internal,
        command_display: sanitize_hook_display_text(&command_display),
        execution_mode: match hook {
            HookConfig::Command(command) if command.async_ == Some(true) => {
                HookExecutionMode::Background
            }
            _ => HookExecutionMode::Foreground,
        },
        execution_type: match hook {
            HookConfig::Process(_) => HookExecutionType::Process,
            HookConfig::Command(_) => HookExecutionType::Command,
        },
        plugin_id: plugin
            .map(|plugin| plugin.id.clone())
            .filter(|id| !id.is_empty()),
        plugin_name: plugin
            .map(|plugin| plugin.name.clone())
            .filter(|name| !name.is_empty()),
        source_kind,
        source_path: if has_source_path {
            plugin_source_path.or(hook_source_path)
        } else {
            None
        },
        status_message: status_message
            .filter(|message| !message.is_empty())
            .cloned(),
        timeout_ms,
    }
}

fn redaction_expressions() -> &'static [(JsRegex, String)] {
    static EXPRESSIONS: OnceLock<Vec<(JsRegex, String)>> = OnceLock::new();
    EXPRESSIONS.get_or_init(|| {
        let identifier = sensitive_identifier();
        let sources = [
            (
                r"([a-z][a-z0-9+.-]*:\/\/)[^\s/:@]+:[^\s/@]+@".to_string(),
                "giu",
                format!("$1{MASK}:{MASK}@"),
            ),
            (
                r#"(authorization\s*:\s*(?:basic|bearer)\s+)(?:"[^"]*"|'[^']*'|[^\s,;"']+)"#
                    .to_string(),
                "giu",
                format!("$1{MASK}"),
            ),
            (
                format!(r#"([?&](?:authorization|{identifier})=)[^&\s"']+"#),
                "giu",
                format!("$1{MASK}"),
            ),
            (
                r#"(\bauthorization\b\s*=\s*)(?:"[^"]*"|'[^']*'|[^\s,"']+)"#.to_string(),
                "giu",
                format!("$1{MASK}"),
            ),
            (
                format!(
                    r#"((?:"{identifier}"|'{identifier}')\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,"']+)"#
                ),
                "giu",
                format!("$1{MASK}"),
            ),
            (
                format!(
                    r#"(^|[^A-Za-z0-9_])({identifier}\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,"']+)"#
                ),
                "gimu",
                format!("$1$2{MASK}"),
            ),
            (
                format!(r#"((?:--)?{identifier})(\s+)(?:"[^"]*"|'[^']*'|[^\s]+)"#),
                "giu",
                format!("$1$2{MASK}"),
            ),
        ];
        sources
            .into_iter()
            .map(|(source, flags, replacement)| {
                let expression = JsRegex::new(&source, flags)
                    .expect("the redaction expressions are constant and valid");
                (expression, replacement)
            })
            .collect()
    })
}

/// `sanitizeHookDisplayText`: masks URL credentials, authorization headers and values of
/// secret-looking keys, flags and query parameters.
pub fn sanitize_hook_display_text(value: &str) -> String {
    if value.is_empty() {
        return value.to_string();
    }
    let mut text = value.to_string();
    for (expression, replacement) in redaction_expressions() {
        text = expression.replace(&text, replacement);
    }
    text
}

fn quote_command_part(value: &str) -> String {
    static PLAIN: OnceLock<JsRegex> = OnceLock::new();
    let plain = PLAIN.get_or_init(|| {
        JsRegex::new("^[A-Za-z0-9_./:@%+=,-]+$", "u")
            .expect("the plain command part expression is constant and valid")
    });
    if plain.is_match(value) {
        return value.to_string();
    }
    zc_json::stringify::quote(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn sanitize_cases_match_the_original() {
        // Pinned by lanes/t7/batch1_probe.ts ("# display metadata").
        let cases = [
            (
                "curl https://user:pass@example.com/x",
                "curl https://\u{2022}\u{2022}\u{2022}\u{2022}:\u{2022}\u{2022}\u{2022}\u{2022}@example.com/x",
            ),
            (
                "curl -H 'Authorization: Bearer abc123' https://e.com",
                "curl -H 'Authorization: Bearer \u{2022}\u{2022}\u{2022}\u{2022}' https://e.com",
            ),
            (
                "https://e.com/?api_key=XYZ&x=1&my-token=q",
                "https://e.com/?api_key=\u{2022}\u{2022}\u{2022}\u{2022}",
            ),
            (
                "authorization = \"secret value\" next",
                "authorization = \u{2022}\u{2022}\u{2022}\u{2022} next",
            ),
            (
                "{\"api_key\": \"v1\", 'db_password': 'v2'}",
                "{\"api_key\": \u{2022}\u{2022}\u{2022}\u{2022}, 'db_password': \u{2022}\u{2022}\u{2022}\u{2022}}",
            ),
            (
                "export GITHUB_TOKEN=ghp_1 and\nSECRET: s2",
                "export GITHUB_TOKEN=\u{2022}\u{2022}\u{2022}\u{2022} and\nSECRET: \u{2022}\u{2022}\u{2022}\u{2022}",
            ),
            (
                "tool --password hunter2 --secret 'a b' --other x",
                "tool --password \u{2022}\u{2022}\u{2022}\u{2022} --secret \u{2022}\u{2022}\u{2022}\u{2022} --other x",
            ),
            ("", ""),
            ("nothing sensitive here", "nothing sensitive here"),
        ];
        for (input, expected) in cases {
            assert_eq!(sanitize_hook_display_text(input), expected, "{input}");
        }
    }

    #[test]
    fn descriptors_match_the_original() {
        // Pinned by lanes/t7/batch1_probe.ts ("descriptor process / command / internal").
        let process: HookConfig = serde_json::from_value(serde_json::json!({
            "type": "process",
            "command": "/bin/run",
            "args": ["a b", "--k=v", "$X", "\u{e9}"],
            "plugin": {
                "dataPath": "/d",
                "id": "pid",
                "name": "pname",
                "rootPath": "/r",
                "sourcePath": "/src/plugin.json"
            },
            "statusMessage": "Running"
        }))
        .expect("the process hook literal is a HookConfig");
        let expand = |value: &str| value.replacen("$X", "expanded", 1);
        let descriptor = create_hook_execution_descriptor(&process, 5000, Some(&expand));
        let expected: Value = serde_json::from_str(
            "{\"clientVisible\":true,\"commandDisplay\":\"/bin/run \\\"a b\\\" --k=v expanded \
             \\\"\u{e9}\\\"\",\"executionMode\":\"foreground\",\"executionType\":\"process\",\
             \"pluginId\":\"pid\",\"pluginName\":\"pname\",\"sourceKind\":\"plugin\",\
             \"sourcePath\":\"/src/plugin.json\",\"statusMessage\":\"Running\",\
             \"timeoutMs\":5000}",
        )
        .expect("the probe output is JSON");
        assert_eq!(serde_json::to_value(&descriptor).ok(), Some(expected));

        let command: HookConfig = serde_json::from_value(serde_json::json!({
            "type": "command",
            "command": "echo token=abc",
            "async": true,
            "source": { "kind": "project", "path": "/p/.zcode" }
        }))
        .expect("the command hook literal is a HookConfig");
        let descriptor = create_hook_execution_descriptor(&command, 60000, None);
        let expected: Value = serde_json::from_str(
            "{\"clientVisible\":true,\"commandDisplay\":\"echo token=\u{2022}\u{2022}\u{2022}\
             \u{2022}\",\"executionMode\":\"background\",\"executionType\":\"command\",\
             \"sourceKind\":\"project\",\"sourcePath\":\"/p/.zcode\",\"timeoutMs\":60000}",
        )
        .expect("the probe output is JSON");
        assert_eq!(serde_json::to_value(&descriptor).ok(), Some(expected));

        let internal: HookConfig =
            serde_json::from_value(serde_json::json!({ "type": "command", "command": "x" }))
                .expect("the internal hook literal is a HookConfig");
        let descriptor = create_hook_execution_descriptor(&internal, 1, None);
        let expected: Value = serde_json::from_str(
            "{\"clientVisible\":false,\"commandDisplay\":\"x\",\"executionMode\":\"foreground\",\
             \"executionType\":\"command\",\"sourceKind\":\"internal\",\"timeoutMs\":1}",
        )
        .expect("the probe output is JSON");
        assert_eq!(serde_json::to_value(&descriptor).ok(), Some(expected));
    }
}

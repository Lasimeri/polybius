//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-metadata.ts`: the texts a Bash
//! call is shown with (description, user-facing name, summary, activity line) and the input of
//! the automatic permission classifier. The input is untyped (`unknown`), here a JSON value.

use serde_json::Value;

use super::bash_semantics::is_sed_in_place_bash_command;

/// The description of a call: its `description`, or `Run shell command`.
pub fn get_bash_description(input: &Value) -> String {
    match read_string_property(input, "description") {
        Some(description) if !description.is_empty() => description.to_string(),
        _ => "Run shell command".to_string(),
    }
}

/// `Update` for a `sed -i` command, otherwise `Bash`.
pub fn get_bash_user_facing_name(input: Option<&Value>) -> &'static str {
    match input.and_then(|input| read_string_property(input, "command")) {
        Some(command) if !command.is_empty() && is_sed_in_place_bash_command(command) => "Update",
        _ => "Bash",
    }
}

/// The one-line summary of a call: its description, else its command; `None` without a
/// command.
pub fn get_bash_tool_use_summary(input: Option<&Value>) -> Option<String> {
    let input = input?;
    let command = read_string_property(input, "command").filter(|command| !command.is_empty())?;
    Some(match read_string_property(input, "description") {
        Some(description) if !description.is_empty() => description.to_string(),
        _ => command.to_string(),
    })
}

/// `Running <description or command>`, or `Running command` without a command.
pub fn get_bash_activity_description(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return "Running command".to_string();
    };
    let Some(command) = read_string_property(input, "command").filter(|c| !c.is_empty()) else {
        return "Running command".to_string();
    };
    match read_string_property(input, "description") {
        Some(description) if !description.is_empty() => format!("Running {description}"),
        _ => format!("Running {command}"),
    }
}

/// The text the automatic permission classifier reads: the command.
pub fn get_bash_auto_classifier_input(input: &Value) -> Option<String> {
    read_string_property(input, "command").map(str::to_string)
}

/// A string property of an object, `None` when the input is not an object or the property is
/// missing or not a string.
pub fn read_string_property<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.as_object()?.get(key)?.as_str()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Expected values printed by the original: ./x js lanes/coord/bash_core_probe.ts
    // (`# bash-metadata`).

    #[test]
    fn the_texts_equal_the_original() {
        let cases = [
            (
                json!({ "command": "ls -la" }),
                (
                    "Run shell command",
                    "Bash",
                    Some("ls -la"),
                    "Running ls -la",
                    Some("ls -la"),
                ),
            ),
            (
                json!({ "command": "ls", "description": "List files" }),
                (
                    "List files",
                    "Bash",
                    Some("List files"),
                    "Running List files",
                    Some("ls"),
                ),
            ),
            (
                json!({ "command": "ls", "description": "" }),
                (
                    "Run shell command",
                    "Bash",
                    Some("ls"),
                    "Running ls",
                    Some("ls"),
                ),
            ),
            (
                json!({}),
                ("Run shell command", "Bash", None, "Running command", None),
            ),
            (
                Value::Null,
                ("Run shell command", "Bash", None, "Running command", None),
            ),
            (
                json!("x"),
                ("Run shell command", "Bash", None, "Running command", None),
            ),
            (
                json!({ "command": 5 }),
                ("Run shell command", "Bash", None, "Running command", None),
            ),
            (
                json!({ "command": "sed -i s/a/b/ f" }),
                (
                    "Run shell command",
                    "Update",
                    Some("sed -i s/a/b/ f"),
                    "Running sed -i s/a/b/ f",
                    Some("sed -i s/a/b/ f"),
                ),
            ),
        ];
        for (input, (description, name, summary, activity, classifier)) in cases {
            assert_eq!(get_bash_description(&input), description, "{input}");
            assert_eq!(get_bash_user_facing_name(Some(&input)), name, "{input}");
            assert_eq!(
                get_bash_tool_use_summary(Some(&input)).as_deref(),
                summary,
                "{input}"
            );
            assert_eq!(
                get_bash_activity_description(Some(&input)),
                activity,
                "{input}"
            );
            assert_eq!(
                get_bash_auto_classifier_input(&input).as_deref(),
                classifier,
                "{input}"
            );
        }
        assert_eq!(get_bash_user_facing_name(None), "Bash");
        assert_eq!(get_bash_activity_description(None), "Running command");
    }
}

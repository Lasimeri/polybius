//! Port of `packages/services/src/bots/commandParser.ts` (117 lines): what a message to a bot asks
//! for.
//!
//! No type of its own. A `BotCommand` holds a user's text or a bind code: no value of it is
//! formatted here.
//!
//! Proven by the 267 `command` rows of lanes/t26/group_g_probe.out, which hold the cases of the
//! original's botsCommandParser.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use zc_json::number::is_js_whitespace;
use zc_shared::bots::BotCommand;

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The name behind the `/` in lower case, and the trimmed rest; none for a text without a `/`.
fn split_command(text: &str) -> Option<(String, &str)> {
    let body = js_trim(text).strip_prefix('/')?;
    let (name, rest) = body.split_once(is_js_whitespace).unwrap_or((body, ""));
    Some((name.to_lowercase(), js_trim(rest)))
}

/// The command in a message: a text that begins with `/`, or `0`, which cancels a selection.
/// Everything else is a message.
pub fn parse_bot_command(text: &str) -> BotCommand {
    let Some((name, rest)) = split_command(text) else {
        return if js_trim(text) == "0" {
            BotCommand::SelectionCancel
        } else {
            BotCommand::Message {
                text: text.to_owned(),
            }
        };
    };
    let value = || rest.to_owned();
    let unknown = || BotCommand::Unknown {
        name: name.clone(),
        raw: text.to_owned(),
    };
    match name.as_str() {
        "leave" => BotCommand::TopicLeave,
        "history" => match rest {
            "" => BotCommand::GroupHistory { enabled: None },
            "on" | "off" => BotCommand::GroupHistory {
                enabled: Some(rest == "on"),
            },
            _ => unknown(),
        },
        "queue-cancel" if !rest.is_empty() => BotCommand::QueueCancel {
            command_id: value(),
        },
        "enable" => BotCommand::GroupEnable,
        "disable" => BotCommand::GroupDisable,
        "bind" if !rest.is_empty() => BotCommand::Bind {
            code: zc_shared::bots::BotBindCode(value()),
        },
        // Line 44: "help".
        "help" | "\u{5e2e}\u{52a9}" => BotCommand::Help,
        // Line 47: "cancel".
        "cancel" | "\u{53d6}\u{6d88}" => BotCommand::SelectionCancel,
        // Line 50: "status".
        "status" | "\u{72b6}\u{6001}" => BotCommand::Status,
        // Line 54: "new".
        "new" | "clear" | "\u{65b0}\u{5efa}" => BotCommand::New,
        // Line 57: "reconnect".
        "reconnect" | "\u{91cd}\u{8fde}" => BotCommand::Reconnect,
        // Line 61: "project".
        "workspace" | "project" | "\u{9879}\u{76ee}" => match rest {
            "" => BotCommand::WorkspaceList,
            _ => BotCommand::WorkspaceSet { value: value() },
        },
        // Line 64: "model".
        "model" | "\u{6a21}\u{578b}" => {
            if rest.is_empty() {
                BotCommand::ModelList
            } else if let Some(provider) = rest.strip_prefix("provider ") {
                BotCommand::ModelProviderSet {
                    value: js_trim(provider).to_owned(),
                }
            } else {
                BotCommand::ModelSet {
                    value: rest.strip_prefix("model ").map_or(rest, js_trim).to_owned(),
                }
            }
        }
        // Line 76: "mode".
        "mode" | "\u{6a21}\u{5f0f}" => match rest {
            "" => BotCommand::ModeList,
            _ => BotCommand::ModeSet { value: value() },
        },
        // Line 82: "think".
        "thoughtlevel" | "thought_level" | "thought-level" | "think" | "\u{601d}\u{8003}" => {
            match rest {
                "" => BotCommand::ThoughtLevelList,
                _ => BotCommand::ThoughtLevelSet { value: value() },
            }
        }
        "task" => match rest {
            "" => BotCommand::TaskList,
            _ => BotCommand::TaskSet { value: value() },
        },
        // Line 87: "reply".
        "reply" | "\u{56de}\u{590d}" => match rest {
            "" => BotCommand::ReplyList,
            _ => BotCommand::ReplySet { value: value() },
        },
        // Line 90: "stop".
        "stop" | "\u{505c}\u{6b62}" => BotCommand::Stop,
        "permission" if !rest.is_empty() => BotCommand::PermissionRespond { value: value() },
        // Line 98: "answer".
        "elicitation" | "answer" | "\u{56de}\u{7b54}" if !rest.is_empty() => {
            match rest.to_lowercase().as_str() {
                // Line 102: "done" and "submit".
                "submit" | "done" | "\u{5b8c}\u{6210}" | "\u{63d0}\u{4ea4}" => {
                    BotCommand::ElicitationSubmit
                }
                _ => BotCommand::ElicitationRespond { value: value() },
            }
        }
        "approve" => {
            let mut words = rest.split(is_js_whitespace).filter(|word| !word.is_empty());
            match (words.next(), words.next()) {
                (Some(request_id), Some(option_id)) => BotCommand::Approve {
                    request_id: request_id.to_owned(),
                    option_id: option_id.to_owned(),
                },
                _ => unknown(),
            }
        }
        "deny" if !rest.is_empty() => BotCommand::Deny {
            request_id: value(),
        },
        _ => unknown(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");

    #[test]
    fn commands_are_the_originals() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "command" {
                continue;
            }
            count += 1;
            let text = row["text"].as_str().expect("a text");
            // Texts are compared, so that the key order counts too.
            let answer = serde_json::to_string(&parse_bot_command(text)).expect("a command");
            let expected = row["answer"].to_string();
            assert!(answer == expected, "command row {count}");
        }
        assert_eq!(count, 267);
    }
}

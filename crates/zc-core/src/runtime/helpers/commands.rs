//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/commands.ts`: the `/compact`,
//! `/fork` and `/rewind` commands typed into the prompt.
//!
//! `parseCompactCommand` answers `string | undefined | null`: a
//! [`Maybe`](zc_json::Maybe) (`Absent` is `undefined`, `Null` is `null`).

use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::rewind::index::RewindScope;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;

use crate::runtime::types::ParsedRewindCommand;

/// `parseCompactCommand`: `Null` when the input is no `/compact` command, `Absent` for
/// `/compact` without instructions, the instructions otherwise.
pub fn parse_compact_command(input: &str) -> Maybe<String> {
    let trimmed = input.trim_matches(is_js_whitespace);
    if trimmed == "/compact" {
        return Maybe::Absent;
    }
    if let Some(rest) = trimmed.strip_prefix("/compact ") {
        let instructions = rest.trim_matches(is_js_whitespace);
        return if instructions.is_empty() {
            Maybe::Absent
        } else {
            Maybe::Value(instructions.to_string())
        };
    }
    Maybe::Null
}

/// `parseRewindCommand`: the rewind or fork action of a `/fork` or `/rewind` command.
pub fn parse_rewind_command(input: &str) -> Option<ParsedRewindCommand> {
    let trimmed = input.trim_matches(is_js_whitespace);
    if trimmed == "/fork" {
        return Some(ParsedRewindCommand::Fork {
            target_checkpoint_id: None,
        });
    }
    if let Some(rest) = trimmed.strip_prefix("/fork ") {
        let args = rest.trim_matches(is_js_whitespace);
        return Some(parse_fork_command_args(args));
    }
    if trimmed == "/rewind" {
        return Some(ParsedRewindCommand::Status);
    }
    let rest = trimmed.strip_prefix("/rewind ")?;

    let args = rest.trim_matches(is_js_whitespace);
    if args.is_empty() || args == "status" || args == "help" || args == "-h" {
        return Some(ParsedRewindCommand::Status);
    }
    if args == "fork" {
        return Some(ParsedRewindCommand::Fork {
            target_checkpoint_id: None,
        });
    }
    if let Some(fork_args) = args.strip_prefix("fork ") {
        return Some(parse_fork_command_args(
            fork_args.trim_matches(is_js_whitespace),
        ));
    }
    if let Some(cascade_args) = args.strip_prefix("cascade ")
        && let Some(ParsedRewindCommand::Message {
            scope,
            target_message_id,
        }) = parse_message_rewind_args(cascade_args.trim_matches(is_js_whitespace))
    {
        return Some(ParsedRewindCommand::CascadeMessage {
            scope,
            target_message_id,
        });
    }
    if let Some(message_command) = parse_message_rewind_args(args) {
        return Some(message_command);
    }
    if args == "latest" {
        return Some(ParsedRewindCommand::Apply {
            target_checkpoint_id: None,
        });
    }

    Some(ParsedRewindCommand::Apply {
        target_checkpoint_id: Some(args.to_string()),
    })
}

/// `parseMessageRewindArgs`: `<scope> <message id>`.
fn parse_message_rewind_args(args: &str) -> Option<ParsedRewindCommand> {
    let parts: Vec<&str> = args
        .split(is_js_whitespace)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 2 {
        return None;
    }

    let scope = rewind_scope_from_command(parts[0])?;

    Some(ParsedRewindCommand::Message {
        scope,
        target_message_id: MessageId::from(parts[1]),
    })
}

/// `rewindScopeFromCommand`.
fn rewind_scope_from_command(value: &str) -> Option<RewindScope> {
    match value {
        "conversation" | "message" => Some(RewindScope::Conversation),
        "code" | "workspace" => Some(RewindScope::Workspace),
        "both" => Some(RewindScope::Both),
        _ => None,
    }
}

/// `parseForkCommandArgs`.
fn parse_fork_command_args(args: &str) -> ParsedRewindCommand {
    if args.is_empty() || args == "latest" {
        return ParsedRewindCommand::Fork {
            target_checkpoint_id: None,
        };
    }
    ParsedRewindCommand::Fork {
        target_checkpoint_id: Some(args.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn compact_commands() {
        assert_eq!(parse_compact_command("/compact"), Maybe::Absent);
        assert_eq!(
            parse_compact_command("  /compact   keep the plan  "),
            Maybe::Value("keep the plan".to_string())
        );
        assert_eq!(parse_compact_command("/compact    "), Maybe::Absent);
        assert_eq!(parse_compact_command("/compactx"), Maybe::Null);
        assert_eq!(parse_compact_command("hello"), Maybe::Null);
    }

    #[test]
    fn rewind_commands() {
        let cases = [
            ("/fork", Some(r#"{"action":"fork"}"#)),
            ("/fork latest", Some(r#"{"action":"fork"}"#)),
            (
                "/fork  cp_1 ",
                Some(r#"{"action":"fork","targetCheckpointId":"cp_1"}"#),
            ),
            ("/rewind", Some(r#"{"action":"status"}"#)),
            ("/rewind status", Some(r#"{"action":"status"}"#)),
            ("/rewind help", Some(r#"{"action":"status"}"#)),
            ("/rewind -h", Some(r#"{"action":"status"}"#)),
            ("/rewind fork", Some(r#"{"action":"fork"}"#)),
            (
                "/rewind fork cp_2",
                Some(r#"{"action":"fork","targetCheckpointId":"cp_2"}"#),
            ),
            (
                "/rewind cascade message msg_1",
                Some(
                    r#"{"action":"cascade-message","scope":"conversation","targetMessageId":"msg_1"}"#,
                ),
            ),
            (
                "/rewind cascade code msg_2",
                Some(
                    r#"{"action":"cascade-message","scope":"workspace","targetMessageId":"msg_2"}"#,
                ),
            ),
            (
                "/rewind cascade nope msg_3",
                Some(r#"{"action":"apply","targetCheckpointId":"cascade nope msg_3"}"#),
            ),
            (
                "/rewind code  msg_4",
                Some(r#"{"action":"message","scope":"workspace","targetMessageId":"msg_4"}"#),
            ),
            (
                "/rewind both msg_5",
                Some(r#"{"action":"message","scope":"both","targetMessageId":"msg_5"}"#),
            ),
            (
                "/rewind workspace msg_6",
                Some(r#"{"action":"message","scope":"workspace","targetMessageId":"msg_6"}"#),
            ),
            ("/rewind latest", Some(r#"{"action":"apply"}"#)),
            (
                "/rewind cp_9",
                Some(r#"{"action":"apply","targetCheckpointId":"cp_9"}"#),
            ),
            (
                "/rewind a b c",
                Some(r#"{"action":"apply","targetCheckpointId":"a b c"}"#),
            ),
            ("/rewindx", None),
            ("text", None),
        ];
        for (input, expected) in cases {
            let actual = parse_rewind_command(input)
                .map(|command| serde_json::to_string(&command).expect("a command serializes"));
            assert_eq!(actual.as_deref(), expected, "{input}");
        }
    }
}

//! Port of `apps/zcode-cli/packages/cli/src/commands-command.ts` (242 lines): the command
//! `commands [list | inspect <name>]`.
//!
//! Differences from the TypeScript:
//! - The two functions of the bootstrap package the original takes from `deps` or imports late are
//!   the [`CustomCommandsPort`]; [`run_commands_command`] uses the real ones.
//! - `error.stack` of `--verbose` has no counterpart.

use serde_json::{Value, json};
use zc_bootstrap::custom_commands::{
    ListZCodeCustomCommandsOptions, ZCodeCustomCommandInspection, inspect_zcode_custom_command,
    list_zcode_custom_commands,
};
use zc_bootstrap::plugins::ZCodePluginsHost;
use zc_contracts::commands::index::{
    CustomCommandDiagnostic, CustomCommandLoadOutcome, CustomCommandMetadata,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_core::output::format_json;
use zc_json::number::is_js_whitespace;
use zc_shared_types::index::GlobalOptions;

use crate::cli_types::{CliContext, RunDependencies, filled, json_object, report_error};

const COMMANDS_COMMAND_USAGE: &str = "Usage: zcode commands [list|inspect <name>]";

/// `listZCodeCustomCommands` and `inspectZCodeCustomCommand`.
pub trait CustomCommandsPort {
    /// `listZCodeCustomCommands(options)`.
    fn list(
        &self,
        options: &ListZCodeCustomCommandsOptions,
    ) -> Result<CustomCommandLoadOutcome, PortError>;
    /// `inspectZCodeCustomCommand({ ...options, name })`.
    fn inspect(
        &self,
        name: &str,
        options: &ListZCodeCustomCommandsOptions,
    ) -> Result<ZCodeCustomCommandInspection, PortError>;
}

/// The functions of the bootstrap package.
struct BootstrapCustomCommands(ZCodePluginsHost);

impl CustomCommandsPort for BootstrapCustomCommands {
    fn list(
        &self,
        options: &ListZCodeCustomCommandsOptions,
    ) -> Result<CustomCommandLoadOutcome, PortError> {
        list_zcode_custom_commands(options, &self.0)
    }

    fn inspect(
        &self,
        name: &str,
        options: &ListZCodeCustomCommandsOptions,
    ) -> Result<ZCodeCustomCommandInspection, PortError> {
        inspect_zcode_custom_command(name, options, &self.0)
    }
}

/// `runCommandsCommand(ctx, options, deps, args)`: the exit status.
pub fn run_commands_command(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
) -> i32 {
    let port = BootstrapCustomCommands(deps.plugins_host());
    run_commands_command_with(ctx, options, deps, args, &port)
}

/// [`run_commands_command`] with the functions of the bootstrap package given.
pub fn run_commands_command_with(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
    port: &dyn CustomCommandsPort,
) -> i32 {
    let fail_usage = || {
        (ctx.stderr)(&format!("{COMMANDS_COMMAND_USAGE}\n"));
        1
    };
    let cwd = deps.working_directory();
    let list_options = ListZCodeCustomCommandsOptions {
        env: Some(deps.env.clone()),
        working_directory: Some(cwd.clone()),
        ..ListZCodeCustomCommandsOptions::default()
    };
    let text = match args.first().map_or("list", String::as_str) {
        "list" if args.len() > 1 => return fail_usage(),
        "list" => port.list(&list_options).map(|outcome| {
            if options.json {
                format_command_json(&outcome, &cwd)
            } else {
                format_human_command_list(&outcome, options)
            }
        }),
        "inspect" => {
            let [_, name] = args else {
                return fail_usage();
            };
            if name.chars().all(is_js_whitespace) {
                return fail_usage();
            }
            port.inspect(name, &list_options).map(|inspection| {
                if options.json {
                    format_command_inspection_json(&inspection, &cwd)
                } else {
                    format_human_command_inspection(&inspection, options)
                }
            })
        }
        other => {
            (ctx.stderr)(&format!(
                "Unknown commands command: {other}\n{COMMANDS_COMMAND_USAGE}\n"
            ));
            return 1;
        }
    };
    match text {
        Ok(text) => {
            (ctx.stdout)(&text);
            0
        }
        Err(error) => report_error(ctx, &error.message()),
    }
}

fn format_human_command_list(
    outcome: &CustomCommandLoadOutcome,
    options: &GlobalOptions,
) -> String {
    if outcome.commands.is_empty() {
        return "No custom commands found.\n".to_string();
    }
    let mut lines = vec![format!("Custom commands ({})", outcome.commands.len())];
    for command in &outcome.commands {
        let hint = filled(&command.argument_hint).map(|hint| format!(" {hint}"));
        lines.push(format!("- /{}{}", command.name, hint.unwrap_or_default()));
        lines.push(format!("  {}", format_command_description(command)));
        lines.push(format!(
            "  {}/{}: {}",
            command.scope.as_str(),
            command.source.as_str(),
            command.path
        ));
    }
    append_diagnostics(&mut lines, &outcome.diagnostics, options);
    format!("{}\n", lines.join("\n"))
}

fn format_human_command_inspection(
    inspection: &ZCodeCustomCommandInspection,
    options: &GlobalOptions,
) -> String {
    let command = &inspection.command;
    let metadata = &command.metadata;
    let mut lines = vec![
        format!("Command: /{}", metadata.name),
        format!(
            "scope/source: {}/{}",
            metadata.scope.as_str(),
            metadata.source.as_str()
        ),
        format!("path: {}", metadata.path),
        format!("description: {}", metadata.description),
    ];
    lines.extend(filled(&metadata.argument_hint).map(|hint| format!("argumentHint: {hint}")));
    for (name, list) in [
        ("allowedTools", &metadata.allowed_tools),
        ("skills", &metadata.skills),
    ] {
        if !list.is_empty() {
            lines.push(format!("{name}: {}", list.join(", ")));
        }
    }
    lines.extend(filled(&metadata.model).map(|model| format!("model: {model}")));
    let truncated = if command.truncated {
        " (truncated)"
    } else {
        ""
    };
    lines.push(format!(
        "size: {}/{} bytes{truncated}",
        command.bytes_read, command.size_bytes
    ));
    if options.verbose {
        let content = match command.content.as_str() {
            "" => "(empty)",
            content => content,
        };
        lines.extend(["", "Content", content].map(str::to_string));
    }
    append_diagnostics(&mut lines, &inspection.diagnostics, options);
    format!("{}\n", lines.join("\n"))
}

fn format_command_description(command: &CustomCommandMetadata) -> String {
    let suffix = if command.disable_non_interactive {
        " (interactive only)"
    } else {
        ""
    };
    format!("{}{suffix}", command.description)
}

fn append_diagnostics(
    lines: &mut Vec<String>,
    diagnostics: &[CustomCommandDiagnostic],
    options: &GlobalOptions,
) {
    if !options.verbose || diagnostics.is_empty() {
        return;
    }
    lines.push(String::new());
    lines.push(format!("Diagnostics ({})", diagnostics.len()));
    for diagnostic in diagnostics {
        let location = filled(&diagnostic.path).map(|path| format!(" ({path})"));
        lines.push(format!(
            "- [{}] {}: {}{}",
            diagnostic.severity.as_str(),
            diagnostic.code.as_str(),
            diagnostic.message,
            location.unwrap_or_default()
        ));
    }
}

fn format_command_json(outcome: &CustomCommandLoadOutcome, cwd: &str) -> String {
    let commands = outcome.commands.iter().map(format_command_metadata_json);
    format_json(&json!({
        "commands": commands.collect::<Vec<_>>(),
        "cwd": cwd,
        "diagnostics": format_diagnostics_json(&outcome.diagnostics),
        "totalDiscovered": outcome.total_discovered,
    }))
}

fn format_command_inspection_json(inspection: &ZCodeCustomCommandInspection, cwd: &str) -> String {
    let command = &inspection.command;
    format_json(&json!({
        "command": {
            "bytesRead": command.bytes_read,
            "content": command.content,
            "metadata": format_command_metadata_json(&command.metadata),
            "sizeBytes": command.size_bytes,
            "truncated": command.truncated,
        },
        "cwd": cwd,
        "diagnostics": format_diagnostics_json(&inspection.diagnostics),
    }))
}

fn format_command_metadata_json(command: &CustomCommandMetadata) -> Value {
    json_object([
        ("allowedTools", Some(json!(command.allowed_tools))),
        ("description", Some(json!(command.description))),
        (
            "disableNonInteractive",
            Some(json!(command.disable_non_interactive)),
        ),
        ("frontmatterKeys", Some(json!(command.frontmatter_keys))),
        ("name", Some(json!(command.name))),
        ("path", Some(json!(command.path))),
        ("rootPath", Some(json!(command.root_path))),
        ("scope", Some(json!(command.scope))),
        ("skills", Some(json!(command.skills))),
        ("source", Some(json!(command.source))),
        (
            "argumentHint",
            filled(&command.argument_hint).map(Value::from),
        ),
        ("model", filled(&command.model).map(Value::from)),
    ])
}

fn format_diagnostics_json(diagnostics: &[CustomCommandDiagnostic]) -> Vec<Value> {
    let diagnostics = diagnostics.iter().map(|diagnostic| {
        json_object([
            ("code", Some(json!(diagnostic.code))),
            ("message", Some(json!(diagnostic.message))),
            (
                "commandName",
                filled(&diagnostic.command_name).map(Value::from),
            ),
            ("path", filled(&diagnostic.path).map(Value::from)),
            ("severity", Some(json!(diagnostic.severity))),
        ])
    });
    diagnostics.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills_command::tests::{Recorded, check_rows};

    impl CustomCommandsPort for Recorded {
        fn list(
            &self,
            options: &ListZCodeCustomCommandsOptions,
        ) -> Result<CustomCommandLoadOutcome, PortError> {
            let input = json!({ "workingDirectory": options.working_directory });
            self.answer("list", input)
        }

        fn inspect(
            &self,
            name: &str,
            options: &ListZCodeCustomCommandsOptions,
        ) -> Result<ZCodeCustomCommandInspection, PortError> {
            let input = json!({ "name": name, "workingDirectory": options.working_directory });
            let answer: Value = self.answer("inspect", input)?;
            Ok(ZCodeCustomCommandInspection {
                command: serde_json::from_value(answer["command"].clone()).expect("a command"),
                diagnostics: serde_json::from_value(answer["diagnostics"].clone()).expect("a list"),
            })
        }
    }

    #[test]
    fn the_recorded_command_lines_answer_as_the_original() {
        check_rows("commands", |ctx, options, deps, args, recorded| {
            run_commands_command_with(ctx, options, deps, args, recorded)
        });
    }
}

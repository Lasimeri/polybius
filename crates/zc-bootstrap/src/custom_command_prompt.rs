//! Port of `apps/zcode-cli/packages/bootstrap/src/custom-command-prompt.ts` (46 lines): the
//! prompt a custom command stands for.
//!
//! Its rows are in lanes/t23/custom_commands_probe.out (steps `prompt`); the test of
//! custom_commands.rs runs them.

use zc_contracts::commands::index::expand_custom_command_prompt;
use zc_contracts::interfaces::session_port::PortError;
use zc_json::number::is_js_whitespace;

use crate::custom_commands::{ListZCodeCustomCommandsOptions, load_zcode_custom_command};
use crate::plugins::ZCodePluginsHost;
use crate::slash_command_surface::is_reserved_zcode_slash_command_name;

/// The prompt of the custom command `input` calls; `None` when it calls none, or none that is
/// there. A name of a built-in command counts as not there, so that no file takes its place.
///
/// Only the text is written: a shell block becomes an instruction to the model.
pub fn resolve_zcode_custom_command_prompt(
    input: &str,
    options: &ListZCodeCustomCommandsOptions,
    host: &ZCodePluginsHost,
) -> Result<Option<String>, PortError> {
    let Some((name, args)) = parse_invocation(input) else {
        return Ok(None);
    };
    if is_reserved_zcode_slash_command_name(&name) {
        return Ok(None);
    }
    match load_zcode_custom_command(&name, options, host) {
        Ok(command) => Ok(Some(expand_custom_command_prompt(args, &command).prompt)),
        Err(error) if is_not_found(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// `/not found/i` on the text of the error.
fn is_not_found(error: &PortError) -> bool {
    error.message().to_ascii_lowercase().contains("not found")
}

/// `/<name>` and the text after it.
fn parse_invocation(input: &str) -> Option<(String, &str)> {
    let call = input.trim_matches(is_js_whitespace).strip_prefix('/')?;
    let (name, args) = call.split_once(is_js_whitespace).unwrap_or((call, ""));
    (!name.is_empty()).then(|| (name.to_lowercase(), args.trim_matches(is_js_whitespace)))
}

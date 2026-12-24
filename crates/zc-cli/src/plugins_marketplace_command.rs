//! Port of `apps/zcode-cli/packages/cli/src/plugins-marketplace-command.ts` (101 lines): the
//! commands `plugins marketplace add | list | remove | update`.
//!
//! Its rows are in lanes/t23/plugins_command_probe.out; the test of plugins_command.rs runs them.

use serde_json::{Value, json};
use zc_core::output::format_json;
use zc_shared_types::index::GlobalOptions;

use crate::cli_types::{CliContext, RunDependencies};
use crate::plugins_command_format::{
    format_diagnostic_json, format_diagnostic_lines, format_human_marketplace_list,
    format_marketplace_json, plugin_count, write_warnings,
};
use crate::plugins_command_shared::{
    PluginsCommandError, PluginsCommandFlags, PluginsPort, base_options, has_errors, js_trim,
    require_one, resolve_scope, usage_error,
};

/// `runMarketplaceCommand(ctx, options, deps, flags, args)`: the exit status.
pub fn run_marketplace_command(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    flags: &PluginsCommandFlags,
    args: &[String],
    port: &dyn PluginsPort,
) -> Result<i32, PluginsCommandError> {
    let (action, rest) = match args {
        [action, rest @ ..] => (action.as_str(), rest),
        [] => ("", args),
    };
    let base = base_options(deps);
    match action {
        "add" => {
            // There is one set of marketplaces for the whole machine: the scope is only checked.
            resolve_scope(flags.scope.as_deref())?;
            let summary = port.add_marketplace(require_one(rest)?, &flags.sparse, &base)?;
            (ctx.stdout)(&if options.json {
                format_json(&format_marketplace_json(&summary))
            } else {
                let count = plugin_count(&summary);
                format!("Added marketplace {} ({count} plugins)\n", summary.id)
            });
            Ok(0)
        }
        "list" => {
            if !rest.is_empty() {
                return usage_error("");
            }
            let marketplaces = port.overview(&base)?.marketplaces;
            (ctx.stdout)(&if options.json {
                format_json(&marketplaces.iter().map(format_marketplace_json).collect())
            } else {
                format_human_marketplace_list(&marketplaces)
            });
            Ok(0)
        }
        "remove" => {
            let marketplace = require_one(rest)?;
            port.remove_marketplace(marketplace, &base)?;
            (ctx.stdout)(&if options.json {
                format_json(&json!({ "marketplace": marketplace, "removed": true }))
            } else {
                format!("Removed marketplace {marketplace}\n")
            });
            Ok(0)
        }
        "update" => {
            if rest.len() > 1 {
                return usage_error("");
            }
            let marketplace = rest.first().map(|name| js_trim(name));
            let marketplace = marketplace.filter(|name| !name.is_empty());
            let result = port.update_marketplace(marketplace, &base)?;
            let failed = has_errors(&result.diagnostics);
            if options.json {
                let marketplaces = result.marketplaces.iter().map(format_marketplace_json);
                let diagnostics = result.diagnostics.iter().map(format_diagnostic_json);
                (ctx.stdout)(&format_json(&json!({
                    "ok": !failed,
                    "marketplaces": marketplaces.collect::<Value>(),
                    "diagnostics": diagnostics.collect::<Value>(),
                })));
                return Ok(i32::from(failed));
            }
            for summary in &result.marketplaces {
                (ctx.stdout)(&format!(
                    "Updated marketplace {} ({} plugins)\n",
                    summary.id,
                    plugin_count(summary)
                ));
            }
            if failed {
                (ctx.stderr)(&format!(
                    "Marketplace update failed\n{}",
                    format_diagnostic_lines(&result.diagnostics)
                ));
                return Ok(1);
            }
            write_warnings(ctx, &result.diagnostics);
            Ok(0)
        }
        "" => usage_error("Missing marketplace command"),
        action => usage_error(format!("Unknown marketplace command: {action}")),
    }
}

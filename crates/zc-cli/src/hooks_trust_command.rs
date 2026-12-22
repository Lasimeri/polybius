//! Port of `apps/zcode-cli/packages/cli/src/hooks-trust-command.ts` (199 lines): the command
//! `hooks trust status | review | grant | revoke`.
//!
//! Differences from the TypeScript: the three functions of the bootstrap package the original
//! takes from `deps` or imports late are the [`HooksTrustPort`]; [`run_hooks_command`] uses the
//! real ones.

use serde_json::json;
use zc_bootstrap::workspace_hook_trust_cli::{
    WorkspaceHookTrustCliStatus, WorkspaceHookTrustCliTarget, WorkspaceHookTrustGrant,
    WorkspaceHookTrustRevoke, grant_workspace_hook_trust, inspect_workspace_hook_trust,
    revoke_workspace_hook_trust_cli,
};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::{quote, to_string_pretty};

use crate::arguments::{OptionKind, OptionSpec, ParsedGlobalArgs, parse_args, spec};
use crate::cli_types::{CliContext, RunDependencies};
use crate::cwd::resolve_path;

const USAGE: &str = "Usage:
  zcode hooks trust status [--workspace <path-or-identity>] [--json]
  zcode hooks trust review [--workspace <path-or-identity>] [--json]
  zcode hooks trust grant --workspace <path-or-identity> --hook-digest <sha256> [--hook-digest <sha256> ...]
  zcode hooks trust grant --workspace <path-or-identity> --all-current --bundle-digest <sha256>
  zcode hooks trust revoke --workspace <path-or-identity> [--hook-digest <sha256> ... | --all]
";

/// The options of `parseTrustArgs`.
const OPTIONS: &[OptionSpec] = &[
    spec("workspace", None, OptionKind::String),
    spec("hook-digest", None, OptionKind::Strings),
    spec("all-current", None, OptionKind::Boolean),
    spec("bundle-digest", None, OptionKind::String),
    spec("all", None, OptionKind::Boolean),
    spec("json", None, OptionKind::Boolean),
    spec("help", Some('h'), OptionKind::Boolean),
];

type TrustResult = Result<WorkspaceHookTrustCliStatus, String>;

/// `inspectWorkspaceHookTrust`, `grantWorkspaceHookTrust`, `revokeWorkspaceHookTrustCli`.
pub trait HooksTrustPort {
    /// `inspectWorkspaceHookTrust(target)`.
    fn inspect(&self, target: &WorkspaceHookTrustCliTarget) -> TrustResult;
    /// `grantWorkspaceHookTrust({ ...target, ...grant })`.
    fn grant(
        &self,
        target: &WorkspaceHookTrustCliTarget,
        grant: &WorkspaceHookTrustGrant,
    ) -> TrustResult;
    /// `revokeWorkspaceHookTrustCli({ ...target, ...revoke })`.
    fn revoke(
        &self,
        target: &WorkspaceHookTrustCliTarget,
        revoke: &WorkspaceHookTrustRevoke,
    ) -> TrustResult;
}

/// The functions of the bootstrap package.
struct BootstrapHooksTrust;

impl HooksTrustPort for BootstrapHooksTrust {
    fn inspect(&self, target: &WorkspaceHookTrustCliTarget) -> TrustResult {
        inspect_workspace_hook_trust(target)
    }

    fn grant(
        &self,
        target: &WorkspaceHookTrustCliTarget,
        grant: &WorkspaceHookTrustGrant,
    ) -> TrustResult {
        grant_workspace_hook_trust(target, grant)
    }

    fn revoke(
        &self,
        target: &WorkspaceHookTrustCliTarget,
        revoke: &WorkspaceHookTrustRevoke,
    ) -> TrustResult {
        revoke_workspace_hook_trust_cli(target, revoke)
    }
}

/// `runHooksCommand(ctx, deps, version)`: the exit status.
pub fn run_hooks_command(ctx: &CliContext, deps: &RunDependencies, version: &str) -> i32 {
    run_hooks_command_with(ctx, deps, version, &BootstrapHooksTrust)
}

/// [`run_hooks_command`] with the trust functions given.
pub fn run_hooks_command_with(
    ctx: &CliContext,
    deps: &RunDependencies,
    version: &str,
    port: &dyn HooksTrustPort,
) -> i32 {
    let fail = |message: &str| {
        (ctx.stderr)(&format!("{message}\n{USAGE}"));
        1
    };
    let command = ctx.argv.get(1).map(String::as_str);
    if command != Some("trust") {
        return fail(&format!(
            "Unknown hooks command: {}",
            command.unwrap_or_default()
        ));
    }
    let parsed = match parse_args(OPTIONS, &ctx.argv[2..]) {
        Ok(parsed) => parsed,
        Err(message) => return fail(&message),
    };
    if parsed.flag("help") {
        (ctx.stdout)(USAGE);
        return 0;
    }
    let action = parsed.positionals.first().map_or("status", String::as_str);
    if !matches!(action, "status" | "review" | "grant" | "revoke") || parsed.positionals.len() > 1 {
        return fail(&format!("Unknown hooks trust command: {action}"));
    }
    let target = resolve_target(parsed.text("workspace"), deps);
    match execute(action, &parsed, &target, version, port) {
        Ok(status) => {
            let text = if parsed.flag("json") {
                format!("{}\n", to_string_pretty(&json!(status), 2))
            } else {
                format_human(&status, action)
            };
            (ctx.stdout)(&text);
            0
        }
        Err(reason_code) => {
            if parsed.flag("json") {
                let refused = json!({"accepted": false, "reasonCode": reason_code});
                (ctx.stdout)(&format!("{}\n", to_string_pretty(&refused, 2)));
            } else {
                (ctx.stderr)(&format!("Error: {reason_code}\n"));
            }
            1
        }
    }
}

fn execute(
    action: &str,
    parsed: &ParsedGlobalArgs,
    target: &WorkspaceHookTrustCliTarget,
    version: &str,
    port: &dyn HooksTrustPort,
) -> TrustResult {
    let hook_declaration_digests = parsed.texts("hook-digest").map(<[String]>::to_vec);
    match action {
        "grant" => port.grant(
            target,
            &WorkspaceHookTrustGrant {
                hook_declaration_digests,
                all_current: parsed.flag("all-current"),
                bundle_digest: parsed.text("bundle-digest").map(str::to_string),
                app_version: Some(version.to_string()),
            },
        ),
        "revoke" => port.revoke(
            target,
            &WorkspaceHookTrustRevoke {
                hook_declaration_digests,
                all: parsed.flag("all"),
            },
        ),
        _ => port.inspect(target),
    }
}

/// `resolveTarget(value, cwd, userConfigPath)`: a path relative to the working directory, or an
/// identity such as `remote:box`.
fn resolve_target(value: Option<&str>, deps: &RunDependencies) -> WorkspaceHookTrustCliTarget {
    let cwd = deps.working_directory();
    let selected = value
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty());
    let identity = selected.filter(|value| looks_like_workspace_identity(value));
    WorkspaceHookTrustCliTarget {
        workspace_path: match (identity, selected) {
            (None, Some(selected)) => resolve_path(&cwd, selected),
            _ => resolve_path(&cwd, ""),
        },
        workspace_identity: identity.map(str::to_string),
        user_config_path: deps.user_config_path.clone(),
        home: deps.home.clone(),
    }
}

/// `looksLikeWorkspaceIdentity(value)`.
fn looks_like_workspace_identity(value: &str) -> bool {
    ["local:", "remote:", "ssh:", "container:", "wsl:"]
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

/// `formatHuman(status, action)`.
fn format_human(status: &WorkspaceHookTrustCliStatus, action: &str) -> String {
    let mut lines = vec![
        format!("Workspace Hook Trust ({action})"),
        format!("workspace: {}", status.workspace_identity),
        format!("path: {}", status.workspace_path),
        format!(
            "bundle: {}",
            status.bundle_digest.as_deref().unwrap_or("none")
        ),
        format!("state: {}", status.reason_code),
    ];
    if status.items.is_empty() {
        lines.push("No Workspace Hook declarations found.".to_string());
    }
    for (index, item) in status.items.iter().enumerate() {
        let enabled = if item.configured_enabled {
            "enabled"
        } else {
            "disabled"
        };
        let matcher = item
            .matcher
            .as_deref()
            .filter(|matcher| !matcher.is_empty())
            .map(|matcher| format!(" / {matcher}"))
            .unwrap_or_default();
        // The names of the event's variants are the wire texts.
        lines.push(format!(
            "{}. [{}] [{enabled}] {:?}{matcher}",
            index + 1,
            item.trust_state.as_str(),
            item.event
        ));
        lines.push(format!("   {}", item.display_command));
        lines.push(format!("   source: {}", item.source_path));
        lines.push(format!("   digest: {}", item.hook_declaration_digest));
    }
    let bundle = status
        .bundle_digest
        .as_deref()
        .filter(|digest| !digest.is_empty());
    if let ("workspace_hooks_pending_trust", Some(bundle)) = (status.reason_code.as_str(), bundle) {
        let grant = format!(
            "  zcode hooks trust grant --workspace {}",
            quote(&status.workspace_identity)
        );
        lines.push("Pretrust exact declarations with:".to_string());
        lines.push(format!("{grant} --hook-digest <sha256>"));
        lines.push(
            "Or trust every currently enabled declaration in this exact bundle with:".to_string(),
        );
        lines.push(format!("{grant} --all-current --bundle-digest {bundle}"));
    }
    if status.reason_code == "workspace_hooks_trust_store_corrupt" {
        // Grant and revoke are refused for a corrupt store: the way out is the file itself.
        lines.extend(
            [
                "The persistent trust store is corrupt; grant/revoke are rejected until it is fixed.",
                "The corrupted file was moved aside as workspace-hook-trust-v1.json.corrupt-<timestamp>.",
                "Recovery: restore it from backup, or remove the leftover *.corrupt-* file so a fresh store is created, then re-run grant.",
            ]
            .map(str::to_string),
        );
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value};
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    /// Answers with the fixed status of a row and keeps the call it got.
    struct Fixed {
        answer: TrustResult,
        call: RefCell<Value>,
    }

    impl Fixed {
        fn answer(
            &self,
            name: &str,
            target: &WorkspaceHookTrustCliTarget,
            more: Vec<(&str, Value)>,
        ) -> TrustResult {
            let mut input = Map::new();
            input.insert("workspacePath".to_string(), json!(target.workspace_path));
            if let Some(identity) = &target.workspace_identity {
                input.insert("workspaceIdentity".to_string(), json!(identity));
            }
            for (key, value) in more {
                if !value.is_null() {
                    input.insert(key.to_string(), value);
                }
            }
            *self.call.borrow_mut() = json!([name, input]);
            self.answer.clone()
        }
    }

    impl HooksTrustPort for Fixed {
        fn inspect(&self, target: &WorkspaceHookTrustCliTarget) -> TrustResult {
            self.answer("inspect", target, Vec::new())
        }

        fn grant(
            &self,
            target: &WorkspaceHookTrustCliTarget,
            grant: &WorkspaceHookTrustGrant,
        ) -> TrustResult {
            let more = vec![
                (
                    "hookDeclarationDigests",
                    json!(grant.hook_declaration_digests),
                ),
                ("allCurrent", json!(grant.all_current)),
                ("bundleDigest", json!(grant.bundle_digest)),
                ("appVersion", json!(grant.app_version)),
            ];
            self.answer("grant", target, more)
        }

        fn revoke(
            &self,
            target: &WorkspaceHookTrustCliTarget,
            revoke: &WorkspaceHookTrustRevoke,
        ) -> TrustResult {
            let more = vec![
                (
                    "hookDeclarationDigests",
                    json!(revoke.hook_declaration_digests),
                ),
                ("all", json!(revoke.all)),
            ];
            self.answer("revoke", target, more)
        }
    }

    /// Every row of lanes/t23/hooks_command_probe.out.
    #[test]
    fn the_recorded_command_lines_answer_as_the_original() {
        let mut lines = include_str!("../../../lanes/t23/hooks_command_probe.out").lines();
        let answers: Value = serde_json::from_str(lines.next().expect("answers")).expect("JSON");
        let mut rows = 0;
        for line in lines {
            rows += 1;
            let row: Value = serde_json::from_str(line).expect("a row");
            let answer = row["answer"].as_str().expect("an answer");
            let port = Fixed {
                answer: match answers.get(answer) {
                    Some(status) => Ok(serde_json::from_value(status.clone()).expect("a status")),
                    None => Err("workspace_hooks_bundle_changed".to_string()),
                },
                call: RefCell::new(Value::Null),
            };
            let written = [(); 2].map(|()| Arc::new(Mutex::new(String::new())));
            let [stdout, stderr] = written.clone().map(|text| {
                let write: crate::headless_workflow::HeadlessWrite =
                    Arc::new(move |more: &str| text.lock().unwrap().push_str(more));
                write
            });
            let ctx = CliContext {
                argv: serde_json::from_value(row["argv"].clone()).expect("argv"),
                stdout,
                stdout_is_tty: false,
                stderr,
            };
            let deps = RunDependencies {
                cwd: Some("/w/project".to_string()),
                ..RunDependencies::default()
            };
            let exit = run_hooks_command_with(&ctx, &deps, "9.8.7", &port);
            let [stdout, stderr] = written.map(|text| text.lock().unwrap().clone());
            let actual = json!({
                "argv": row["argv"], "answer": answer, "exit": exit,
                "stdout": stdout, "stderr": stderr, "call": port.call.into_inner(),
            });
            assert_eq!(actual.to_string(), row.to_string());
        }
        assert_eq!(rows, 31);
    }
}

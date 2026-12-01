//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-command-permission-policy.ts`:
//! how permission rules apply to a Bash command (every sub-command that is not read-only must
//! be covered by an allow rule), and the rules an approval offers to remember (stable command
//! prefixes such as `npm run build:*`).
//!
//! The command registry is `generated::bash_command_registry` (the original's table, embedded);
//! its rows are pinned by the registry table of the tests (lanes/t2/registry_probe.ts).

use serde_json::Value;
use zc_contracts::interfaces::permission_port::{
    PermissionRuleBehavior, PermissionRuleValue, PermissionUpdate, PermissionUpdateType,
};

use super::bash_command_parser::{
    BashCommandAnalysis, BashCommandInvocation, analyze_bash_command,
    is_bash_command_permission_safe,
};
use super::bash_command_rule_evaluator::{BashRuleEvaluationInput, evaluate_bash_rules};
use super::bash_git_runtime_safety::BashReadonlyRuntimeContext;
use super::bash_readonly_policy_callbacks::js_test;
use super::bash_semantics::is_runtime_read_only_bash_command;
use super::generated::bash_command_registry::{
    BashCommandRegistryNode, bash_command_registry_node,
};
use crate::tool::types::{ToolPermissionRulePolicy, ToolRuntimePermissionCapabilityContext};

const MAX_SUGGESTED_RULES: usize = 5;
const ARG_IS_COMMAND: u32 = 1;
const ARG_IS_MODULE: u32 = 2;
const HIGH_RISK_ROOT_COMMANDS: [&str; 16] = [
    "bash",
    "chgrp",
    "chmod",
    "chown",
    "cmd",
    "dd",
    "fish",
    "mkfs",
    "mount",
    "powershell",
    "pwsh",
    "rm",
    "rmdir",
    "sh",
    "umount",
    "zsh",
];

/// `WRAPPER_OPTIONS_WITH_VALUES[name]`.
fn wrapper_options_with_values(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "command" | "nohup" => &[],
        "env" => &[
            "-C",
            "-S",
            "-u",
            "--argv0",
            "--chdir",
            "--split-string",
            "--unset",
        ],
        "sudo" => &[
            "-C",
            "-D",
            "-R",
            "-T",
            "-a",
            "-c",
            "-g",
            "-h",
            "-p",
            "-r",
            "-t",
            "-u",
            "--askpass",
            "--chdir",
            "--chroot",
            "--close-from",
            "--group",
            "--host",
            "--prompt",
            "--role",
            "--type",
            "--user",
        ],
        "time" => &["-f", "-o", "--format", "--output"],
        _ => return None,
    })
}

const WRAPPER_OPTIONS: [&str; 4] = ["-p", "-v", "-V", "--ignore-environment"];
const TARGET_ACTIONS: [&str; 2] = ["just", "make"];
const PYTHON_EXECUTABLES: [&str; 3] = ["python", "python3", "py"];

fn script_actions(executable: &str) -> Option<&'static [&'static str]> {
    Some(match executable {
        "bun" | "pnpm" | "yarn" => &["run"],
        "deno" => &["task"],
        "npm" => &["run", "run-script"],
        _ => return None,
    })
}

/// `FAMILY_DEPTH_OVERRIDES[executable]?.[action] ?? [executable]?.["*"]`.
fn family_depth(executable: &str, action: &str) -> Option<usize> {
    match (executable, action) {
        ("aws" | "az", _) => Some(2),
        ("docker", "compose") => Some(2),
        ("gcloud", _) => Some(3),
        ("kubectl", "config") => Some(2),
        _ => None,
    }
}

/// The policy of one Bash call (`ToolPermissionRulePolicy`).
#[derive(Debug, Clone, PartialEq)]
pub struct BashPermissionRulePolicy {
    all_subject_groups: Vec<Vec<String>>,
    exact_commands: Vec<String>,
    required_subject_groups: Vec<Vec<String>>,
    safe: bool,
    suggested_permission_updates: Vec<PermissionUpdate>,
}

impl ToolPermissionRulePolicy for BashPermissionRulePolicy {
    fn evaluate_rules(
        &self,
        behavior: PermissionRuleBehavior,
        rules: &[PermissionRuleValue],
    ) -> bool {
        evaluate_bash_rules(&BashRuleEvaluationInput {
            all_subject_groups: &self.all_subject_groups,
            behavior,
            exact_commands: &self.exact_commands,
            required_subject_groups: &self.required_subject_groups,
            rules,
            safe: self.safe,
        })
    }

    fn suggested_permission_updates(&self) -> Vec<PermissionUpdate> {
        self.suggested_permission_updates.clone()
    }
}

/// `resolveBashPermissionRulePolicy`: `None` when the input has no string `command`.
pub fn resolve_bash_permission_rule_policy(
    input: &Value,
    context: Option<&ToolRuntimePermissionCapabilityContext>,
) -> Option<BashPermissionRulePolicy> {
    let command = input.as_object()?.get("command")?.as_str()?;
    Some(create_bash_permission_rule_policy(command, context))
}

/// `createBashPermissionRulePolicy`.
pub fn create_bash_permission_rule_policy(
    command: &str,
    context: Option<&ToolRuntimePermissionCapabilityContext>,
) -> BashPermissionRulePolicy {
    let raw_command = command
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_string();
    let exact_commands = if command == raw_command {
        vec![raw_command.clone()]
    } else {
        vec![command.to_string(), raw_command.clone()]
    };
    let analysis = analyze_bash_command(command);
    let safe = is_analysis_safe_for_prefix(&analysis);
    let runtime = context.map(|context| BashReadonlyRuntimeContext {
        working_directory: context.working_directory.clone(),
        workspace_root: context.workspace_root.clone(),
    });
    let all_subject_groups: Vec<Vec<String>> = if safe {
        analysis
            .commands
            .iter()
            .map(build_invocation_rule_subjects)
            .collect()
    } else {
        Vec::new()
    };
    let required_commands: Vec<&BashCommandInvocation> = if safe {
        analysis
            .commands
            .iter()
            .filter(|invocation| {
                !is_runtime_read_only_bash_command(&invocation.command_text, runtime.as_ref())
            })
            .collect()
    } else {
        Vec::new()
    };
    let required_subject_groups = required_commands
        .iter()
        .map(|invocation| build_invocation_rule_subjects(invocation))
        .collect();
    let suggested_permission_updates =
        build_suggested_updates(&raw_command, safe, &required_commands);
    BashPermissionRulePolicy {
        all_subject_groups,
        exact_commands,
        required_subject_groups,
        safe,
        suggested_permission_updates,
    }
}

/// The raw subject, plus the stable prefix the same resolver saves rules under (a rule saved
/// as `pnpm run lint:*` must match the next `pnpm --dir x run lint` too).
fn build_invocation_rule_subjects(invocation: &BashCommandInvocation) -> Vec<String> {
    let raw_subject = normalize_invocation(invocation);
    match resolve_stable_command_prefix(invocation) {
        Some(stable) if stable != raw_subject => vec![raw_subject, stable],
        _ => vec![raw_subject],
    }
}

fn build_suggested_updates(
    raw_command: &str,
    safe: bool,
    required_commands: &[&BashCommandInvocation],
) -> Vec<PermissionUpdate> {
    if raw_command.is_empty() {
        return Vec::new();
    }
    if !safe || required_commands.is_empty() || required_commands.len() > MAX_SUGGESTED_RULES {
        return exact_update(raw_command);
    }
    let mut rules: Vec<PermissionRuleValue> = Vec::new();
    for invocation in required_commands {
        let Some(prefix) = resolve_stable_command_prefix(invocation) else {
            return exact_update(raw_command);
        };
        let rule_content = format!("{prefix}:*");
        if rules
            .iter()
            .any(|rule| rule.rule_content.as_deref() == Some(rule_content.as_str()))
        {
            continue;
        }
        rules.push(PermissionRuleValue {
            tool_name: "Bash".to_string(),
            rule_content: Some(rule_content),
        });
    }
    if rules.is_empty() || rules.len() > MAX_SUGGESTED_RULES {
        return exact_update(raw_command);
    }
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules,
    }]
}

fn exact_update(raw_command: &str) -> Vec<PermissionUpdate> {
    vec![PermissionUpdate {
        type_: PermissionUpdateType::AddRules,
        behavior: PermissionRuleBehavior::Allow,
        rules: vec![PermissionRuleValue {
            tool_name: "Bash".to_string(),
            rule_content: Some(raw_command.to_string()),
        }],
    }]
}

fn is_analysis_safe_for_prefix(analysis: &BashCommandAnalysis) -> bool {
    is_bash_command_permission_safe(analysis)
        && !analysis.has_redirects
        && !analysis.commands.is_empty()
        && analysis.commands.iter().all(|invocation| {
            !invocation.has_redirects
                && !invocation.has_dynamic_words
                && static_assignment_tokens(invocation).is_some()
        })
}

fn normalize_invocation(invocation: &BashCommandInvocation) -> String {
    let mut words = static_assignment_tokens(invocation).unwrap_or_default();
    words.extend(invocation.argv.iter().cloned());
    words.join(" ")
}

fn resolve_stable_command_prefix(invocation: &BashCommandInvocation) -> Option<String> {
    let assignments = static_assignment_tokens(invocation)?;
    if invocation.argv.is_empty() {
        return None;
    }
    let unwrapped = unwrap_command(&invocation.argv)?;
    let executable_name = executable_basename(&unwrapped.executable);
    if HIGH_RISK_ROOT_COMMANDS.contains(&executable_name.as_str()) {
        return None;
    }
    let mut prefix: Vec<String> = assignments;
    prefix.extend(unwrapped.prefix);
    prefix.push(unwrapped.executable.clone());
    let remaining = &invocation.argv[unwrapped.next_index.min(invocation.argv.len())..];
    if let Some(direct) = resolve_depth_override(&executable_name, remaining) {
        prefix.extend(direct);
        return serialize_prefix(&prefix);
    }
    let mut node = bash_command_registry_node(&executable_name)?;
    if let Some(override_) = resolve_depth_override(
        &executable_name,
        skip_leading_known_options(node, remaining),
    ) {
        prefix.extend(override_);
        return serialize_prefix(&prefix);
    }
    let mut index = 0;
    let mut matched_action = false;
    while index < remaining.len() {
        if let Some(option_end) = skip_known_option(node, remaining, index) {
            index = option_end;
            continue;
        }
        let token = &remaining[index];
        if let Some(child) = node
            .children
            .iter()
            .find(|candidate| candidate.names.contains(token))
        {
            prefix.push(token.clone());
            matched_action = true;
            node = child;
            index += 1;
            continue;
        }
        if node.flags & (ARG_IS_COMMAND | ARG_IS_MODULE) != 0 && !looks_like_path_or_url(token) {
            prefix.push(token.clone());
            matched_action = true;
        }
        break;
    }
    if matched_action {
        serialize_prefix(&prefix)
    } else {
        None
    }
}

fn skip_leading_known_options<'a>(
    node: &BashCommandRegistryNode,
    args: &'a [String],
) -> &'a [String] {
    let mut index = 0;
    while index < args.len() {
        let Some(option_end) = skip_known_option(node, args, index) else {
            break;
        };
        index = option_end;
    }
    &args[index.min(args.len())..]
}

struct UnwrappedCommand {
    executable: String,
    next_index: usize,
    prefix: Vec<String>,
}

/// The executable behind up to two wrappers (`env`, `sudo`, `time`, `command`, `nohup`) with
/// their options and assignments.
fn unwrap_command(argv: &[String]) -> Option<UnwrappedCommand> {
    let mut prefix: Vec<String> = Vec::new();
    let mut index = 0;
    let mut wrapper_depth = 0;
    while index < argv.len() {
        let token = &argv[index];
        let name = executable_basename(token);
        let Some(options_with_values) = wrapper_options_with_values(&name) else {
            return Some(UnwrappedCommand {
                executable: token.clone(),
                next_index: index + 1,
                prefix,
            });
        };
        wrapper_depth += 1;
        if wrapper_depth > 2 {
            return None;
        }
        prefix.push(token.clone());
        index += 1;
        while index < argv.len() {
            let wrapper_token = &argv[index];
            if name == "env" && is_static_assignment_token(wrapper_token) {
                prefix.push(wrapper_token.clone());
                index += 1;
                continue;
            }
            let option_name = match wrapper_token.find('=') {
                Some(equals) => &wrapper_token[..equals],
                None => wrapper_token.as_str(),
            };
            if options_with_values.contains(&option_name) {
                index += if wrapper_token.contains('=') { 1 } else { 2 };
                continue;
            }
            if WRAPPER_OPTIONS.contains(&option_name) || wrapper_token.starts_with('-') {
                index += 1;
                continue;
            }
            break;
        }
    }
    None
}

fn resolve_depth_override(executable_name: &str, args: &[String]) -> Option<Vec<String>> {
    let first = args.first().map(String::as_str);
    let second = args.get(1).map(String::as_str);
    if PYTHON_EXECUTABLES.contains(&executable_name)
        && first == Some("-m")
        && is_stable_action_token(second)
    {
        return Some(args[..2].to_vec());
    }
    if let Some(actions) = script_actions(executable_name)
        && actions.contains(&first.unwrap_or(""))
        && is_stable_action_token(second)
    {
        return Some(args[..2].to_vec());
    }
    if TARGET_ACTIONS.contains(&executable_name) && is_stable_action_token(first) {
        return Some(args[..1].to_vec());
    }
    let depth = family_depth(executable_name, first.unwrap_or(""))?;
    if args.len() >= depth {
        let action = &args[..depth];
        if action
            .iter()
            .all(|token| is_stable_action_token(Some(token)))
        {
            return Some(action.to_vec());
        }
    }
    None
}

fn skip_known_option(
    node: &BashCommandRegistryNode,
    args: &[String],
    index: usize,
) -> Option<usize> {
    let token = &args[index];
    if !token.starts_with('-') || token == "-" {
        return None;
    }
    if token == "--" {
        return Some(index + 1);
    }
    let option_name = match token.find('=') {
        Some(equals) => &token[..equals],
        None => token.as_str(),
    };
    let option = node
        .options
        .iter()
        .find(|candidate| candidate.names.iter().any(|name| name == option_name))?;
    Some(
        index
            + if option.takes_value && !token.contains('=') {
                2
            } else {
                1
            },
    )
}

/// `NAME=value` words of the assignments in front of the command, when every one is static.
fn static_assignment_tokens(invocation: &BashCommandInvocation) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    for assignment in &invocation.env_assignments {
        let name = assignment.name.as_deref().filter(|name| !name.is_empty())?;
        let value = assignment.value.as_deref()?;
        let token = format!("{name}={value}");
        if !is_static_assignment_token(&token) {
            return None;
        }
        tokens.push(token);
    }
    Some(tokens)
}

fn is_static_assignment_token(token: &str) -> bool {
    js_test("^[A-Za-z_][A-Za-z0-9_]*=[A-Za-z0-9_./:@,+-]*$", token)
}

fn is_stable_action_token(token: Option<&str>) -> bool {
    token.is_some_and(|token| {
        !token.is_empty()
            && !token.starts_with('-')
            && !looks_like_path_or_url(token)
            && !js_test(r"\s", token)
    })
}

fn looks_like_path_or_url(token: &str) -> bool {
    token.contains("://")
        || token.starts_with("./")
        || token.starts_with("../")
        || token.starts_with('/')
        || token.starts_with('~')
        || js_test(r"^[A-Za-z]:[\\/]", token)
}

fn serialize_prefix(tokens: &[String]) -> Option<String> {
    if tokens.len() < 2
        || tokens
            .iter()
            .any(|token| token.is_empty() || js_test(r"\s", token))
    {
        return None;
    }
    Some(tokens.join(" "))
}

/// `executableBasename`: the last path segment (either slash), lowercased.
fn executable_basename(token: &str) -> String {
    let normalized = token.replace('\\', "/");
    normalized.rsplit('/').next().unwrap_or("").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_contents(policy: &BashPermissionRulePolicy) -> Vec<String> {
        policy
            .suggested_permission_updates()
            .iter()
            .flat_map(|update| update.rules.iter())
            .filter_map(|rule| rule.rule_content.clone())
            .collect()
    }

    /// Command lines of the registry table; lanes/t2/registry_probe.ts reads this block.
    const REGISTRY_CASES: &str = r##"
git status
git commit -m x
git -C dir log --oneline
git --no-pager diff
cargo build --release
cargo test -p x
cargo +nightly build
docker compose up -d
docker run -it x
docker ps -a
kubectl get pods
kubectl config use-context x
kubectl -n x describe pod y
pnpm --dir x run lint
pnpm install
npm install left-pad
npm run build
npm test
npx prettier --write .
yarn add x
bun run dev
deno task dev
gh pr list
gh pr create --title x
gh api repos/x/y
brew install x
pip install x
python3 -m pytest -q
python3 script.py
make all
make -j8
just build
go test ./...
go build -o out .
rustup update
aws s3 ls
az vm list
gcloud compute instances list
terraform plan
helm install x y
systemctl status x
apt-get install x
curl https://example.invalid/x
ssh host
ls -la
echo hi
tcc -run x.c
unknownthing --flag
env FOO=1 cargo build
sudo apt install x
time cargo build
node x.js
zoxide query x
-
FOO=bar npm test
rm -f x
git push origin main
uv run pytest
mvn package
gradle build
dotnet build
cmake --build build
ninja -C build
rg -n foo
find . -name x
sed -n 1p f
tar -xzf a.tgz
chmod +x f
ls && git status
/usr/bin/git status
GIT/STATUS
Git status
"##;

    fn registry_row(line: &str) -> String {
        let rules = rule_contents(&create_bash_permission_rule_policy(line, None)).join(",");
        let identity = super::super::tool_perf::classify_safe_command_identity(line);
        let count = identity
            .count
            .map_or(String::new(), |count| count.to_string());
        format!("{rules}|{}|{count}", identity.name)
    }

    /// `./x js lanes/t2/registry_probe.ts`: row count and FNV-1a 32 over the rows joined by a
    /// line feed (a row: suggested rule contents, safe command name, command count).
    #[test]
    fn the_registry_rows_equal_the_original() {
        let lines: Vec<&str> = REGISTRY_CASES
            .split('\n')
            .filter(|l| !l.is_empty())
            .collect();
        let rows: Vec<String> = lines.iter().map(|line| registry_row(line)).collect();
        let joined = rows.join("\n");
        let mut hash: u32 = 0x811c_9dc5;
        for unit in joined.encode_utf16() {
            hash ^= unit as u32;
            hash = hash.wrapping_mul(0x0100_0193);
        }
        let report: Vec<String> = lines
            .iter()
            .zip(&rows)
            .map(|(line, row)| format!("{line:?}\t{row}"))
            .collect();
        assert_eq!(
            (rows.len(), format!("{hash:08x}")),
            (72, "e7ecd159".to_string()),
            "\n{}",
            report.join("\n")
        );
    }

    /// Values printed by `./x js lanes/t2/rule_policy_probe.ts`.
    #[test]
    fn suggestions_and_rule_evaluation_follow_the_original() {
        assert_eq!(
            rule_contents(&create_bash_permission_rule_policy(
                "gcloud compute instances list",
                None
            )),
            ["gcloud compute instances list:*"]
        );
        let policy = create_bash_permission_rule_policy("npm run build && make all", None);
        assert_eq!(rule_contents(&policy), ["npm run build:*", "make all:*"]);
        let allow = |content: &str| PermissionRuleValue {
            tool_name: "Bash".to_string(),
            rule_content: Some(content.to_string()),
        };
        assert!(policy.evaluate_rules(
            PermissionRuleBehavior::Allow,
            &[allow("npm run build:*"), allow("make all:*")]
        ));
        assert!(!policy.evaluate_rules(PermissionRuleBehavior::Allow, &[allow("npm run build:*")]));
        // A read-only part needs no rule.
        let policy = create_bash_permission_rule_policy("ls -la && python3 -m pytest", None);
        assert_eq!(rule_contents(&policy), ["python3 -m pytest:*"]);
        // High-risk executables and redirections fall back to the exact command.
        let rm = ["r", "m"].concat();
        let line = format!("{rm} -f x");
        assert_eq!(
            rule_contents(&create_bash_permission_rule_policy(&line, None)),
            [line]
        );
        assert_eq!(
            rule_contents(&create_bash_permission_rule_policy(" echo a > f ", None)),
            ["echo a > f"]
        );
        assert!(resolve_bash_permission_rule_policy(&serde_json::json!({}), None).is_none());
    }
}

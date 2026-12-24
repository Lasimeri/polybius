//! Port of `apps/zcode-cli/packages/cli/src/skills-command.ts` (248 lines): the command
//! `skills [list | inspect <name>]`.
//!
//! Differences from the TypeScript:
//! - The two functions of the bootstrap package the original takes from `deps` or imports late are
//!   the [`SkillsPort`]; [`run_skills_command`] uses the real ones.
//! - `error.stack` of `--verbose` has no counterpart.

use serde_json::{Value, json};
use zc_bootstrap::plugins::ZCodePluginsHost;
use zc_bootstrap::skills::{
    ListZCodeSkillsOptions, ZCodeSkillInspection, inspect_zcode_skill, list_zcode_skills,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::skills::index::{SkillDiagnostic, SkillLoadOutcome, SkillMetadata};
use zc_core::output::format_json;
use zc_json::number::is_js_whitespace;
use zc_shared_types::index::GlobalOptions;

use crate::cli_types::{CliContext, RunDependencies, filled, json_object, report_error};

const SKILLS_COMMAND_USAGE: &str = "Usage: zcode skills [list|inspect <name>]";

/// `listZCodeSkills` and `inspectZCodeSkill`.
pub trait SkillsPort {
    /// `listZCodeSkills(options)`.
    fn list(&self, options: &ListZCodeSkillsOptions) -> Result<SkillLoadOutcome, PortError>;
    /// `inspectZCodeSkill({ ...options, name })`.
    fn inspect(
        &self,
        name: &str,
        options: &ListZCodeSkillsOptions,
    ) -> Result<ZCodeSkillInspection, PortError>;
}

/// The functions of the bootstrap package.
struct BootstrapSkills(ZCodePluginsHost);

impl SkillsPort for BootstrapSkills {
    fn list(&self, options: &ListZCodeSkillsOptions) -> Result<SkillLoadOutcome, PortError> {
        list_zcode_skills(options, &self.0)
    }

    fn inspect(
        &self,
        name: &str,
        options: &ListZCodeSkillsOptions,
    ) -> Result<ZCodeSkillInspection, PortError> {
        inspect_zcode_skill(name, options, &self.0)
    }
}

/// `runSkillsCommand(ctx, options, deps, args)`: the exit status.
pub fn run_skills_command(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
) -> i32 {
    run_skills_command_with(
        ctx,
        options,
        deps,
        args,
        &BootstrapSkills(deps.plugins_host()),
    )
}

/// [`run_skills_command`] with the functions of the bootstrap package given.
pub fn run_skills_command_with(
    ctx: &CliContext,
    options: &GlobalOptions,
    deps: &RunDependencies,
    args: &[String],
    port: &dyn SkillsPort,
) -> i32 {
    let fail_usage = || {
        (ctx.stderr)(&format!("{SKILLS_COMMAND_USAGE}\n"));
        1
    };
    let cwd = deps.working_directory();
    let list_options = ListZCodeSkillsOptions {
        env: Some(deps.env.clone()),
        working_directory: Some(cwd.clone()),
        ..ListZCodeSkillsOptions::default()
    };
    let text = match args.first().map_or("list", String::as_str) {
        "list" if args.len() > 1 => return fail_usage(),
        "list" => port.list(&list_options).map(|outcome| {
            if options.json {
                format_skill_json(&outcome, &cwd)
            } else {
                format_human_skill_list(&outcome, options)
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
                    format_skill_inspection_json(&inspection, &cwd)
                } else {
                    format_human_skill_inspection(&inspection, options)
                }
            })
        }
        other => {
            (ctx.stderr)(&format!(
                "Unknown skills command: {other}\n{SKILLS_COMMAND_USAGE}\n"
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

fn format_skill_description(skill: &SkillMetadata) -> String {
    match filled(&skill.when_to_use) {
        Some(when_to_use) => format!("{} {when_to_use}", skill.description),
        None => skill.description.clone(),
    }
}

/// `skill.qualifiedName ?? skill.name`: an empty qualified name counts.
fn format_skill_name(skill: &SkillMetadata) -> &str {
    skill.qualified_name.as_ref().unwrap_or(&skill.name)
}

fn format_human_skill_list(outcome: &SkillLoadOutcome, options: &GlobalOptions) -> String {
    if outcome.skills.is_empty() {
        return "No skills found.\n".to_string();
    }
    let mut lines = vec![format!("Available skills ({})", outcome.skills.len())];
    for skill in &outcome.skills {
        let alias = match filled(&skill.qualified_name) {
            Some(_) => format!("; alias {}", skill.name),
            None => String::new(),
        };
        lines.push(format!(
            "- {} ({}/{}{alias})",
            format_skill_name(skill),
            skill.scope.as_str(),
            skill.source.as_str()
        ));
        lines.push(format!("  {}", format_skill_description(skill)));
        lines.push(format!("  {}", skill.path));
    }
    append_diagnostics(&mut lines, &outcome.diagnostics, options);
    format!("{}\n", lines.join("\n"))
}

fn format_human_skill_inspection(
    inspection: &ZCodeSkillInspection,
    options: &GlobalOptions,
) -> String {
    let skill = &inspection.skill;
    let metadata = &skill.metadata;
    let mut lines = vec![
        format!("Skill: {}", format_skill_name(metadata)),
        format!(
            "scope/source: {}/{}",
            metadata.scope.as_str(),
            metadata.source.as_str()
        ),
        format!("path: {}", metadata.path),
        format!("directory: {}", metadata.directory),
        format!("description: {}", metadata.description),
    ];
    for (name, value) in [
        ("pluginName", &metadata.plugin_name),
        ("qualifiedName", &metadata.qualified_name),
        ("whenToUse", &metadata.when_to_use),
    ] {
        lines.extend(filled(value).map(|value| format!("{name}: {value}")));
    }
    let safe = if metadata.safe_to_auto_load {
        "yes"
    } else {
        "no"
    };
    lines.push(format!("safeToAutoLoad: {safe}"));
    let truncated = if skill.truncated { " (truncated)" } else { "" };
    lines.push(format!(
        "size: {}/{} bytes{truncated}",
        skill.bytes_read, skill.size_bytes
    ));
    let content = match skill.content.as_str() {
        "" => "(empty)",
        content => content,
    };
    lines.extend(["", "Content", content].map(str::to_string));
    append_diagnostics(&mut lines, &inspection.diagnostics, options);
    format!("{}\n", lines.join("\n"))
}

fn append_diagnostics(
    lines: &mut Vec<String>,
    diagnostics: &[SkillDiagnostic],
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

fn format_skill_json(outcome: &SkillLoadOutcome, cwd: &str) -> String {
    let skills = outcome.skills.iter().map(|skill| {
        json_object([
            ("description", Some(json!(skill.description))),
            ("directory", Some(json!(skill.directory))),
            ("name", Some(json!(skill.name))),
            ("path", Some(json!(skill.path))),
            ("pluginName", filled(&skill.plugin_name).map(Value::from)),
            (
                "qualifiedName",
                filled(&skill.qualified_name).map(Value::from),
            ),
            ("rootPath", Some(json!(skill.root_path))),
            ("scope", Some(json!(skill.scope))),
            ("source", Some(json!(skill.source))),
            ("whenToUse", filled(&skill.when_to_use).map(Value::from)),
        ])
    });
    format_json(&json!({
        "cwd": cwd,
        "diagnostics": format_diagnostics_json(&outcome.diagnostics),
        "skills": skills.collect::<Vec<_>>(),
        "totalDiscovered": outcome.total_discovered,
    }))
}

fn format_skill_inspection_json(inspection: &ZCodeSkillInspection, cwd: &str) -> String {
    let skill = &inspection.skill;
    let metadata = &skill.metadata;
    let metadata = json_object([
        ("description", Some(json!(metadata.description))),
        ("directory", Some(json!(metadata.directory))),
        ("frontmatterKeys", Some(json!(metadata.frontmatter_keys))),
        ("name", Some(json!(metadata.name))),
        ("path", Some(json!(metadata.path))),
        ("pluginName", filled(&metadata.plugin_name).map(Value::from)),
        (
            "qualifiedName",
            filled(&metadata.qualified_name).map(Value::from),
        ),
        ("rootPath", Some(json!(metadata.root_path))),
        ("safeToAutoLoad", Some(json!(metadata.safe_to_auto_load))),
        ("scope", Some(json!(metadata.scope))),
        ("source", Some(json!(metadata.source))),
        ("whenToUse", filled(&metadata.when_to_use).map(Value::from)),
    ]);
    format_json(&json!({
        "cwd": cwd,
        "diagnostics": format_diagnostics_json(&inspection.diagnostics),
        "skill": {
            "baseDirectory": skill.base_directory,
            "bytesRead": skill.bytes_read,
            "content": skill.content,
            "metadata": metadata,
            "sizeBytes": skill.size_bytes,
            "truncated": skill.truncated,
        },
    }))
}

fn format_diagnostics_json(diagnostics: &[SkillDiagnostic]) -> Vec<Value> {
    let diagnostics = diagnostics.iter().map(|diagnostic| {
        json_object([
            ("code", Some(json!(diagnostic.code))),
            ("message", Some(json!(diagnostic.message))),
            ("path", filled(&diagnostic.path).map(Value::from)),
            ("severity", Some(json!(diagnostic.severity))),
            ("skillName", filled(&diagnostic.skill_name).map(Value::from)),
        ])
    });
    diagnostics.collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use serde::de::DeserializeOwned;

    use super::*;
    use crate::cli_types::tests::recording_context;

    /// The bootstrap functions of one recorded row: the fixed answer, and the call they got.
    pub(crate) struct Recorded {
        answer: Result<Value, String>,
        pub(crate) call: RefCell<Value>,
    }

    impl Recorded {
        /// `input` is the input without `env`.
        pub(crate) fn answer<T: DeserializeOwned>(
            &self,
            function: &str,
            input: Value,
        ) -> Result<T, PortError> {
            *self.call.borrow_mut() = json!([function, input]);
            let answer = self.answer.clone().map_err(PortError::failed)?;
            Ok(serde_json::from_value(answer).expect("an answer"))
        }
    }

    /// Runs the rows of `command` in list_commands_probe.out.
    pub(crate) fn check_rows(
        command: &str,
        run: impl Fn(&CliContext, &GlobalOptions, &RunDependencies, &[String], &Recorded) -> i32,
    ) {
        let mut lines = include_str!("../../../lanes/t23/list_commands_probe.out").lines();
        let answers: Value = serde_json::from_str(lines.next().expect("answers")).expect("JSON");
        let mut count = 0;
        for line in lines {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row["command"] != command {
                continue;
            }
            count += 1;
            let recorded = Recorded {
                answer: match row["answer"].as_str().expect("an answer") {
                    "fail" => Err("it broke".to_string()),
                    "fail-text" => Err("only a text".to_string()),
                    name => Ok(answers[command][name].clone()),
                },
                call: RefCell::new(Value::Null),
            };
            let args: Vec<String> = serde_json::from_value(row["args"].clone()).expect("args");
            let (ctx, written) = recording_context(args.clone(), None);
            let options = GlobalOptions {
                json: row["options"]["json"] == true,
                verbose: row["options"]["verbose"] == true,
                ..GlobalOptions::default()
            };
            let deps = RunDependencies {
                cwd: Some("/w/project".to_string()),
                ..RunDependencies::default()
            };
            let exit = run(&ctx, &options, &deps, &args, &recorded);
            let [stdout, stderr] = written();
            // The port has no stack.
            let recorded_stderr = row["stderr"].as_str().expect("a text");
            let recorded_stderr = recorded_stderr.replace("Error: it broke\nSTACK\n", "");
            let actual = json!([exit, stdout, stderr, recorded.call.into_inner()]);
            let expected = json!([row["exit"], row["stdout"], recorded_stderr, row["call"]]);
            assert_eq!(actual, expected, "{} {}", row["args"], row["options"]);
        }
        assert_eq!(count, 58);
    }

    impl SkillsPort for Recorded {
        fn list(&self, options: &ListZCodeSkillsOptions) -> Result<SkillLoadOutcome, PortError> {
            let input = json!({ "workingDirectory": options.working_directory });
            self.answer("list", input)
        }

        fn inspect(
            &self,
            name: &str,
            options: &ListZCodeSkillsOptions,
        ) -> Result<ZCodeSkillInspection, PortError> {
            let input = json!({ "name": name, "workingDirectory": options.working_directory });
            let answer: Value = self.answer("inspect", input)?;
            Ok(ZCodeSkillInspection {
                diagnostics: serde_json::from_value(answer["diagnostics"].clone()).expect("a list"),
                skill: serde_json::from_value(answer["skill"].clone()).expect("a skill"),
            })
        }
    }

    #[test]
    fn the_recorded_command_lines_answer_as_the_original() {
        check_rows("skills", |ctx, options, deps, args, recorded| {
            run_skills_command_with(ctx, options, deps, args, recorded)
        });
    }
}

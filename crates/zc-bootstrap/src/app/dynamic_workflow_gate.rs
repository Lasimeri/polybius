//! Port of `apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-gate.ts` (27 lines): what
//! the gate of the dynamic workflows takes away from the skills when it is closed. The tools are
//! taken away in zc-core, the `/` list and `/workflow` in `zcode_protocol` and
//! `builtin_prompt_command`; here is only what needs the paths of this crate.
//!
//! Rows: lanes/t23/startup_leaves_probe.out, kind `gate`.

use zc_contracts::skills::index::SkillRoot;
use zc_core::runtime::deps::join;

use super::bundled_skills::DYNAMIC_WORKFLOW_SKILL_NAME;

const SKILL_MANIFEST_FILE_NAME: &str = "SKILL.md";

/// `collectDynamicWorkflowDisabledSkillPaths`: the path of the workflow skill's SKILL.md in each
/// root of the bundled skills, for the skill adapter's `disabled_paths`.
///
/// By path and not by root: `disabled_paths` is the only means the skill adapter has, and other
/// skills that a pack may hold one day stay. A path without a file never matches anything.
pub fn collect_dynamic_workflow_disabled_skill_paths(
    bundled_skill_roots: &[SkillRoot],
) -> Vec<String> {
    bundled_skill_roots
        .iter()
        .map(|root| {
            join(&[
                &root.path,
                DYNAMIC_WORKFLOW_SKILL_NAME,
                SKILL_MANIFEST_FILE_NAME,
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_contracts::skills::index::{SkillScope, SkillSource};

    use super::*;

    #[test]
    fn every_root_gives_one_path_as_in_the_original() {
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/startup_leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row["kind"] != "gate" {
                continue;
            }
            rows += 1;
            let paths = row["paths"].as_array().expect("paths");
            let roots: Vec<SkillRoot> = paths
                .iter()
                .map(|path| SkillRoot {
                    namespace: None,
                    path: path.as_str().expect("a path").to_string(),
                    scope: SkillScope::System,
                    source: SkillSource::Zcode,
                    priority: 0,
                    plugin_id: None,
                })
                .collect();
            let answer = collect_dynamic_workflow_disabled_skill_paths(&roots);
            assert_eq!(json!(answer), row["answer"], "{}", row["name"]);
        }
        assert_eq!(rows, 16);
    }
}

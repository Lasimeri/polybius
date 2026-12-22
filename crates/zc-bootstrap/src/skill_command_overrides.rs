//! Port of `apps/zcode-cli/packages/bootstrap/src/skill-command-overrides.ts` (12 lines).

use zc_contracts::config::index::SkillCommandOverride;
use zc_contracts::interfaces::shared::JsRecord;

/// `collectDisabledPaths(overrides)`: the paths whose override says `enable: false`.
pub fn collect_disabled_paths(overrides: Option<&JsRecord<SkillCommandOverride>>) -> Vec<String> {
    overrides
        .into_iter()
        .flat_map(JsRecord::iter)
        .filter(|(_, value)| value.enable == Some(false))
        .map(|(path, _)| path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The rows `disabled` of lanes/t23/builtin_commands_probe.out.
    #[test]
    fn only_an_explicit_false_disables_a_path() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/builtin_commands_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row[0] != "disabled" {
                continue;
            }
            rows += 1;
            let overrides: Option<JsRecord<SkillCommandOverride>> =
                serde_json::from_value(row[1].clone()).expect("overrides");
            assert_eq!(
                Value::from(collect_disabled_paths(overrides.as_ref())),
                row[2]
            );
        }
        assert_eq!(rows, 3);
    }
}

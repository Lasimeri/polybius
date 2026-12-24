//! Port of `apps/zcode-cli/packages/bootstrap/src/app/visualize-skill-gate.ts` (12 lines).

use zc_contracts::plugins::index::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE;
use zc_contracts::skills::index::SkillRoot;

const VISUALIZE_PLUGIN_NAME: &str = "visualize";

/// The roots without those of the official plugin `visualize`, unless `include_visualize`.
///
/// Bundled plugins are on by default, which let terminal sessions find `visualize` too, but a
/// terminal has no host for inline views. Only the identity of the official plugin is filtered, so
/// that a skill of the same name of the user or of a project stays; the protocol's entry asks for
/// the skill explicitly.
pub fn filter_visualize_skill_roots(
    roots: &[SkillRoot],
    include_visualize: bool,
) -> Vec<SkillRoot> {
    let visualize = format!("{VISUALIZE_PLUGIN_NAME}@{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}");
    let kept = roots
        .iter()
        .filter(|root| include_visualize || root.plugin_id.as_ref() != Some(&visualize));
    kept.cloned().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The rows `gate` of skills_probe.out.
    #[test]
    fn only_the_official_plugin_is_filtered() {
        let record = include_str!("../../../../lanes/t23/skills_probe.out");
        let rows = record
            .lines()
            .filter(|line| line.contains("\"kind\":\"gate\""));
        let mut count = 0;
        for line in rows {
            count += 1;
            let row: Value = serde_json::from_str(line).expect("a JSON row");
            let roots: Vec<SkillRoot> =
                serde_json::from_value(row["roots"].clone()).expect("the roots");
            let kept = filter_visualize_skill_roots(&roots, row["include"] == true);
            assert_eq!(json!(kept), row["value"], "include {}", row["include"]);
        }
        assert_eq!(count, 4);
    }
}

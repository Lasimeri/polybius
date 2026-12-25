//! Port of `packages/services/src/bots/modelSelectionHelpers.ts` (11 lines): the model a bot's task
//! names, and the id of the models that an agent brings itself.
//!
//! No type of its own. The provider is the one that the bots' types of zc_shared hold.
//!
//! Proven by the 6 `task-model` and 1 `native-provider` rows of lanes/t26/group_g_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_shared::zcode_task_types_core::ZCodeProvider;

const BOT_NATIVE_MODEL_PROVIDER_PREFIX: &str = "native:";

/// The model of a task; none when it names none or the default.
pub fn resolve_task_model(model: Option<&str>) -> Option<&str> {
    model.filter(|it| !it.is_empty() && *it != "default")
}

/// The id of the provider that stands for an agent's own models.
pub fn get_native_model_provider_id(zcode_provider: ZCodeProvider) -> String {
    format!(
        "{BOT_NATIVE_MODEL_PROVIDER_PREFIX}{}",
        zcode_provider.as_str()
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    #[test]
    fn a_task_names_the_originals_model() {
        for row in rows("task-model", 6) {
            assert_eq!(
                json!(resolve_task_model(row["model"].as_str())),
                row["answer"],
                "{row}"
            );
        }
    }

    #[test]
    fn an_agents_own_models_have_the_originals_id() {
        for row in rows("native-provider", 1) {
            let provider = serde_json::from_value(row["provider"].clone()).expect("a provider");
            assert_eq!(json!(get_native_model_provider_id(provider)), row["answer"]);
        }
    }
}

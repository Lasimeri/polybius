//! Port of `apps/zcode-cli/packages/core/src/tool/model-contract.ts` (33 lines).
//!
//! Differs from the original: the port's `ToolModelContractResolver` returns a
//! `ToolModelContract` (not `ToolModelContract | undefined`, `tool/types.rs` of lane t8), so a
//! present resolver always yields a projection; the original's "resolver returned undefined"
//! case is the empty projection here, which changes no field. Object identity (`return entry`)
//! is the same `Arc`.

use std::sync::Arc;

use zc_contracts::model::index::ModelToolContract;

use crate::tool::types::{ToolEntry, ToolExecutionModelContext};

/// The entry as the current turn's model sees it: the projection's input schema and
/// description over the registered ones.
pub fn resolve_tool_entry_model_contract(
    entry: &Arc<ToolEntry>,
    context: &ToolExecutionModelContext,
) -> Arc<ToolEntry> {
    let Some(resolver) = entry.resolve_model_contract.as_ref() else {
        return Arc::clone(entry);
    };
    let projection = resolver(context);
    let mut projected = ToolEntry::clone(entry);
    if let Some(input_schema) = projection.input_schema {
        projected.declaration.input_schema = input_schema;
    }
    if let Some(description) = projection.description {
        projected.metadata.description = Some(description);
    }
    Arc::new(projected)
}

/// The provider contract as the current turn's model sees it.
pub fn project_tool_model_contract(
    contract: ModelToolContract,
    entry: Option<&ToolEntry>,
    context: &ToolExecutionModelContext,
) -> ModelToolContract {
    let Some(entry) = entry else {
        return contract;
    };
    let Some(resolver) = entry.resolve_model_contract.as_ref() else {
        return contract;
    };
    let projection = resolver(context);
    let mut projected = contract;
    if let Some(description) = projection.description {
        projected.description = Some(description);
    }
    if let Some(input_schema) = projection.input_schema {
        projected.input_schema = input_schema;
    }
    projected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::grep::grep_tool_entry;
    use crate::tool::types::ToolModelContract;
    use serde_json::{Map, Value, json};

    fn schema(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("a JSON object")
    }

    /// The probe's entry: description "old", input schema `{"type":"object"}`, a resolver that
    /// projects only when the model supports PDF.
    fn entry(projection: ToolModelContract) -> Arc<ToolEntry> {
        let mut entry = grep_tool_entry();
        entry.metadata.description = Some("old".to_string());
        entry.declaration.input_schema = schema(json!({"type": "object"}));
        entry.resolve_model_contract = Some(Arc::new(move |context| {
            if context.supports_pdf {
                projection.clone()
            } else {
                ToolModelContract::default()
            }
        }));
        Arc::new(entry)
    }

    fn json(contract: &ModelToolContract) -> String {
        serde_json::to_string(contract).expect("a serializable contract")
    }

    fn contract() -> ModelToolContract {
        serde_json::from_value(
            json!({"name": "T", "description": "cd", "inputSchema": {"type": "null"}}),
        )
        .expect("a model tool contract")
    }

    /// Pinned by lanes/t7/small_callees_probe.ts (`entry-*`, `contract-*`); the `none` rows are
    /// the empty projection here (module text).
    #[test]
    fn projections_match_the_original() {
        let object_a = json!({"type": "object", "properties": {"a": {"type": "string"}}});
        let cases = [
            (
                None,
                None,
                "old",
                json!({"type": "object"}),
                "cd",
                json!({"type": "null"}),
            ),
            (
                Some("new"),
                None,
                "new",
                json!({"type": "object"}),
                "new",
                json!({"type": "null"}),
            ),
            (
                Some(""),
                None,
                "",
                json!({"type": "object"}),
                "",
                json!({"type": "null"}),
            ),
            (
                None,
                Some(object_a.clone()),
                "old",
                object_a.clone(),
                "cd",
                object_a.clone(),
            ),
            (
                Some("new"),
                Some(json!({"type": "string"})),
                "new",
                json!({"type": "string"}),
                "new",
                json!({"type": "string"}),
            ),
        ];
        for (description, input_schema, entry_description, entry_schema, c_desc, c_schema) in cases
        {
            let projection = ToolModelContract {
                description: description.map(str::to_string),
                input_schema: input_schema.map(schema),
            };
            let entry = entry(projection);
            for supports_pdf in [true, false] {
                let context = ToolExecutionModelContext { supports_pdf };
                let resolved = resolve_tool_entry_model_contract(&entry, &context);
                let projected = project_tool_model_contract(contract(), Some(&entry), &context);
                if supports_pdf {
                    assert_eq!(
                        resolved.metadata.description.as_deref(),
                        Some(entry_description)
                    );
                    assert_eq!(
                        Value::Object(resolved.declaration.input_schema.clone()),
                        entry_schema
                    );
                    assert_eq!(projected.description.as_deref(), Some(c_desc));
                    assert_eq!(Value::Object(projected.input_schema), c_schema);
                } else {
                    assert_eq!(resolved.metadata.description.as_deref(), Some("old"));
                    assert_eq!(
                        Value::Object(resolved.declaration.input_schema.clone()),
                        json!({"type": "object"})
                    );
                    assert_eq!(json(&projected), json(&contract()));
                }
            }
        }
        assert_eq!(
            json(&project_tool_model_contract(
                contract(),
                None,
                &ToolExecutionModelContext::default()
            )),
            r#"{"name":"T","description":"cd","inputSchema":{"type":"null"}}"#
        );
        let mut plain = grep_tool_entry();
        plain.resolve_model_contract = None;
        let plain = Arc::new(plain);
        let same = resolve_tool_entry_model_contract(&plain, &ToolExecutionModelContext::default());
        assert!(Arc::ptr_eq(&plain, &same));
    }
}

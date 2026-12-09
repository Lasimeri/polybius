//! Port of `apps/zcode-cli/packages/core/src/tool/deferred-call.ts` (58 lines).
//!
//! The original is generic over `T extends ExecutableToolCall`; every caller passes an
//! `ExecutableToolCall`, so the port takes that type. `Pick<ToolRegistry, "get">` is
//! `&dyn ToolRegistry`.

use crate::tool::executor::validation::validate_initial_model_tool_input;
use crate::tool::handlers::deferred_tool_call::deferred_tool_call_entry;
use crate::tool::registry::ToolRegistry;
use crate::tool::types::{ExecutableToolCall, ToolError};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::tools::deferred_tool_call::{
    DEFERRED_TOOL_CALL_NAME, DeferredToolCallInput, ModelCallWrapper,
    deferred_tool_call_input_schema,
};
use zc_contracts::tools::tool_search::{
    ResolvedToolSearchMode, TOOL_SEARCH_NAME, ToolSearchExecutionContext,
};

/// What [`resolve_deferred_tool_call`] returns (`{ call: T; error?: Error }`).
#[derive(Debug, Clone)]
pub struct ResolvedDeferredToolCall {
    /// The unwrapped call, or the original call when it was rejected.
    pub call: ExecutableToolCall,
    /// Why the wrapper was rejected.
    pub error: Option<ToolError>,
}

/// Scheduling, streaming admission and the executor share one resolution boundary; a failure
/// keeps the wrapper's identity and does not start the target's lifecycle.
pub fn resolve_deferred_tool_call(
    call: &ExecutableToolCall,
    search: Option<&ToolSearchExecutionContext>,
    registry: &dyn ToolRegistry,
) -> ResolvedDeferredToolCall {
    let original = call;
    if original.name != DEFERRED_TOOL_CALL_NAME {
        return ResolvedDeferredToolCall {
            call: call.clone(),
            error: None,
        };
    }
    let reject = |message: &str| ResolvedDeferredToolCall {
        call: original.clone(),
        error: Some(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            message,
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                ..Default::default()
            }),
        ))),
    };
    let available = search.is_some_and(|search| {
        search.enabled
            && search.mode == ResolvedToolSearchMode::Local
            && search
                .catalog
                .iter()
                .any(|tool| tool.name == DEFERRED_TOOL_CALL_NAME)
    });
    let Some(search) = search.filter(|_| available) else {
        return reject("DeferredToolCall is not available for this request.");
    };
    if let Some(validation) =
        validate_initial_model_tool_input(&original.input, &deferred_tool_call_entry(), None)
    {
        return ResolvedDeferredToolCall {
            call: original.clone(),
            error: Some(validation),
        };
    }
    let Ok(parsed) = zc_schema::typed::parse_as::<DeferredToolCallInput>(
        &deferred_tool_call_input_schema(),
        &original.input,
    ) else {
        return reject("Invalid DeferredToolCall input.");
    };
    let DeferredToolCallInput { name, input } = parsed;
    let candidate = search.catalog.iter().find(|tool| tool.name == name);
    let entry = registry.get(&name);
    let (Some(candidate), Some(entry)) = (candidate, entry) else {
        return reject(&format!("Tool not available in this request: {name}"));
    };
    if name == TOOL_SEARCH_NAME
        || name == DEFERRED_TOOL_CALL_NAME
        || entry.declaration.provider_native.is_some()
        || !candidate.deferred
    {
        return reject(&format!(
            "Call {name} directly using its normal tool call; DeferredToolCall only accepts deferred tools."
        ));
    }
    ResolvedDeferredToolCall {
        call: ExecutableToolCall {
            model_call_wrapper: Some(ModelCallWrapper::DeferredToolCall),
            id: original.id.clone(),
            name,
            input: serde_json::Value::Object(input),
        },
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::registry::{ToolRegistryRegisterOptions, create_tool_registry};
    use serde_json::{Value, json};
    use std::collections::HashSet;
    use zc_contracts::tools::tool_search::ToolSearchCandidate;

    fn candidate(name: &str, deferred: bool) -> ToolSearchCandidate {
        ToolSearchCandidate {
            name: name.to_string(),
            aliases: None,
            mcp: None,
            description: None,
            search_hint: None,
            deferred,
        }
    }

    fn search(mode: ResolvedToolSearchMode) -> ToolSearchExecutionContext {
        ToolSearchExecutionContext {
            mode,
            enabled: true,
            catalog: vec![
                candidate("DeferredToolCall", false),
                candidate("Later", true),
                candidate("Resident", false),
                candidate("ToolSearch", false),
            ],
            discovered: HashSet::new(),
        }
    }

    fn summary(resolved: &ResolvedDeferredToolCall) -> Value {
        let mut call = json!({
            "id": resolved.call.id,
            "name": resolved.call.name,
            "input": resolved.call.input,
        });
        if let Some(wrapper) = &resolved.call.model_call_wrapper {
            call["modelCallWrapper"] = serde_json::to_value(wrapper).unwrap();
        }
        let error = resolved.error.as_ref().map_or(Value::Null, |error| {
            json!({
                "type": error.type_.as_str(),
                "message": error.message,
                "recoverable": error.recoverable,
            })
        });
        json!({ "call": call, "error": error })
    }

    /// lanes/t7/deferred_probe.ts: the entry, its handler and eight resolutions.
    #[test]
    fn resolutions_match_the_original() {
        let entry = deferred_tool_call_entry();
        assert_eq!(entry.metadata.name, "DeferredToolCall");
        assert!(!entry.metadata.read_only && !entry.metadata.concurrent_safe);
        assert!(entry.metadata.needs_approval);
        assert_eq!(
            entry.declaration.permission.permission,
            "tool.deferred_call"
        );
        assert_eq!(entry.declaration.result_budget.max_inline_bytes, 100_000);
        assert_eq!(
            Value::Object(entry.declaration.input_schema.clone()),
            json!({"type":"object","properties":{"name":{"type":"string","minLength":1},"input":{"type":"object","additionalProperties":{}}},"required":["name","input"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"})
        );

        let registry = create_tool_registry();
        for name in ["Later", "Resident", "ToolSearch"] {
            let mut tool = deferred_tool_call_entry();
            tool.metadata.name = name.to_string();
            registry.register(tool, ToolRegistryRegisterOptions::default());
        }
        let local = search(ResolvedToolSearchMode::Local);
        let remote = search(ResolvedToolSearchMode::Native);
        let call = |id: &str, name: &str, input: Value| ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: name.to_string(),
            input,
        };
        let unavailable = "DeferredToolCall is not available for this request.";
        let cases: Vec<(
            ExecutableToolCall,
            Option<&ToolSearchExecutionContext>,
            Value,
        )> = vec![
            (
                call("c1", "Read", json!({"a": 1})),
                Some(&local),
                json!({"call":{"id":"c1","name":"Read","input":{"a":1}},"error":null}),
            ),
            (
                call("c2", "DeferredToolCall", json!({"name":"Later","input":{}})),
                None,
                json!({"call":{"id":"c2","name":"DeferredToolCall","input":{"name":"Later","input":{}}},"error":{"type":"tool_execution_failed","message":unavailable,"recoverable":true}}),
            ),
            (
                call("c3", "DeferredToolCall", json!({"name":"Later","input":{}})),
                Some(&remote),
                json!({"call":{"id":"c3","name":"DeferredToolCall","input":{"name":"Later","input":{}}},"error":{"type":"tool_execution_failed","message":unavailable,"recoverable":true}}),
            ),
            (
                call("c4", "DeferredToolCall", json!({"name": 3})),
                Some(&local),
                json!({"call":{"id":"c4","name":"DeferredToolCall","input":{"name":3}},"error":{"type":"tool_execution_failed","message":"Tool input failed inputSchema validation","recoverable":true}}),
            ),
            (
                call("c5", "DeferredToolCall", json!({"name":"Nope","input":{}})),
                Some(&local),
                json!({"call":{"id":"c5","name":"DeferredToolCall","input":{"name":"Nope","input":{}}},"error":{"type":"tool_execution_failed","message":"Tool not available in this request: Nope","recoverable":true}}),
            ),
            (
                call(
                    "c6",
                    "DeferredToolCall",
                    json!({"name":"Resident","input":{}}),
                ),
                Some(&local),
                json!({"call":{"id":"c6","name":"DeferredToolCall","input":{"name":"Resident","input":{}}},"error":{"type":"tool_execution_failed","message":"Call Resident directly using its normal tool call; DeferredToolCall only accepts deferred tools.","recoverable":true}}),
            ),
            (
                call(
                    "c7",
                    "DeferredToolCall",
                    json!({"name":"ToolSearch","input":{}}),
                ),
                Some(&local),
                json!({"call":{"id":"c7","name":"DeferredToolCall","input":{"name":"ToolSearch","input":{}}},"error":{"type":"tool_execution_failed","message":"Call ToolSearch directly using its normal tool call; DeferredToolCall only accepts deferred tools.","recoverable":true}}),
            ),
            (
                call(
                    "c8",
                    "DeferredToolCall",
                    json!({"name":"Later","input":{"x":[1,"y"]}}),
                ),
                Some(&local),
                json!({"call":{"id":"c8","name":"Later","input":{"x":[1,"y"]},"modelCallWrapper":"DeferredToolCall"},"error":null}),
            ),
        ];
        for (call, search, expected) in cases {
            let resolved = resolve_deferred_tool_call(&call, search, &*registry);
            assert_eq!(summary(&resolved), expected, "{}", call.id);
        }
    }
}

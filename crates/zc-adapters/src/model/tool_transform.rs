//! Port of `apps/zcode-cli/packages/adapters/src/model/tool-transform.ts` (293 lines): the
//! contracts' tool list becomes a `zc_aisdk` tool set.
//!
//! Differences from the TypeScript:
//! - A tool set is an ordered `Vec<(name, tool)>` (`Object.fromEntries` keeps insertion order;
//!   a later duplicate name replaces the earlier entry in place, as the object assignment does).
//! - The contract's `execute` returns a `PortError`; it reaches the SDK as `AiError::Custom`,
//!   which the SDK passes through unchanged as the TypeScript passes a thrown error.
//! - `anthropic.tools.webSearch_20260209(...)` is the provider tool value that factory builds:
//!   kind `Provider { id: "anthropic.web_search_20260209", args }` with the defined args only,
//!   and the factory's input schema (`{query: string}`, pinned by `lanes/t15/claims_probe.ts`).
//! - `experimental_context` is not carried by `zc_aisdk::tools::ToolExecutionOptions`; the
//!   TypeScript passes `undefined` there whenever the caller sets no context (ZCodium sets none),
//!   so the metadata key is absent in both.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::tools::{ExecuteFn, ToolDefinition, ToolKind, ToolSet, json_schema};
use zc_contracts::model::index::{
    JsonSchema, ModelErrorCode, ModelToolContract, ModelToolExecutionContext,
};

use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions};
use super::strict_tool_schema::{is_anthropic_first_party_model_id, to_strict_tool_schema};

/// The provider API kind (`providerKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTransformProviderKind {
    /// `openai`.
    Openai,
    /// `anthropic`.
    Anthropic,
    /// `openai-compatible`.
    OpenaiCompatible,
    /// `gateway`.
    Gateway,
    /// `custom`.
    Custom,
}

impl ToolTransformProviderKind {
    /// The TypeScript literal.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolTransformProviderKind::Openai => "openai",
            ToolTransformProviderKind::Anthropic => "anthropic",
            ToolTransformProviderKind::OpenaiCompatible => "openai-compatible",
            ToolTransformProviderKind::Gateway => "gateway",
            ToolTransformProviderKind::Custom => "custom",
        }
    }
}

/// `AiSdkToolTransformOptions`.
#[derive(Debug, Clone, Default)]
pub struct AiSdkToolTransformOptions {
    /// Whether tool search is on.
    pub tool_search_enabled: Option<bool>,
    /// Whether the model needs MFJS tool schemas (`$ref` only under `#/$defs/`).
    pub requires_mfjs_tool_schema: Option<bool>,
    /// Whether the model supports provider-native web search.
    pub supports_native_web_search: Option<bool>,
    /// The provider API kind.
    pub provider_kind: Option<ToolTransformProviderKind>,
    /// The model id of this request, used only for the first-party strict check; absent means
    /// strict is not enabled.
    pub model_id: Option<String>,
}

type AdapterResult<T> = Result<T, Box<AiSdkModelAdapterError>>;

/// `toAiSdkTools`.
pub fn to_ai_sdk_tools(
    tools: Option<&[ModelToolContract]>,
    options: &AiSdkToolTransformOptions,
) -> AdapterResult<Option<ToolSet>> {
    let Some(tools) = tools.filter(|t| !t.is_empty()) else {
        return Ok(None);
    };

    let mut entries: ToolSet = Vec::new();
    for contract in tools {
        let entry = if contract.provider_native.is_some() {
            match to_ai_sdk_provider_native_tool(contract, options)? {
                Some(provider_tool) => provider_tool,
                None => continue,
            }
        } else {
            client_tool(contract, options)?
        };
        match entries.iter_mut().find(|(name, _)| *name == contract.name) {
            Some(slot) => slot.1 = entry,
            None => entries.push((contract.name.clone(), entry)),
        }
    }

    Ok(if entries.is_empty() {
        None
    } else {
        Some(entries)
    })
}

fn client_tool(
    contract: &ModelToolContract,
    options: &AiSdkToolTransformOptions,
) -> AdapterResult<ToolDefinition> {
    let strict_schema = resolve_strict_tool_schema(contract, options);
    let schema = normalize_tool_input_schema(
        &contract.name,
        strict_schema.as_ref().unwrap_or(&contract.input_schema),
        options,
    )?;
    let mut definition = zc_aisdk::tools::tool(
        contract.description.as_deref(),
        json_schema(Value::Object(schema)),
    );
    if strict_schema.is_some() {
        definition.strict = Some(true);
    }
    definition.needs_approval = contract.needs_approval;
    definition.provider_options = provider_options_for_client_tool(options, contract);
    definition.execute = contract.execute.as_ref().map(|execute| {
        let execute = Arc::clone(execute);
        let metadata = execution_metadata(contract);
        let run: ExecuteFn = Arc::new(move |input, tool_options| {
            let context = ModelToolExecutionContext {
                tool_call_id: tool_options.tool_call_id.clone(),
                cancel: Some(tool_options.cancel.clone()),
                trace_id: None,
                metadata: Some(metadata.clone()),
            };
            execute(input, &context).map_err(|error| AiError::Custom(Arc::new(error)))
        });
        run
    });
    Ok(definition)
}

/// The `metadata` literal of the execute wrapper, undefined keys left out.
fn execution_metadata(contract: &ModelToolContract) -> Map<String, Value> {
    let mut metadata = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            metadata.insert(key.into(), value);
        }
    };
    put("readOnly", contract.read_only.map(Value::Bool));
    put("destructive", contract.destructive.map(Value::Bool));
    put("concurrentSafe", contract.concurrent_safe.map(Value::Bool));
    put(
        "requiresUserInteraction",
        contract.requires_user_interaction.map(Value::Bool),
    );
    put(
        "sideEffectScope",
        contract
            .side_effect_scope
            .as_ref()
            .and_then(|scope| serde_json::to_value(scope).ok()),
    );
    put(
        "maxOutputBytes",
        contract.max_output_bytes.map(|v| json!(v)),
    );
    put("timeoutMs", contract.timeout_ms.map(|v| json!(v)));
    metadata
}

/// Returns the strict schema when the contract declares strict, the provider matches, the model
/// is first party and the schema can be expressed; otherwise `None`, and the caller sends the
/// original schema so compatible endpoints never see unknown fields or illegal shapes.
fn resolve_strict_tool_schema(
    contract: &ModelToolContract,
    options: &AiSdkToolTransformOptions,
) -> Option<JsonSchema> {
    if contract.strict != Some(true) {
        return None;
    }
    if options.provider_kind != Some(ToolTransformProviderKind::Anthropic) {
        return None;
    }
    if !is_anthropic_first_party_model_id(options.model_id.as_deref()) {
        return None;
    }
    to_strict_tool_schema(&contract.input_schema)
}

fn normalize_tool_input_schema(
    tool_name: &str,
    schema: &JsonSchema,
    options: &AiSdkToolTransformOptions,
) -> AdapterResult<JsonSchema> {
    if options.requires_mfjs_tool_schema != Some(true) {
        return Ok(schema.clone());
    }
    hoist_local_json_schema_refs_to_defs(tool_name, schema)
}

fn hoist_local_json_schema_refs_to_defs(
    tool_name: &str,
    schema: &JsonSchema,
) -> AdapterResult<JsonSchema> {
    let root = Value::Object(schema.clone());
    let mut refs: Vec<String> = Vec::new();
    collect_non_defs_local_refs(&root, &mut refs);
    if let Some(unresolved) = refs
        .iter()
        .find(|r| resolve_local_json_pointer(&root, r).is_none())
    {
        let mut context = Map::new();
        context.insert("toolName".into(), json!(tool_name));
        context.insert("ref".into(), json!(unresolved));
        return Err(Box::new(AiSdkModelAdapterError::new(
            ModelErrorCode::InvalidModelRequest,
            format!(
                "Tool {tool_name} contains an unresolvable local schema reference {unresolved}"
            ),
            Some(AiSdkModelAdapterErrorOptions {
                context: Some(context),
                ..Default::default()
            }),
        )));
    }
    if refs.is_empty() {
        return Ok(schema.clone());
    }

    let existing_defs = schema
        .get("$defs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut used_def_keys: Vec<String> = existing_defs.keys().cloned().collect();
    let mut def_key_by_ref: Vec<(String, String)> = Vec::new();
    let mut next_def_index = 0usize;
    for r in &refs {
        let mut def_key = format!("zcode_ref_{next_def_index}");
        while used_def_keys.contains(&def_key) {
            next_def_index += 1;
            def_key = format!("zcode_ref_{next_def_index}");
        }
        next_def_index += 1;
        used_def_keys.push(def_key.clone());
        def_key_by_ref.push((r.clone(), def_key));
    }

    let rewritten_root = rewrite_json_schema_refs(&root, &def_key_by_ref);
    let mut result = match rewritten_root {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let mut defs = result
        .get("$defs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (r, def_key) in &def_key_by_ref {
        let target = resolve_local_json_pointer(&root, r).unwrap_or(Value::Null);
        defs.insert(
            def_key.clone(),
            rewrite_json_schema_refs(&target, &def_key_by_ref),
        );
    }
    // MCP schemas reuse `#/properties/...`, but K3 accepts only `#/$defs/...`. At the model
    // adapter boundary the targets are copied and the references rewritten, which changes
    // neither the tool contract nor other models.
    result.insert("$defs".into(), Value::Object(defs));
    Ok(result)
}

fn collect_non_defs_local_refs(value: &Value, refs: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_non_defs_local_refs(item, refs);
            }
        }
        Value::Object(record) => {
            if let Some(Value::String(r)) = record.get("$ref")
                && r.starts_with("#/")
                && !r.starts_with("#/$defs/")
                && !refs.contains(r)
            {
                refs.push(r.clone());
            }
            for child in record.values() {
                collect_non_defs_local_refs(child, refs);
            }
        }
        _ => {}
    }
}

/// `decodeURIComponent`; `None` where it throws (a malformed escape or invalid UTF-8).
fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn resolve_local_json_pointer(root: &Value, r: &str) -> Option<Value> {
    let path = r.strip_prefix("#/")?;
    let mut current = root;
    for encoded_segment in path.split('/') {
        let segment = decode_uri_component(encoded_segment)?
            .replace("~1", "/")
            .replace("~0", "~");
        match current {
            Value::Array(items) => {
                if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                // `current[Number(segment)]` past the end is undefined.
                current = items.get(segment.parse::<usize>().ok()?)?;
            }
            Value::Object(record) => current = record.get(&segment)?,
            _ => return None,
        }
    }
    Some(current.clone())
}

fn rewrite_json_schema_refs(value: &Value, def_key_by_ref: &[(String, String)]) -> Value {
    match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| rewrite_json_schema_refs(item, def_key_by_ref))
                .collect(),
        ),
        Value::Object(record) => Value::Object(
            record
                .iter()
                .map(|(key, child)| {
                    if key == "$ref"
                        && let Value::String(r) = child
                        && let Some((_, def_key)) = def_key_by_ref.iter().find(|(k, _)| k == r)
                    {
                        return (key.clone(), json!(format!("#/$defs/{def_key}")));
                    }
                    (key.clone(), rewrite_json_schema_refs(child, def_key_by_ref))
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

fn provider_options_for_client_tool(
    options: &AiSdkToolTransformOptions,
    contract: &ModelToolContract,
) -> Option<Map<String, Value>> {
    if options.provider_kind != Some(ToolTransformProviderKind::Anthropic) {
        return None;
    }

    // The AI SDK enables Anthropic fine-grained tool input streaming by default and serializes
    // eager_input_streaming on every function tool. Several Anthropic-compatible gateways
    // reject that extra tool field, so ZCode opts out at the provider-option boundary unless a
    // future capability contract enables it.
    let mut anthropic = Map::new();
    anthropic.insert("eagerInputStreaming".into(), json!(false));
    if options.tool_search_enabled == Some(true) && contract.defer_loading == Some(true) {
        anthropic.insert("deferLoading".into(), json!(true));
    }
    let mut provider_options = Map::new();
    provider_options.insert("anthropic".into(), Value::Object(anthropic));
    Some(provider_options)
}

fn to_ai_sdk_provider_native_tool(
    contract: &ModelToolContract,
    options: &AiSdkToolTransformOptions,
) -> AdapterResult<Option<ToolDefinition>> {
    let Some(native) = contract
        .provider_native
        .as_ref()
        .filter(|n| n.logical_name == "WebSearch")
    else {
        return Ok(None);
    };

    let empty = Map::new();
    let args = native.args.as_ref().unwrap_or(&empty);
    let max_uses = number_arg(args.get("maxUses")).unwrap_or_else(|| json!(8));
    let allowed_domains = string_array_arg(args.get("allowedDomains"));
    let blocked_domains = string_array_arg(args.get("blockedDomains"));

    match options.provider_kind {
        Some(ToolTransformProviderKind::Anthropic) => {
            if options.supports_native_web_search != Some(true) {
                return Err(Box::new(AiSdkModelAdapterError::new(
                    ModelErrorCode::InvalidModelRequest,
                    "Effective Model Config does not support provider-native WebSearch",
                    None,
                )));
            }
            let mut tool_args = Map::new();
            tool_args.insert("maxUses".into(), max_uses);
            if let Some(domains) = allowed_domains {
                tool_args.insert("allowedDomains".into(), json!(domains));
            }
            if let Some(domains) = blocked_domains {
                tool_args.insert("blockedDomains".into(), json!(domains));
            }
            // The input schema the AI SDK factory gives this tool (printed by
            // lanes/t15/claims_probe.ts through `asSchema(tool.inputSchema).jsonSchema`).
            let mut definition = zc_aisdk::tools::tool(
                None,
                json!({
                    "$schema": "http://json-schema.org/draft-07/schema#",
                    "type": "object",
                    "properties": { "query": { "type": "string" } },
                    "required": ["query"],
                    "additionalProperties": false,
                }),
            );
            definition.kind = ToolKind::Provider {
                id: "anthropic.web_search_20260209".into(),
                args: tool_args,
            };
            Ok(Some(definition))
        }
        other => Err(Box::new(AiSdkModelAdapterError::new(
            ModelErrorCode::InvalidModelRequest,
            format!(
                "Provider API kind {} does not encode provider-native WebSearch",
                other.map_or("unknown", ToolTransformProviderKind::as_str)
            ),
            None,
        ))),
    }
}

fn number_arg(value: Option<&Value>) -> Option<Value> {
    // serde_json numbers are always finite.
    value.filter(|v| v.is_number()).cloned()
}

fn string_array_arg(value: Option<&Value>) -> Option<Vec<String>> {
    let values: Vec<String> = value?
        .as_array()?
        .iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect();
    if values.is_empty() {
        None
    } else {
        Some(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract(value: Value) -> ModelToolContract {
        serde_json::from_value(value).unwrap_or_else(|e| panic!("tool fixture: {e}"))
    }

    /// `lanes/t15/claims_probe.ts`, lines TOOL and TOOLSCHEMA of the original.
    #[test]
    fn native_web_search_is_the_anthropic_provider_tool_of_the_original() {
        let tools = vec![contract(json!({
            "name": "WebSearch", "description": "d", "inputSchema": { "type": "object" },
            "providerNative": { "kind": "provider_native", "logicalName": "WebSearch",
                "providerToolName": "web_search", "fallback": "disabled",
                "args": { "maxUses": 3, "allowedDomains": ["a.example"] } },
        }))];
        let set = to_ai_sdk_tools(
            Some(&tools),
            &AiSdkToolTransformOptions {
                provider_kind: Some(ToolTransformProviderKind::Anthropic),
                supports_native_web_search: Some(true),
                ..AiSdkToolTransformOptions::default()
            },
        )
        .expect("the tool builds")
        .expect("one tool");
        let (name, tool) = &set[0];
        assert_eq!(name, "WebSearch");
        let ToolKind::Provider { id, args } = &tool.kind else {
            panic!("a provider tool");
        };
        assert_eq!(id, "anthropic.web_search_20260209");
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(args.clone())),
            r#"{"maxUses":3,"allowedDomains":["a.example"]}"#
        );
        assert_eq!(
            zc_json::stringify::to_string(&tool.input_schema),
            r##"{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"query":{"type":"string"}},"required":["query"],"additionalProperties":false}"##
        );
    }

    #[test]
    fn hoists_non_defs_refs_for_mfjs_models() {
        let tools = vec![contract(json!({
            "name": "t",
            "description": "d",
            "inputSchema": {
                "type": "object",
                "properties": {"a": {"type": "string"}, "b": {"$ref": "#/properties/a"}}
            }
        }))];
        let options = AiSdkToolTransformOptions {
            requires_mfjs_tool_schema: Some(true),
            ..Default::default()
        };
        let set = to_ai_sdk_tools(Some(&tools), &options)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_default();
        assert_eq!(set.len(), 1);
        assert_eq!(
            serde_json::to_string(&set[0].1.input_schema).unwrap_or_default(),
            r##"{"type":"object","properties":{"a":{"type":"string"},"b":{"$ref":"#/$defs/zcode_ref_0"}},"$defs":{"zcode_ref_0":{"type":"string"}}}"##
        );

        let bad = vec![contract(json!({
            "name": "t", "inputSchema": {"$ref": "#/nope"}
        }))];
        let err = to_ai_sdk_tools(Some(&bad), &options).err();
        assert_eq!(
            err.map(|e| e.message),
            Some("Tool t contains an unresolvable local schema reference #/nope".into())
        );
    }

    #[test]
    fn anthropic_client_tools_opt_out_of_eager_input_streaming() {
        let tools = vec![contract(json!({
            "name": "t", "inputSchema": {"type": "object"}, "deferLoading": true
        }))];
        let options = AiSdkToolTransformOptions {
            provider_kind: Some(ToolTransformProviderKind::Anthropic),
            tool_search_enabled: Some(true),
            ..Default::default()
        };
        let set = to_ai_sdk_tools(Some(&tools), &options)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_default();
        assert_eq!(
            serde_json::to_string(&set[0].1.provider_options).unwrap_or_default(),
            r#"{"anthropic":{"eagerInputStreaming":false,"deferLoading":true}}"#
        );
        assert!(
            to_ai_sdk_tools(Some(&[]), &options)
                .unwrap_or_else(|e| panic!("{e}"))
                .is_none()
        );
    }
}

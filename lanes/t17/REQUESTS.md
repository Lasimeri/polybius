# Lane t17 requests

1. A public SHA-256 helper in a crate zc-bootstrap depends on (zc-libs or zc-json). Today there
   are private copies in zc-core (memory/project_root.rs), zc-adapters (exec/bash_startup_script.rs,
   pub(crate)) and zc-provider-node (ring); app/prompt_input.rs had to copy the zc-core one.
2. zc-contracts `ModelAnomalyGuardConfigPatch` serializes `toolCallWarningThreshold,
   repeatedToolCallWarningThreshold, maxBudgetWarningsPerTurn`; the runtime config object of the
   original (the merge `{...config.modelAnomalyGuard, ...patch}`) has `maxBudgetWarningsPerTurn`
   before `repeatedToolCallWarningThreshold`. Visible only if the runtime config is serialized.
3. The workspace has two Rust types of the one TypeScript `McpServerConfig`
   (`zc_contracts::interfaces::mcp_port` and `zc_shared::mcp`); `AgentRuntimeMcpConfig.servers`
   uses the second, `RuntimeConfig.mcp.servers` the first. app/runtime_config.rs converts through
   JSON. One type would remove the conversion.
4. Lane t15: runner.rs should export `AiSdkModelAdapter` (with `new(AiSdkModelAdapterOptions)`
   and `create_model(CreateAiSdkModelOptions) -> Model`) under those names; the gates of
   model_factory.rs and app/provider_registry_model_runtime.rs open against them.

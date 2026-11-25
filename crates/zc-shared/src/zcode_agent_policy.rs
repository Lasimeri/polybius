//! Port of `packages/shared/src/zcode-agent-policy.ts`: the single agent provider policy (only
//! the ZCode agent, provider `glm`, remains) and the normalizers that fold historical values
//! into it.
//!
//! Differences from the TypeScript: the optional, ignored parameters of the normalizers are
//! `Option`s; `isZCodeAgentProvider` is a plain predicate (no type guard).

use serde_json::Value;
use zc_schema::schema::{Schema, enum_, literal};

use crate::command_types::CommandAgentSource;
use crate::zcode_task_types_core::ZCodeProvider;

/// The provider of the ZCode agent.
pub const ZCODE_AGENT_PROVIDER: ZCodeProvider = ZCodeProvider::Glm;
/// The display label of the ZCode agent.
pub const ZCODE_AGENT_PROVIDER_LABEL: &str = "ZCode Agent";
/// The command agent source of the ZCode agent.
pub const ZCODE_COMMAND_AGENT_SOURCE: CommandAgentSource = CommandAgentSource::ZcodeAgent;

/// The schema of the ZCode agent provider (`z.literal("glm")`).
pub fn zcode_agent_provider_schema() -> Schema {
    literal(ZCODE_AGENT_PROVIDER.as_str())
}

/// The provider normalizing schema for persisted / relay data: historical values of removed
/// third-party providers are kept only as normalization input and all fold into glm; any other
/// invalid value is still rejected, the same validation boundary as before the narrowing.
pub fn legacy_zcode_provider_schema() -> Schema {
    enum_(&["claude", "opencode", "gemini", "codex", "glm"])
        .transform(|_| Value::String(ZCODE_AGENT_PROVIDER.as_str().to_string()))
}

/// The enabled agent providers.
pub const ZCODE_ENABLED_AGENT_PROVIDERS: [ZCodeProvider; 1] = [ZCODE_AGENT_PROVIDER];

/// The command agent sources.
pub const ZCODE_COMMAND_AGENT_SOURCES: [CommandAgentSource; 1] = [ZCODE_COMMAND_AGENT_SOURCE];

/// Any provider (or none) normalizes to the ZCode agent.
pub fn normalize_agent_provider_to_zcode_agent(_provider: Option<ZCodeProvider>) -> ZCodeProvider {
    ZCODE_AGENT_PROVIDER
}

/// Any provider list (or none) normalizes to the enabled providers.
pub fn normalize_agent_providers_to_zcode_agent(
    _providers: Option<&[ZCodeProvider]>,
) -> Vec<ZCodeProvider> {
    ZCODE_ENABLED_AGENT_PROVIDERS.to_vec()
}

/// Any command agent source (or none) normalizes to the ZCode agent's.
pub fn normalize_command_agent_source_to_zcode_agent(
    _agent_source: Option<CommandAgentSource>,
) -> CommandAgentSource {
    ZCODE_COMMAND_AGENT_SOURCE
}

/// Whether `provider` is the ZCode agent provider.
pub fn is_zcode_agent_provider(provider: Option<ZCodeProvider>) -> bool {
    provider == Some(ZCODE_AGENT_PROVIDER)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn legacy_providers_fold_into_glm() {
        let schema = legacy_zcode_provider_schema();
        for provider in ["claude", "opencode", "gemini", "codex", "glm"] {
            assert_eq!(schema.parse(&json!(provider)).ok(), Some(json!("glm")));
        }
        assert!(schema.parse(&json!("unknown")).is_err());
        assert!(zcode_agent_provider_schema().parse(&json!("glm")).is_ok());
        assert!(
            zcode_agent_provider_schema()
                .parse(&json!("codex"))
                .is_err()
        );
    }

    #[test]
    fn normalizers_always_answer_the_zcode_agent() {
        assert_eq!(
            normalize_agent_provider_to_zcode_agent(None),
            ZCodeProvider::Glm
        );
        assert_eq!(
            normalize_agent_providers_to_zcode_agent(Some(&[])),
            vec![ZCodeProvider::Glm]
        );
        assert_eq!(
            normalize_command_agent_source_to_zcode_agent(None),
            ZCODE_COMMAND_AGENT_SOURCE
        );
        assert!(is_zcode_agent_provider(Some(ZCodeProvider::Glm)));
        assert!(!is_zcode_agent_provider(None));
        assert_eq!(ZCODE_AGENT_PROVIDER_LABEL, "ZCode Agent");
    }
}

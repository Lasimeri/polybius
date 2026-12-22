//! Port of `apps/zcode-cli/packages/bootstrap/src/app/embedded-search-backend.ts` (29 lines):
//! the default embedded search backend.
//!
//! Difference from the TypeScript: `env` is required (the original falls back to
//! `process.env`).

use zc_contracts::interfaces::execution_port::EmbeddedSearchBackend;
use zc_shared::runtime_env::EnvRecord;
use zc_shared::runtime_tool_runtime::{RuntimeToolId, get_runtime_tool_runtime};

const EMBEDDED_SEARCH_COMMAND_ENV: &str = "ZCODE_EMBEDDED_SEARCH_COMMAND";
const INTERNAL_SEARCH_ENTRYPOINT: &str = "__internal-search";

/// `resolveDefaultEmbeddedSearchBackend({ env })`.
pub fn resolve_default_embedded_search_backend(env: &EnvRecord) -> EmbeddedSearchBackend {
    let read = |name: &str| {
        env.get(name)
            .map(|value| {
                value
                    .trim_matches(zc_json::number::is_js_whitespace)
                    .to_string()
            })
            .filter(|value| !value.is_empty())
    };
    if let Some(command) = read(EMBEDDED_SEARCH_COMMAND_ENV) {
        return EmbeddedSearchBackend::InternalCli {
            command,
            args: Some(vec![INTERNAL_SEARCH_ENTRYPOINT.to_string()]),
            env: None,
        };
    }
    let bfs_runtime = get_runtime_tool_runtime(RuntimeToolId::Bfs);
    let ripgrep_runtime = get_runtime_tool_runtime(RuntimeToolId::Ripgrep);
    let ugrep_runtime = get_runtime_tool_runtime(RuntimeToolId::Ugrep);
    EmbeddedSearchBackend::NativeBinaries {
        find_command: read(bfs_runtime.binary_env_var).unwrap_or_else(|| "bfs".to_string()),
        grep_command: read(ugrep_runtime.binary_env_var).unwrap_or_else(|| "ugrep".to_string()),
        rg_command: read(ripgrep_runtime.binary_env_var).unwrap_or_else(|| "rg".to_string()),
    }
}

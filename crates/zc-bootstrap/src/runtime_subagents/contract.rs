//! Port of `apps/zcode-cli/packages/bootstrap/src/runtime-subagents/contract.ts` (6 lines): what
//! the parser of the subagents is given.

use serde::Deserialize;
use zc_shared::subagent_profile::AgentProfileSource;
use zc_shared::subagent_runtime_config::SubagentRuntimeState;

/// Whose directory a document was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeSubagentDocumentSource {
    /// The user's.
    User,
    /// A project's.
    Project,
}

impl From<RuntimeSubagentDocumentSource> for AgentProfileSource {
    fn from(source: RuntimeSubagentDocumentSource) -> Self {
        match source {
            RuntimeSubagentDocumentSource::User => AgentProfileSource::User,
            RuntimeSubagentDocumentSource::Project => AgentProfileSource::Project,
        }
    }
}

/// One Markdown file, read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RuntimeSubagentDocument {
    /// Its text.
    pub content: String,
    /// Where it stands.
    pub path: String,
    /// What the name of its agent is qualified with.
    #[serde(default)]
    pub namespace: Option<String>,
    /// Whose it is.
    pub source: RuntimeSubagentDocumentSource,
}

/// The loader does the reading of files; this module only parses the texts it is handed, reads
/// nothing from the disk and adds nothing to the snapshot of a host.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RuntimeSubagentConfiguration {
    /// The files.
    pub documents: Vec<RuntimeSubagentDocument>,
    /// What the user switched off and which models they chose.
    pub state: SubagentRuntimeState,
}

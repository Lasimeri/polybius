//! Harness stub (lane o2): the part of o1's `workflow_artifacts.rs` that lane o2 files use,
//! written against the names PORTING.md section 3 predicts. Not part of the crate.

use serde::{Deserialize, Serialize};
use zc_schema::schema::{Schema, enum_, literal, number, object, string};

pub fn workflow_run_artifact_kind_schema() -> Schema {
    enum_(&["file", "markdown", "chart", "table", "metrics", "board"])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunArtifactKind {
    File,
    Markdown,
    Chart,
    Table,
    Metrics,
    Board,
}

pub fn workflow_run_artifact_summary_schema() -> Schema {
    object([
        ("id", string().min(1).max(64)),
        ("kind", workflow_run_artifact_kind_schema()),
        ("title", string().min(1).max(120).optional()),
        ("version", number().int().positive().max(16)),
        ("contentType", string().min(1).max(128).optional()),
        ("bytes", number().int().nonnegative().optional()),
        ("itemCount", number().int().nonnegative().optional()),
        ("primary", literal(true).optional()),
    ])
    .strict()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunArtifactSummary {
    pub id: String,
    pub kind: WorkflowRunArtifactKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
}

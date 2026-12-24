//! Port of `apps/zcode-cli/packages/adapters/src/workflow/index.ts` (329 lines): the file system
//! stores of workflow runs (`<root>/index.json`, `<root>/runs/<runId>/{run.json, events.jsonl,
//! graph.jsonl, artifacts}`) and workflow definitions (`<root>/definitions/<id>.json`); the
//! default root is `<home>/.polybius/cli/workflows`.
//!
//! Differences: blocking (`std::fs`). Every value is validated by the contract's zod schema
//! (`zc_schema::zod3`, ruling R-SCHEMA-1) and written from the typed value, so the key order
//! of a written event, graph record or snapshot is the contract struct's (the original writes
//! the object it was given, in its own key order). An aborted signal answers
//! `PortError::Cancelled` (the original throws the signal's reason, an `AbortError`; its
//! fallback messages apply only to a reason that is not an `Error`, which an
//! `AbortController` never sets). A schema failure's message is the port's zod 3 text; a JSON
//! syntax error is named `SyntaxError` with serde's message; a file system error has the
//! operating system's text. A run of `index.json` that does not have the list item's shape
//! is left out (the original keeps it and fails later when it reads `updatedAt`). The
//! temporary file name of an atomic write is `<path>.<uuid v4>.tmp`, as `randomUUID()`.
//! `homedir()` is read when the default root is asked for, not once at module load.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use zc_contracts::errors::index::parse_as;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::workflow::index::{
    WorkflowDefinition, WorkflowDefinitionStorePort, WorkflowEvent, WorkflowGraphRecord,
    WorkflowRunListItem, WorkflowRunSnapshot, WorkflowStoreListRunsOptions, WorkflowStorePort,
    WorkflowStoreReadLatestRunOptions, WorkflowWrittenFile, workflow_definition_schema,
    workflow_event_schema, workflow_graph_record_schema, workflow_run_snapshot_schema,
};
use zc_rt::CancelToken;

use crate::commands::index::compare_names;

const WORKFLOW_DEFINITION_FILE_EXTENSION: &str = ".json";

/// `NodeWorkflowStoreOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeWorkflowStoreOptions {
    pub root_dir: Option<String>,
}

/// `NodeWorkflowDefinitionStoreOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeWorkflowDefinitionStoreOptions {
    pub definitions_dir: Option<String>,
    pub root_dir: Option<String>,
}

/// `NodeWorkflowStore`.
#[derive(Debug, Clone)]
pub struct NodeWorkflowStore {
    root_dir: String,
}

impl NodeWorkflowStore {
    /// `new NodeWorkflowStore(options)`.
    pub fn new(options: NodeWorkflowStoreOptions) -> NodeWorkflowStore {
        NodeWorkflowStore {
            root_dir: options.root_dir.unwrap_or_else(get_default_workflow_root),
        }
    }

    /// `upsertIndex`: the snapshot's row first, the newest `updatedAt` first.
    fn upsert_index(
        &self,
        snapshot: &WorkflowRunSnapshot,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        let runs = self.read_index(cancel)?;
        let item = WorkflowRunListItem {
            completed_at: snapshot.completed_at.clone(),
            created_at: snapshot.created_at.clone(),
            cwd: snapshot.cwd.clone(),
            kind: snapshot.kind.clone(),
            run_id: snapshot.run_id.clone(),
            status: snapshot.status,
            task: snapshot.task.clone(),
            updated_at: snapshot.updated_at.clone(),
        };
        let mut next_runs = vec![item];
        next_runs.extend(runs.into_iter().filter(|run| run.run_id != snapshot.run_id));
        next_runs.sort_by(|a, b| compare_names(&b.updated_at, &a.updated_at));
        write_json_file(
            &self.index_path(),
            &serde_json::json!({ "runs": next_runs }),
            cancel,
        )
    }

    /// `readIndex`: the runs of `index.json`; none for a missing file or a missing list.
    fn read_index(&self, cancel: &CancelToken) -> Result<Vec<WorkflowRunListItem>, PortError> {
        let Some(parsed) = read_json(&self.index_path(), cancel)? else {
            return Ok(Vec::new());
        };
        Ok(match parsed.get("runs") {
            Some(Value::Array(runs)) => runs
                .iter()
                .filter_map(|run| serde_json::from_value(run.clone()).ok())
                .collect(),
            _ => Vec::new(),
        })
    }

    fn events_path(&self, run_id: &str) -> PathBuf {
        self.run_root(run_id).join("events.jsonl")
    }

    fn graph_path(&self, run_id: &str) -> PathBuf {
        self.run_root(run_id).join("graph.jsonl")
    }

    fn index_path(&self) -> PathBuf {
        Path::new(&self.root_dir).join("index.json")
    }

    fn run_root(&self, run_id: &str) -> PathBuf {
        Path::new(&self.root_dir)
            .join("runs")
            .join(sanitize_path_segment(run_id))
    }

    fn snapshot_path(&self, run_id: &str) -> PathBuf {
        self.run_root(run_id).join("run.json")
    }
}

impl WorkflowStorePort for NodeWorkflowStore {
    /// `appendEvent`.
    fn append_event(&self, event: &WorkflowEvent, cancel: &CancelToken) -> Result<(), PortError> {
        throw_if_aborted(cancel)?;
        let value = validated(event, &workflow_event_schema())?;
        append_json_line(&self.events_path(&event.run_id), &value, cancel)
    }

    /// `appendGraphRecord`.
    fn append_graph_record(
        &self,
        run_id: &str,
        record: &WorkflowGraphRecord,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        throw_if_aborted(cancel)?;
        let value = validated(record, &workflow_graph_record_schema())?;
        append_json_line(&self.graph_path(run_id), &value, cancel)
    }

    /// `listRuns`: filtered by `cwd` and `kind`, newest `updatedAt` first, at most `limit`.
    fn list_runs(
        &self,
        options: &WorkflowStoreListRunsOptions,
        cancel: &CancelToken,
    ) -> Result<Vec<WorkflowRunListItem>, PortError> {
        throw_if_aborted(cancel)?;
        let mut runs: Vec<WorkflowRunListItem> = self
            .read_index(cancel)?
            .into_iter()
            .filter(|run| {
                options.cwd.as_ref().is_none_or(|cwd| &run.cwd == cwd)
                    && options.kind.as_ref().is_none_or(|kind| &run.kind == kind)
            })
            .collect();
        runs.sort_by(|a, b| compare_names(&b.updated_at, &a.updated_at));
        if let Some(limit) = options.limit {
            runs.truncate(js_slice_end(runs.len(), limit));
        }
        Ok(runs)
    }

    /// `readEvents`.
    fn read_events(
        &self,
        run_id: &str,
        cancel: &CancelToken,
    ) -> Result<Vec<WorkflowEvent>, PortError> {
        throw_if_aborted(cancel)?;
        read_json_lines(&self.events_path(run_id), cancel)?
            .iter()
            .map(|line| parse_typed(&workflow_event_schema(), line))
            .collect()
    }

    /// `readLatestRun`.
    fn read_latest_run(
        &self,
        options: &WorkflowStoreReadLatestRunOptions,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowRunSnapshot>, PortError> {
        let latest = self.list_runs(
            &WorkflowStoreListRunsOptions {
                cwd: options.cwd.clone(),
                kind: options.kind.clone(),
                limit: Some(1),
            },
            cancel,
        )?;
        match latest.first() {
            Some(latest) => self.read_run(&latest.run_id, cancel),
            None => Ok(None),
        }
    }

    /// `readRun`.
    fn read_run(
        &self,
        run_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowRunSnapshot>, PortError> {
        throw_if_aborted(cancel)?;
        match read_json(&self.snapshot_path(run_id), cancel)? {
            Some(parsed) => parse_typed(&workflow_run_snapshot_schema(), &parsed).map(Some),
            None => Ok(None),
        }
    }

    /// `writeArtifact`: the path must stay inside the run directory.
    fn write_artifact(
        &self,
        run_id: &str,
        relative_path: &str,
        content: &str,
        cancel: &CancelToken,
    ) -> Result<WorkflowWrittenFile, PortError> {
        throw_if_aborted(cancel)?;
        let safe_relative_path = normalize_relative_path(relative_path)?;
        let path = join(&self.run_root(run_id), &safe_relative_path);
        write_text_file(Path::new(&path), content, cancel)?;
        Ok(WorkflowWrittenFile {
            path,
            relative_path: safe_relative_path,
        })
    }

    /// `writeReport`: the artifact `report.md`.
    fn write_report(
        &self,
        run_id: &str,
        content: &str,
        cancel: &CancelToken,
    ) -> Result<WorkflowWrittenFile, PortError> {
        self.write_artifact(run_id, "report.md", content, cancel)
    }

    /// `writeSnapshot`: `run.json`, then the index row.
    fn write_snapshot(
        &self,
        snapshot: &WorkflowRunSnapshot,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        throw_if_aborted(cancel)?;
        let value = validated(snapshot, &workflow_run_snapshot_schema())?;
        write_json_file(&self.snapshot_path(&snapshot.run_id), &value, cancel)?;
        self.upsert_index(snapshot, cancel)
    }
}

/// `createNodeWorkflowStore`.
pub fn create_node_workflow_store(options: NodeWorkflowStoreOptions) -> NodeWorkflowStore {
    NodeWorkflowStore::new(options)
}

/// `NodeWorkflowDefinitionStore`.
#[derive(Debug, Clone)]
pub struct NodeWorkflowDefinitionStore {
    definitions_dir: String,
}

impl NodeWorkflowDefinitionStore {
    /// `new NodeWorkflowDefinitionStore(options)`.
    pub fn new(options: NodeWorkflowDefinitionStoreOptions) -> NodeWorkflowDefinitionStore {
        let definitions_dir = options.definitions_dir.unwrap_or_else(|| {
            let root = options.root_dir.unwrap_or_else(get_default_workflow_root);
            join(Path::new(&root), "definitions")
        });
        NodeWorkflowDefinitionStore { definitions_dir }
    }

    fn definition_path(&self, definition_id: &str) -> PathBuf {
        Path::new(&self.definitions_dir).join(format!(
            "{definition_id}{WORKFLOW_DEFINITION_FILE_EXTENSION}"
        ))
    }
}

impl WorkflowDefinitionStorePort for NodeWorkflowDefinitionStore {
    /// `listDefinitions`: every `*.json` of the directory, by id; a missing directory is empty.
    fn list_definitions(&self, cancel: &CancelToken) -> Result<Vec<WorkflowDefinition>, PortError> {
        throw_if_aborted(cancel)?;
        let entries: Vec<String> = match std::fs::read_dir(&self.definitions_dir) {
            Ok(entries) => entries
                .map(|entry| {
                    entry
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .map_err(fs_error)
                })
                .collect::<Result<_, _>>()?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(fs_error(error)),
        };

        let mut definition_ids: Vec<String> = entries
            .iter()
            .filter(|entry| extname(entry) == WORKFLOW_DEFINITION_FILE_EXTENSION)
            .map(|entry| parse_name(entry))
            .collect();
        definition_ids.sort_by(|a, b| compare_names(a, b));
        let mut definitions = Vec::new();
        for definition_id in definition_ids {
            if let Some(definition) = self.read_definition(&definition_id, cancel)? {
                definitions.push(definition);
            }
        }
        Ok(definitions)
    }

    /// `readDefinition`: `None` for a missing file; the file must declare the id it is named
    /// after.
    fn read_definition(
        &self,
        definition_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowDefinition>, PortError> {
        throw_if_aborted(cancel)?;
        validate_definition_id(definition_id)?;
        let Some(parsed) = read_json(&self.definition_path(definition_id), cancel)? else {
            return Ok(None);
        };
        let definition: WorkflowDefinition = parse_typed(&workflow_definition_schema(), &parsed)?;
        if definition.definition_id != definition_id {
            return Err(PortError::failed(format!(
                "Workflow definition id mismatch: requested {definition_id}, file declares {}",
                definition.definition_id
            )));
        }
        Ok(Some(definition))
    }
}

/// `createNodeWorkflowDefinitionStore`.
pub fn create_node_workflow_definition_store(
    options: NodeWorkflowDefinitionStoreOptions,
) -> NodeWorkflowDefinitionStore {
    NodeWorkflowDefinitionStore::new(options)
}

/// `getDefaultWorkflowRoot`: `<home>/.polybius/cli/workflows`.
pub fn get_default_workflow_root() -> String {
    zc_libs::fsx::home_dir()
        .unwrap_or_default()
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
        .join("cli")
        .join("workflows")
        .display()
        .to_string()
}

/// `getDefaultWorkflowDefinitionsRoot`.
pub fn get_default_workflow_definitions_root() -> String {
    join(Path::new(&get_default_workflow_root()), "definitions")
}

/// `Schema.parse(value)` of a typed value: the value as JSON when it passes.
fn validated<T: Serialize>(value: &T, schema: &zc_schema::Schema) -> Result<Value, PortError> {
    let json = serde_json::to_value(value).map_err(|error| PortError::failed(error.to_string()))?;
    zc_schema::zod3::parse(schema, &json).map_err(|error| PortError::Failed {
        name: "ZodError".to_string(),
        message: error.to_string(),
    })?;
    Ok(json)
}

/// `Schema.parse(value)` into the inferred type.
fn parse_typed<T: DeserializeOwned>(
    schema: &zc_schema::Schema,
    value: &Value,
) -> Result<T, PortError> {
    parse_as(schema, value).map_err(|error| PortError::Failed {
        name: "ZodError".to_string(),
        message: error.to_string(),
    })
}

/// `appendJsonLine`.
fn append_json_line(path: &Path, value: &Value, cancel: &CancelToken) -> Result<(), PortError> {
    use std::io::Write;
    throw_if_aborted(cancel)?;
    create_parent(path)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(fs_error)?;
    file.write_all(format!("{}\n", zc_json::stringify::to_string(value)).as_bytes())
        .map_err(fs_error)
}

/// `readJson`: `None` for a missing file.
fn read_json(path: &Path, cancel: &CancelToken) -> Result<Option<Value>, PortError> {
    throw_if_aborted(cancel)?;
    let content = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(fs_error(error)),
    };
    json_parse(&content).map(Some)
}

/// `readJsonLines`: every non-blank line parsed; none for a missing file.
fn read_json_lines(path: &Path, cancel: &CancelToken) -> Result<Vec<Value>, PortError> {
    throw_if_aborted(cancel)?;
    let content = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fs_error(error)),
    };
    content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| {
            !line
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        })
        .map(json_parse)
        .collect()
}

/// `writeJsonFile`: two-space indented JSON and a newline.
fn write_json_file(path: &Path, value: &Value, cancel: &CancelToken) -> Result<(), PortError> {
    write_text_file(
        path,
        &format!("{}\n", zc_json::stringify::to_string_pretty(value, 2)),
        cancel,
    )
}

/// `writeTextFile`: written to a temporary file beside the target, then renamed over it.
fn write_text_file(path: &Path, content: &str, cancel: &CancelToken) -> Result<(), PortError> {
    throw_if_aborted(cancel)?;
    create_parent(path)?;
    let temp_path = PathBuf::from(format!(
        "{}.{}.tmp",
        path.display(),
        zc_libs::ids::uuid_v4()
    ));
    std::fs::write(&temp_path, content).map_err(fs_error)?;
    std::fs::rename(&temp_path, path).map_err(fs_error)
}

fn create_parent(path: &Path) -> Result<(), PortError> {
    match path.parent() {
        Some(parent) => std::fs::create_dir_all(parent).map_err(fs_error),
        None => Ok(()),
    }
}

/// `normalizeRelativePath`: node's `normalize`; an absolute path or one that leaves the run
/// directory is refused.
fn normalize_relative_path(value: &str) -> Result<String, PortError> {
    let normalized = normalize(value);
    if normalized.starts_with('/')
        || normalized == ".."
        || normalized.starts_with("..\\")
        || normalized.starts_with("../")
    {
        return Err(PortError::failed(format!(
            "Workflow artifact path must stay inside the run directory: {value}"
        )));
    }
    Ok(normalized)
}

/// `sanitizePathSegment`: characters outside `[a-zA-Z0-9._-]` become `_`, at most 120 UTF-16
/// units, `unknown` when empty.
fn sanitize_path_segment(value: &str) -> String {
    let replaced: String = value
        .chars()
        .flat_map(|c| {
            let keep = c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
            // Each UTF-16 unit of a character outside the class is replaced on its own.
            let count = if keep { 1 } else { c.len_utf16() };
            std::iter::repeat_n(if keep { c } else { '_' }, count)
        })
        .collect();
    let sliced = zc_json::utf16::slice(&replaced, 0, 120);
    if sliced.is_empty() {
        "unknown".to_string()
    } else {
        sliced
    }
}

/// `validateDefinitionId`.
fn validate_definition_id(value: &str) -> Result<(), PortError> {
    let valid = !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && normalize(value) == value
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if valid {
        Ok(())
    } else {
        Err(PortError::failed(format!(
            "Workflow definition id must be a file-safe name: {value}"
        )))
    }
}

/// `throwIfAborted`.
fn throw_if_aborted(cancel: &CancelToken) -> Result<(), PortError> {
    cancel.check().map_err(|error| match error {
        zc_rt::RtError::Cancelled(reason) => PortError::Cancelled(reason),
        other => PortError::failed(other.to_string()),
    })
}

fn fs_error(error: std::io::Error) -> PortError {
    PortError::failed(error.to_string())
}

/// `JSON.parse`.
fn json_parse(text: &str) -> Result<Value, PortError> {
    serde_json::from_str(text).map_err(|error| PortError::Failed {
        name: "SyntaxError".to_string(),
        message: error.to_string(),
    })
}

/// The end index of `array.slice(0, limit)`.
fn js_slice_end(len: usize, limit: i64) -> usize {
    let len_i = i64::try_from(len).unwrap_or(i64::MAX);
    let end = if limit < 0 {
        (len_i + limit).max(0)
    } else {
        limit.min(len_i)
    };
    usize::try_from(end).unwrap_or(0)
}

/// node's `path.join(base, relative)` for a normalized relative path.
fn join(base: &Path, relative: &str) -> String {
    normalize(&format!("{}/{relative}", base.display()))
}

/// node's posix `path.normalize`: `.` dropped, `..` folded (kept at the start of a relative
/// path), repeated slashes collapsed, a trailing slash kept, `.` for an empty result.
fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let mut out = parts.join("/");
    if out.is_empty() && !absolute {
        out.push('.');
    }
    if trailing && !out.is_empty() {
        out.push('/');
    }
    if absolute {
        out.insert(0, '/');
    }
    out
}

/// node's `path.extname`.
fn extname(name: &str) -> &str {
    let base = name.trim_start_matches('.');
    match base.rfind('.') {
        Some(index) => &base[index..],
        None => "",
    }
}

/// node's `path.parse(name).name`: the base name without its extension.
fn parse_name(name: &str) -> String {
    let ext = extname(name);
    name[..name.len() - ext.len()].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PROBE: &str = include_str!("../../../../lanes/t20/workflow_probe.out");
    const OWN: [&str; 2] = ["Workflow artifact path", "Workflow definition id"];

    fn scratch() -> PathBuf {
        std::env::current_exe()
            .expect("the test executable has a path")
            .parent()
            .expect("it is in a directory")
            .join(format!("workflow-{}", std::process::id()))
    }

    fn strategy() -> Value {
        json!({
            "clarify": { "confidenceThreshold": 0.8, "maxRounds": 3, "minRounds": 1 },
            "executor": { "drainingChangeHours": 1, "frontierTarget": 3, "maxConcurrentLoops": 2,
                "maxConsecutiveErrors": 3, "maxPlannerRuns": 10 },
            "finalCritic": { "maxIterations": 3 },
            "reactLoop": { "maxRounds": 30 }
        })
    }

    fn snapshot(run_id: &str, cwd: &str, updated_at: &str, status: &str) -> WorkflowRunSnapshot {
        parse_as(
            &workflow_run_snapshot_schema(),
            &json!({
                "activities": [], "artifacts": [], "createdAt": "2026-05-06T00:00:00.000Z",
                "cwd": cwd,
                "graph": { "edges": [], "nodes": [{ "dependsOn": [], "id": "task:scan",
                    "kind": "task", "status": "pending", "title": "Scan" }] },
                "kind": "audit", "phaseOrder": ["exec"],
                "phases": [{ "phase": "exec", "status": "pending" }],
                "recoveryActions": [], "runId": run_id, "schemaVersion": 1, "sessionLinks": [],
                "status": status, "strategy": strategy(), "task": format!("task {run_id}"),
                "updatedAt": updated_at
            }),
        )
        .expect("a valid snapshot")
    }

    fn definition(id: &str) -> String {
        zc_json::stringify::to_string(&json!({
            "definitionId": id, "definitionVersion": "1", "kind": "audit",
            "phaseOrder": ["inspect", "complete"],
            "phases": [
                { "description": "Inspect.", "phase": "inspect", "title": "Inspect" },
                { "behavior": "complete", "description": "Report.", "phase": "complete",
                  "title": "Complete" }
            ],
            "strategy": strategy(), "title": format!("Workflow {id}")
        }))
    }

    /// The row of site `workflow` in lanes/t23/locale_compare_probe.out: the original under node.
    #[test]
    fn the_order_of_definitions_equals_the_original() {
        let root = scratch().with_file_name(format!("workflow-order-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("mkdir");
        let record = include_str!("../../../../lanes/t23/locale_compare_probe.out");
        let row: Value = record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .find(|row| row["site"] == "workflow")
            .expect("the row");
        let ids = row["names"].as_array().expect("names");
        assert_eq!(ids.len(), 13);
        for id in ids.iter().filter_map(Value::as_str) {
            std::fs::write(root.join(format!("{id}.json")), definition(id)).expect("write");
        }
        let store = NodeWorkflowDefinitionStore::new(NodeWorkflowDefinitionStoreOptions {
            definitions_dir: Some(root.to_string_lossy().into_owned()),
            root_dir: None,
        });
        let listed = store.list_definitions(&CancelToken::new());
        std::fs::remove_dir_all(&root).expect("remove the scratch directory");
        let listed: Vec<String> = listed
            .unwrap_or_else(|error| panic!("{error}"))
            .into_iter()
            .map(|definition| definition.definition_id)
            .collect();
        // The key and the first place that differs, never the row.
        let out = row["out"].as_array().expect("out");
        assert_eq!(listed.len(), out.len(), "workflow: the number of ids");
        let place = listed.iter().zip(out).position(|(own, node)| node != own);
        assert_eq!(place, None, "workflow: the first place that differs");
    }

    /// The probe's `row`: the value as JSON, or the error as the probe prints it.
    fn row<T: Serialize>(root: &str, name: &str, result: Result<T, PortError>) -> String {
        let text = match result {
            Ok(value) => {
                let value = serde_json::to_value(value).expect("serializes");
                let value = if value.is_null() && name.starts_with("write")
                    || name.starts_with("rewrite")
                    || name.starts_with("append")
                {
                    json!("undefined")
                } else {
                    value
                };
                zc_json::stringify::to_string(&value)
            }
            Err(PortError::Failed {
                name: error,
                message,
            }) => {
                if OWN.iter().any(|p| message.starts_with(p)) {
                    format!("error {message}")
                } else {
                    format!("error {error}")
                }
            }
            Err(other) => format!("error {other:?}"),
        };
        format!("{name}\t{}", text.replace(root, "<root>"))
    }

    #[test]
    fn stores_equal_the_original() {
        let base = scratch();
        let root = base.display().to_string();
        let c = CancelToken::new();
        let store = create_node_workflow_store(NodeWorkflowStoreOptions {
            root_dir: Some(base.join("store").display().to_string()),
        });
        let list = |cwd: Option<&str>, kind: Option<&str>, limit: Option<i64>| {
            store.list_runs(
                &WorkflowStoreListRunsOptions {
                    cwd: cwd.map(String::from),
                    kind: kind.map(String::from),
                    limit,
                },
                &c,
            )
        };
        let mut lines = vec![row(&root, "list empty", list(None, None, None))];
        let writes = [
            (
                "write a",
                "wf_a",
                "/repo",
                "2026-05-06T00:00:01.000Z",
                "running",
            ),
            (
                "write b",
                "wf/b c",
                "/other",
                "2026-05-06T00:00:03.000Z",
                "completed",
            ),
            (
                "write c",
                "wf_c",
                "/repo",
                "2026-05-06T00:00:02.000Z",
                "running",
            ),
            (
                "rewrite a",
                "wf_a",
                "/repo",
                "2026-05-06T00:00:04.000Z",
                "completed",
            ),
        ];
        for (name, id, cwd, at, status) in writes {
            let result = store.write_snapshot(&snapshot(id, cwd, at, status), &c);
            lines.push(row(&root, name, result));
        }
        // A snapshot that fails its schema cannot be typed: the validation the method runs.
        let invalid = validated(&json!({ "runId": "x" }), &workflow_run_snapshot_schema());
        lines.push(row(&root, "write invalid", invalid.map(|_| ())));
        lines.push(row(&root, "list all", list(None, None, None)));
        lines.push(row(
            &root,
            "list repo limit 1",
            list(Some("/repo"), None, Some(1)),
        ));
        lines.push(row(
            &root,
            "list kind other",
            list(None, Some("other"), None),
        ));
        lines.push(row(&root, "list limit -1", list(None, None, Some(-1))));
        let latest = |cwd: &str| {
            store.read_latest_run(
                &WorkflowStoreReadLatestRunOptions {
                    cwd: Some(cwd.into()),
                    kind: None,
                },
                &c,
            )
        };
        lines.push(row(
            &root,
            "latest other",
            latest("/other").map(|s| s.map(|s| s.run_id)),
        ));
        lines.push(row(&root, "latest none", latest("/none")));
        lines.push(row(&root, "read missing", store.read_run("nope", &c)));
        let status = store.read_run("wf/b c", &c).map(|s| s.map(|s| s.status));
        lines.push(row(&root, "read b status", status));
        let event: WorkflowEvent = parse_as(
            &workflow_event_schema(),
            &json!({ "kind": "audit", "message": "go", "runId": "wf_a",
                "timestamp": "2026-05-06T00:00:05.000Z", "type": "run_started" }),
        )
        .expect("an event");
        lines.push(row(&root, "append event", store.append_event(&event, &c)));
        let second: WorkflowEvent = parse_as(
            &workflow_event_schema(),
            &json!({ "kind": "audit", "runId": "wf_a",
                "timestamp": "2026-05-06T00:00:05.000Z", "type": "run_completed" }),
        )
        .expect("an event");
        lines.push(row(
            &root,
            "append event 2",
            store.append_event(&second, &c),
        ));
        let bad = validated(
            &json!({ "kind": "audit", "runId": "wf_a",
                "timestamp": "2026-05-06T00:00:05.000Z", "type": "nope" }),
            &workflow_event_schema(),
        );
        lines.push(row(&root, "append bad event", bad.map(|_| ())));
        let types = store
            .read_events("wf_a", &c)
            .map(|events| events.into_iter().map(|e| e.type_).collect::<Vec<_>>());
        lines.push(row(&root, "read events", types));
        lines.push(row(&root, "read no events", store.read_events("wf_c", &c)));
        let artifacts = [
            ("artifact", "wf_a", "notes/./a//b.md"),
            ("artifact dotdot", "wf_a", "x/../../y"),
            ("artifact absolute", "wf_a", "/etc/x"),
            ("artifact folded", "wf_a", "x/../y/"),
        ];
        for (name, id, path) in artifacts {
            lines.push(row(&root, name, store.write_artifact(id, path, "A", &c)));
        }
        lines.push(row(
            &root,
            "report",
            store.write_report("wf_a", "# Report\n", &c),
        ));
        let long_id = "\u{e9}".repeat(130);
        lines.push(row(
            &root,
            "segment",
            store.write_artifact(&long_id, "r.md", "R", &c),
        ));
        lines.push(row(
            &root,
            "segment empty",
            store.write_artifact("", "r.md", "R", &c),
        ));
        let read = |p: &str| std::fs::read_to_string(base.join(p)).expect("the file");
        lines.push(format!(
            "index\t{}",
            zc_json::stringify::quote(&read("store/index.json"))
        ));
        let mut runs: Vec<String> = std::fs::read_dir(base.join("store/runs"))
            .expect("runs")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        runs.sort();
        lines.push(format!(
            "runs\t{}",
            zc_json::stringify::to_string(&json!(runs))
        ));
        let events = read("store/runs/wf_a/events.jsonl");
        lines.push(format!(
            "events file\t{}",
            zc_json::stringify::quote(&events)
        ));

        let defs = base.join("defs");
        let definitions =
            create_node_workflow_definition_store(NodeWorkflowDefinitionStoreOptions {
                definitions_dir: Some(defs.display().to_string()),
                root_dir: None,
            });
        lines.push(row(
            &root,
            "defs missing dir",
            definitions.list_definitions(&c),
        ));
        std::fs::create_dir_all(&defs).expect("mkdir");
        std::fs::write(defs.join("b-two.json"), definition("b-two")).expect("write");
        std::fs::write(defs.join("a_one.json"), definition("a_one")).expect("write");
        std::fs::write(defs.join("notes.txt"), "x").expect("write");
        std::fs::write(defs.join(".json"), "{}").expect("write");
        let titles = definitions
            .list_definitions(&c)
            .map(|d| d.into_iter().map(|d| d.title).collect::<Vec<_>>());
        lines.push(row(&root, "defs list", titles));
        std::fs::write(defs.join("c.json"), definition("other")).expect("write");
        lines.push(row(
            &root,
            "defs mismatch",
            definitions.list_definitions(&c),
        ));
        for (name, id) in [
            ("def bad id", "a/b"),
            ("def dot id", ".."),
            ("def space id", "a b"),
            ("def missing", "zzz"),
        ] {
            lines.push(row(&root, name, definitions.read_definition(id, &c)));
        }
        std::fs::write(defs.join("broken.json"), "{").expect("write");
        lines.push(row(
            &root,
            "def broken",
            definitions.read_definition("broken", &c),
        ));

        let rows: Vec<&str> = PROBE.lines().collect();
        assert_eq!(lines, rows);
    }

    #[test]
    fn node_path_helpers() {
        assert_eq!(normalize("notes/./a//b.md"), "notes/a/b.md");
        assert_eq!(normalize("x/../../y"), "../y");
        assert_eq!(normalize(""), ".");
        assert_eq!(normalize("/a/../.."), "/");
        assert_eq!(extname(".json"), "");
        assert_eq!(extname("a.b.json"), ".json");
        assert_eq!(parse_name("a.b.json"), "a.b");
    }

    #[test]
    fn the_default_root_is_under_home() {
        let home = zc_libs::fsx::home_dir().expect("./x test sets HOME");
        let expected = home
            .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
            .join("cli/workflows");
        assert_eq!(get_default_workflow_root(), expected.display().to_string());
        assert_eq!(
            get_default_workflow_definitions_root(),
            expected.join("definitions").display().to_string()
        );
    }
}

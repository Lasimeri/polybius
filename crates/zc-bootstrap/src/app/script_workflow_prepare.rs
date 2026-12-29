//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-prepare.ts` (46 lines): the
//! record of a script workflow's run, new or resumed.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: its caller is the script workflow runtime, which is
//! not ported.
//!
//! The definition is written FIRST, as in the original: also when the run to resume is then not
//! found, and when the arguments are then refused.
//!
//! No cancel token: the store's methods take none, and nothing else here can wait.
//!
//! Differences from the TypeScript:
//! - The home, the directory of the process and the source of a new run's id are handed in. The
//!   caller gives `zc_libs::ids::uuid_v4` for the last.
//! - Two are inherited: the folder that is the project's and the user's at once gives "user"
//!   (`infer_script_workflow_scope`), and arguments nested deeper than the hash goes are refused
//!   (`stable_hash`).
//!
//! Rows: lanes/t23/script_workflow_prepare_probe.out.

use serde_json::Value;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::workflow::script::{
    CreateScriptWorkflowRunInput, ScriptWorkflowRunRecord, ScriptWorkflowSource,
    ScriptWorkflowStorePort, UpsertScriptWorkflowDefinitionInput,
};
use zc_json::Maybe;

use super::script_workflow_format::empty_script_workflow_stats;
use super::script_workflow_meta::{StableValue, WorkflowScriptDocument, stable_hash};
use super::script_workflow_utils::infer_script_workflow_scope;

/// The input of [`prepare_script_workflow_run`]. It holds a script and a user's arguments: no debug
/// text.
pub struct PrepareScriptWorkflowRunInput<'a> {
    /// `null` and no arguments at all are two things: only the first has a hash.
    pub args: Maybe<Value>,
    pub document: &'a WorkflowScriptDocument,
    pub parent_session_id: SessionId,
    /// The run to go on with; an empty text is none.
    pub resume_from_run_id: Option<&'a str>,
    /// The id of a new run; an empty text stays one.
    pub run_id: Option<String>,
    pub store: &'a dyn ScriptWorkflowStorePort,
    pub working_directory: &'a str,
    pub home: &'a str,
    /// The directory of the process.
    pub cwd: &'a str,
    /// Answers a new UUID.
    pub random_uuid: &'a dyn Fn() -> String,
}

/// `prepareScriptWorkflowRun`.
pub fn prepare_script_workflow_run(
    input: PrepareScriptWorkflowRunInput<'_>,
) -> Result<ScriptWorkflowRunRecord, PortError> {
    let WorkflowScriptDocument {
        hash, meta, path, ..
    } = input.document;
    let script = stable_hash(&StableValue::Text(&format!("{path}:{hash}")))?;
    let directory = input.working_directory;
    let scope = infer_script_workflow_scope(path, directory, input.home, input.cwd);
    let definition =
        input
            .store
            .upsert_script_workflow_definition(UpsertScriptWorkflowDefinitionInput {
                enabled: None,
                id: format!("script_{}", &script[..24]),
                meta: meta.clone(),
                name: meta.name.clone(),
                scope: Some(scope),
                script_hash: hash.clone(),
                script_path: Some(path.clone()),
                source: ScriptWorkflowSource::User,
                trusted: None,
            })?;
    if let Some(run_id) = input.resume_from_run_id.filter(|id| !id.is_empty()) {
        let existing = input.store.get_script_workflow_run(run_id)?;
        let missing = || PortError::failed(format!("Workflow run not found: {run_id}"));
        return existing.ok_or_else(missing);
    }
    let args_hash = match &input.args {
        Maybe::Absent => None,
        Maybe::Null => Some(stable_hash(&StableValue::Json(&Value::Null))?),
        Maybe::Value(args) => Some(stable_hash(&StableValue::Json(args))?),
    };
    let new_id = || format!("wf_{}", (input.random_uuid)());
    input
        .store
        .create_script_workflow_run(CreateScriptWorkflowRunInput {
            args: input.args,
            args_hash,
            budget_total: None,
            cwd: directory.to_string(),
            definition_id: Some(definition.id),
            id: input.run_id.unwrap_or_else(new_id),
            name: meta.name.clone(),
            parent_session_id: Some(input.parent_session_id),
            script_hash: hash.clone(),
            script_path: Some(path.clone()),
            stats: Some(empty_script_workflow_stats()),
            status: None,
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_contracts::workflow::script::*;
    use zc_shared::data_root::{ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME};
    use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

    use super::super::script_workflow_meta::{StableValue, stable_hash};
    use super::*;

    const HOME: &str = "/user";
    const CWD: &str = "/work/project";

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("the shape of its type")
    }

    /// The store of a row, which writes down what it is asked.
    struct Store<'a> {
        row: &'a Value,
        log: &'a Mutex<Vec<Value>>,
    }

    impl Store<'_> {
        fn asked(&self, method: &str, input: Value) -> Result<(), PortError> {
            self.log
                .lock()
                .expect("the log")
                .push(json!([method, input]));
            match self.row["store"]["fails"] == method {
                true => Err(PortError::failed("disk")),
                false => Ok(()),
            }
        }
    }

    impl ScriptWorkflowStorePort for Store<'_> {
        fn upsert_script_workflow_definition(
            &self,
            input: UpsertScriptWorkflowDefinitionInput,
        ) -> Result<ScriptWorkflowDefinitionRecord, PortError> {
            self.asked("upsertScriptWorkflowDefinition", json!(input))?;
            let stored = self.row["store"]["definitionId"].as_str();
            Ok(ScriptWorkflowDefinitionRecord {
                enabled: true,
                id: stored.unwrap_or(&input.id).to_string(),
                meta: input.meta,
                name: input.name,
                scope: ScriptWorkflowDefinitionScope::Explicit,
                script_hash: input.script_hash,
                script_path: input.script_path,
                source: input.source,
                time_created: 1,
                time_updated: 1,
                trusted: true,
            })
        }

        fn get_script_workflow_run(
            &self,
            run_id: &str,
        ) -> Result<Option<ScriptWorkflowRunRecord>, PortError> {
            self.asked("getScriptWorkflowRun", json!(run_id))?;
            Ok(self.row["store"].get("existing").cloned().map(typed))
        }

        fn create_script_workflow_run(
            &self,
            input: CreateScriptWorkflowRunInput,
        ) -> Result<ScriptWorkflowRunRecord, PortError> {
            self.asked("createScriptWorkflowRun", json!(input))?;
            Ok(typed(json!({
                "budgetSpent": 0, "createdAt": 1, "cwd": "/w", "id": input.id, "kind": "script",
                "name": "n", "scriptHash": "h", "status": "pending", "updatedAt": 2,
            })))
        }

        fn append_script_workflow_event(
            &self,
            _: AppendScriptWorkflowEventInput,
        ) -> Result<ScriptWorkflowEventRecord, PortError> {
            unreachable!("a run is only prepared")
        }

        fn create_script_workflow_activity(
            &self,
            _: CreateScriptWorkflowActivityInput,
        ) -> Result<ScriptWorkflowActivityRecord, PortError> {
            unreachable!("a run is only prepared")
        }

        fn create_session_task_link(
            &self,
            _: CreateSessionTaskLinkInput,
        ) -> Result<SessionTaskLinkRecord, PortError> {
            unreachable!("a run is only prepared")
        }

        fn find_cached_script_workflow_activity(
            &self,
            _: FindCachedScriptWorkflowActivityInput,
        ) -> Result<Option<ScriptWorkflowActivityRecord>, PortError> {
            unreachable!("a run is only prepared")
        }

        fn list_script_workflow_activities(
            &self,
            _: ListScriptWorkflowActivitiesInput,
        ) -> Result<Vec<ScriptWorkflowActivityRecord>, PortError> {
            unreachable!("a run is only prepared")
        }

        fn list_script_workflow_events(
            &self,
            _: ListScriptWorkflowEventsInput,
        ) -> Result<Vec<ScriptWorkflowEventRecord>, PortError> {
            unreachable!("a run is only prepared")
        }

        fn list_script_workflow_runs(
            &self,
            _: Option<ListScriptWorkflowRunsInput>,
        ) -> Result<Vec<ScriptWorkflowRunRecord>, PortError> {
            unreachable!("a run is only prepared")
        }

        fn update_script_workflow_activity(
            &self,
            _: UpdateScriptWorkflowActivityInput,
        ) -> Result<ScriptWorkflowActivityRecord, PortError> {
            unreachable!("a run is only prepared")
        }

        fn update_script_workflow_run(
            &self,
            _: UpdateScriptWorkflowRunInput,
        ) -> Result<ScriptWorkflowRunRecord, PortError> {
            unreachable!("a run is only prepared")
        }
    }

    /// What a row answers and what its doubles were asked, both in the form of the record.
    fn play(row: &Value, args: Maybe<Value>) -> (Value, Value) {
        let log = Mutex::new(Vec::new());
        let input = &row["input"];
        let text = |value: &Value| value.as_str().expect("a text").to_string();
        let given = &input["document"];
        let document = WorkflowScriptDocument {
            body: text(&given["body"]),
            content: text(&given["content"]),
            hash: text(&given["hash"]),
            meta: typed(given["meta"].clone()),
            path: text(&given["path"]),
        };
        let run = prepare_script_workflow_run(PrepareScriptWorkflowRunInput {
            args,
            document: &document,
            parent_session_id: typed(input["parentSessionId"].clone()),
            resume_from_run_id: input["resumeFromRunId"].as_str(),
            run_id: input.get("runId").map(text),
            store: &Store { row, log: &log },
            working_directory: &text(&input["workingDirectory"]),
            home: HOME,
            cwd: CWD,
            random_uuid: &|| {
                log.lock().expect("the log").push(json!(["randomUUID"]));
                "00000000-0000-4000-8000-000000000001".to_string()
            },
        });
        let answer = match run {
            Ok(run) => json!({ "run": run }),
            Err(PortError::Failed { name, message }) => {
                json!({ "throws": { "name": name, "message": message } })
            }
            Err(_) => json!("another error"),
        };
        (answer, Value::Array(log.into_inner().expect("the log")))
    }

    fn rows() -> Vec<Value> {
        let rows: Vec<Value> =
            include_str!("../../../../lanes/t23/script_workflow_prepare_probe.out")
                .lines()
                .map(|line| serde_json::from_str(line).expect("a row is JSON"))
                .collect();
        assert_eq!(rows.len(), 19);
        rows
    }

    /// A row of the original with this program's folders in the place of the original's. The
    /// record itself stays the original's: only where the path of its script names such a folder is
    /// the path mapped here, and with it the definition's id, which is a hash over the path.
    fn mapped(row: &Value) -> Value {
        let path = row["input"]["document"]["path"].as_str().expect("a path");
        let folder = |root: &str, name: &str| format!("{root}/{name}/");
        let (project, user) = (
            folder(CWD, ORIGINAL_PROJECT_DIR_NAME),
            folder(HOME, ORIGINAL_DATA_ROOT_DIR_NAME),
        );
        let own = path
            .replace(&project, &folder(CWD, PROJECT_DIR_NAME))
            .replace(&user, &folder(HOME, ZCODE_DATA_ROOT_DIR_NAME));
        if own == path {
            return row.clone();
        }
        let id = row["log"][0][1]["id"].as_str().expect("an id");
        let hash = row["input"]["document"]["hash"].as_str().expect("a hash");
        let own_hash = stable_hash(&StableValue::Text(&format!("{own}:{hash}"))).expect("a hash");
        let own_id = format!("script_{}", &own_hash[..24]);
        let text = row.to_string().replace(path, &own).replace(id, &own_id);
        serde_json::from_str(&text).expect("a row is JSON")
    }

    #[test]
    fn runs_are_prepared_as_in_the_original() {
        let failures: Vec<Value> = rows()
            .iter()
            .map(mapped)
            .filter(|row| {
                let args = row["input"].get("args").cloned();
                let args = args.map_or(Maybe::Absent, typed);
                play(row, args) != (row["answer"].clone(), row["log"].clone())
            })
            .map(|row| row["case"].clone())
            .collect();
        let first: Vec<&Value> = failures.iter().take(5).collect();
        assert!(failures.is_empty(), "{} differ: {first:?}", failures.len());
    }

    #[test]
    fn arguments_nested_too_deep_are_refused_behind_the_definition() {
        let deep = (0..1_001).fold(json!(1), |inner, _| json!([inner]));
        let (answer, log) = play(&rows()[0], Maybe::Value(deep));
        let message = "The value to hash is nested deeper than 1000 levels";
        assert_eq!(answer["throws"]["message"], message);
        let asked: Vec<&Value> = log.as_array().expect("a log").iter().collect();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0][0], "upsertScriptWorkflowDefinition");
    }
}

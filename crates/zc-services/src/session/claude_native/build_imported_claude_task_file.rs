//! Port of `packages/services/src/session/claude-native/buildImportedClaudeTaskFile.ts` (72 lines):
//! the session file of a task that is imported from another command line.
//!
//! THE ID IS KEPT. It is saved in the user's tasks, and importedClaudeHistoryRepair.ts (line 131)
//! makes it again and compares: another digest would lose the link to every task imported before.
//! The original joins the directory and the session with a colon and escapes none, so two pairs can
//! have one id (the rows `/work/a:s` with `1` and `/work/a` with `s:1`); the port keeps that.
//!
//! A DEBT OF ANOTHER FILE: the original mends a time that is not finite (lines 47 and 48: the
//! beginning takes the last change, and the other way round). The times of
//! [`ClaudeNativeImportedSessionSource`] are whole numbers, so no such time gets here. The file that
//! reads them, claudeNativeSessionImportParser.ts (not ported yet), owes that mending.
//!
//! No type of its own. A source and a task file hold a conversation: nothing here formats one, and
//! the one error names the id of the session, as the original's.
//!
//! Proven by the 19 `id` and 17 `build` rows of lanes/t26/import_usage_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

use ring::digest::{SHA256, digest};
use serde_json::{Map, Value, json};
use zc_json::number::is_js_whitespace;
use zc_shared::errors::SharedError;
use zc_shared::zcode_task_types::generate_trace_id;
use zc_shared::zcode_task_types_core::ZCodePersistedMessageRole;

use crate::session::claude_native::claude_native_imported_session_types::ClaudeNativeImportedSessionSource;
use crate::session::claude_native::imported_claude_task_file_filter::filter_imported_claude_task_file_paths;
use crate::session::legacy_task_session_file::LegacyTaskSessionFile;
use crate::session::session_title::derive_session_title;

/// The id of the task that a session is imported as: the same at every import.
pub fn build_imported_claude_task_id(workspace_path: &str, session_id: &str) -> String {
    let hash = digest(
        &SHA256,
        format!("claude:{workspace_path}:{session_id}").as_bytes(),
    );
    let mut id = String::from("claude-import-");
    for byte in &hash.as_ref()[..12] {
        id.push_str(&format!("{byte:02x}"));
    }
    id
}

/// The title that the source gives, else one from the first message of the user that says anything.
fn derive_imported_task_title(source: &ClaudeNativeImportedSessionSource) -> String {
    let given = source.title.as_deref().unwrap_or_default();
    let given = given.trim_matches(is_js_whitespace);
    if !given.is_empty() {
        return given.to_owned();
    }
    source
        .messages
        .iter()
        .find(|message| {
            message.role == ZCodePersistedMessageRole::User
                && !message.content.trim_matches(is_js_whitespace).is_empty()
        })
        .map_or_else(
            || "Imported session".to_owned(),
            |message| derive_session_title(&message.content, &[]),
        )
}

/// The session file of the imported task, without the fields that `filter_paths` name (the original's
/// default is `DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS`). Fails when the session has no message.
pub fn build_imported_claude_task_file(
    source: &ClaudeNativeImportedSessionSource,
    filter_paths: &[&str],
    task_id_override: Option<&str>,
) -> Result<LegacyTaskSessionFile, SharedError> {
    if source.messages.is_empty() {
        // The words of the original's line 41: the session has no visible message to import.
        return Err(SharedError::message(format!(
            "[claude-native] external session {} \
             \u{6ca1}\u{6709}\u{53ef}\u{5bfc}\u{5165}\u{7684}\u{53ef}\u{89c1}\u{6d88}\u{606f}",
            source.session_id
        )));
    }
    let task_id = task_id_override.map_or_else(
        || build_imported_claude_task_id(&source.workspace_path, &source.session_id),
        str::to_owned,
    );
    let mut meta = Map::new();
    meta.insert("taskId".to_owned(), json!(task_id));
    meta.insert("traceId".to_owned(), json!(generate_trace_id(&task_id)));
    meta.insert(
        "title".to_owned(),
        json!(derive_imported_task_title(source)),
    );
    meta.insert("workspacePath".to_owned(), json!(source.workspace_path));
    meta.insert("createdAt".to_owned(), json!(source.created_at));
    meta.insert(
        "updatedAt".to_owned(),
        json!(source.updated_at.max(source.created_at)),
    );
    meta.insert("mode".to_owned(), json!("default"));
    meta.insert("migrationSource".to_owned(), json!("claudeCode"));
    meta.insert("status".to_owned(), json!("completed"));
    if let Some(model) = source.model.as_deref().filter(|model| !model.is_empty()) {
        meta.insert("model".to_owned(), json!(model));
    }
    let messages = serde_json::to_value(&source.messages).map_err(|_| {
        SharedError::message("[claude-native] the messages of a session cannot be written as JSON")
    })?;
    let task_file = json!({ "meta": Value::Object(meta), "messages": messages });

    // The mode, the model and the provider of a session are the running state of the program it comes
    // from. Taken over into a snapshot, they would change what the current workspace runs with when
    // the task is opened again. So they are taken out by an explicit list of paths; the texts and the
    // source of the migration stay, by which a list tells where the task came from.
    Ok(LegacyTaskSessionFile(
        filter_imported_claude_task_file_paths(&task_file, filter_paths),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::claude_native::imported_claude_task_file_filter::DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS;

    const RECORD: &str = include_str!("../../../../../lanes/t26/import_usage_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| zc_json::js_parse::js_json_parse(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text of the record")
    }

    #[test]
    fn the_id_of_an_imported_task_is_the_originals() {
        let rows = rows("id");
        assert_eq!(rows.len(), 19);
        for (number, row) in rows.iter().enumerate() {
            let id =
                build_imported_claude_task_id(text(&row["workspacePath"]), text(&row["sessionId"]));
            assert!(row["answer"] == id, "id {number}");
        }
    }

    #[test]
    fn the_file_of_an_imported_task_is_the_originals() {
        let rows = rows("build");
        assert_eq!(rows.len(), 17);
        let mut wrong = Vec::new();
        for row in &rows {
            let name = text(&row["name"]);
            let source: ClaudeNativeImportedSessionSource =
                serde_json::from_value(row["source"].clone()).expect("a source of the record");
            let paths: Vec<&str> = match row["filterPaths"].as_array() {
                Some(paths) => paths.iter().map(text).collect(),
                None => DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS.to_vec(),
            };
            let built = build_imported_claude_task_file(&source, &paths, row["override"].as_str());
            let error = built.as_ref().err().map(ToString::to_string);
            if error.as_deref() != row["error"].as_str() {
                wrong.push(format!("{name}: the error"));
            }
            let mut value = built.map_or(Value::Null, |file| file.0);
            if let Some(trace_id) = value.pointer_mut("/meta/traceId") {
                let form: Vec<usize> = text(trace_id).split('-').map(str::len).collect();
                if form == [8, 4, 4, 4, 12] {
                    *trace_id = json!("TRACE");
                }
            }
            if value != row["value"] {
                wrong.push(format!("{name}: the file"));
            }
            let members = |file: &Value| -> Vec<String> {
                let meta = file["meta"].as_object();
                meta.into_iter()
                    .flat_map(|meta| meta.keys().cloned())
                    .collect()
            };
            if members(&value) != members(&row["value"]) {
                wrong.push(format!("{name}: the order of the members"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}

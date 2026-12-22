//! Port of `apps/zcode-cli/packages/contracts/src/tools/saved-workflow.ts`: the shared vocabulary
//! of saved dwf definitions.
//!
//! This module declares **only** "what a saved workflow is": the valid shape of a name, where
//! the file lives, the argument declarations and the metadata. Three tools (SaveWorkflow writes,
//! ListSavedWorkflows reads, CreateWorkflow runs it as the `saved` source) use it as their
//! contract, and the store on the core side takes its schemas from here too: once the metadata
//! shape evolves separately on the write side and on the read side, the symptom is "the workflow
//! just saved does not show up in the list", the kind of fork that tests of one side are worst
//! at catching.
//!
//! Difference from the TypeScript: the record of argument declarations is the newtype
//! [`SavedWorkflowArgsDeclaration`] (a list of name and declaration pairs that reads and writes
//! as a JSON object), so the declaration order survives as it does in a JavaScript object.

use std::fmt;
use std::sync::LazyLock;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use zc_json::Maybe;
use zc_regex::js_regex::JsRegex;
use zc_schema::{Schema, boolean, enum_, object, record, string, unknown};

/// The extension of saved files. `.dwf.ts` rather than `.ts`: editors highlight it as
/// TypeScript (the frontmatter is a block comment, syntactically valid), and the `.dwf` part
/// lets a scan tell it apart from project sources without opening the file.
pub const SAVED_WORKFLOW_FILE_EXTENSION: &str = ".dwf.ts";

/// The directory name of saved workflows inside a project directory.
pub const SAVED_WORKFLOW_DIR_NAME: &str = "workflows";

/// The directory of the project scope (relative to the session's working directory), where a
/// workflow is saved: `.polybius/workflows` (ruling R-ROOT-1; the original's is
/// [`ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR`], which is listed too, after this one).
pub const SAVED_WORKFLOW_PROJECT_DIR: &str = concat!(zc_shared::project_dir_name!(), "/workflows");

/// The original's directory of the project scope (`.zcode/workflows`): read, never written.
pub const ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR: &str =
    concat!(zc_shared::original_project_dir_name!(), "/workflows");

/// The directory name of workflow drafts inside a project directory.
pub const WORKFLOW_DRAFTS_DIR_NAME: &str = "workflow-drafts";

/// The drafts directory (relative to the session's working directory). The script files the
/// model edits in place between two submissions live here; it is a sibling of the saved
/// workflows directory (the definitions the user saved), owned by the machine and carrying its
/// own `.gitignore: *`. Drafts are written under this program's name (`.polybius/
/// workflow-drafts`, ruling R-ROOT-1); a draft path under the original's
/// [`ORIGINAL_WORKFLOW_DRAFTS_DIR`] is still recognised as a draft.
pub const WORKFLOW_DRAFTS_DIR: &str = concat!(zc_shared::project_dir_name!(), "/workflow-drafts");

/// The original's drafts directory (`.zcode/workflow-drafts`).
pub const ORIGINAL_WORKFLOW_DRAFTS_DIR: &str =
    concat!(zc_shared::original_project_dir_name!(), "/workflow-drafts");

/// The directory of the global scope (relative to the agent process's home directory). Files
/// land at `~/.polybius/workflows/<name>.dwf.ts`, the same place as the user root of the legacy
/// Workflow tool, visible to every project.
pub const SAVED_WORKFLOW_GLOBAL_DIR: &str = concat!(zc_shared::data_root_dir_name!(), "/workflows");

/// The valid shape of a name. The same pattern as the parser of the old `Workflow` tool
/// (script-workflow-tool-port.ts): the name doubles as a file name, so slashes, `..` and
/// whitespace are all refused. This regex **is** the defence against path traversal, not a
/// style preference.
pub static SAVED_WORKFLOW_NAME_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[A-Za-z0-9_.-]+$", "u").expect("the saved workflow name pattern is valid")
});

/// Length limit of a name. The file name must work on every platform; 64 is far inside any
/// PATH_MAX and descriptive enough.
pub const SAVED_WORKFLOW_MAX_NAME_CHARS: usize = 64;

/// The scopes. Two levels: `project` lives in the project's `.zcode/workflows/` and is visible
/// only in that project; `global` lives in `~/.polybius/workflows/` (the agent process's home
/// directory) and is visible to every project. A file's scope follows from its directory; the
/// frontmatter does not store it.
pub const SAVED_WORKFLOW_SCOPES: [&str; 2] = ["project", "global"];

pub fn saved_workflow_scope_schema() -> Schema {
    enum_(&SAVED_WORKFLOW_SCOPES)
}

/// The type inferred from [`saved_workflow_scope_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SavedWorkflowScope {
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"global"`
    #[serde(rename = "global")]
    Global,
}

/// The shadowing fact: the other level already has a definition of the same name. Computed at
/// save time for the confirmation window.
/// `hides_global`: this save is at the project level and hides the global one of the same name
/// in this project;
/// `hidden_by_project`: this save is at the global level, and a project-level definition of the
/// same name in this project hides it.
pub const SAVED_WORKFLOW_SHADOWING: [&str; 2] = ["hides_global", "hidden_by_project"];

pub fn saved_workflow_shadowing_schema() -> Schema {
    enum_(&SAVED_WORKFLOW_SHADOWING)
}

/// The type inferred from [`saved_workflow_shadowing_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SavedWorkflowShadowing {
    /// `"hides_global"`
    #[serde(rename = "hides_global")]
    HidesGlobal,
    /// `"hidden_by_project"`
    #[serde(rename = "hidden_by_project")]
    HiddenByProject,
}

/// The type vocabulary of arguments. Three primitives plus a `json` catch-all: a primitive can
/// be checked as "passed wrong", `json` states outright "anything goes here", so "not checked"
/// and "not to be checked" are two different things in the declaration instead of one hole.
pub const SAVED_WORKFLOW_ARG_TYPES: [&str; 4] = ["string", "number", "boolean", "json"];

pub fn saved_workflow_arg_type_schema() -> Schema {
    enum_(&SAVED_WORKFLOW_ARG_TYPES)
}

/// The type inferred from [`saved_workflow_arg_type_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SavedWorkflowArgType {
    /// `"string"`
    #[serde(rename = "string")]
    String,
    /// `"number"`
    #[serde(rename = "number")]
    Number,
    /// `"boolean"`
    #[serde(rename = "boolean")]
    Boolean,
    /// `"json"`
    #[serde(rename = "json")]
    Json,
}

pub fn saved_workflow_arg_declaration_schema() -> Schema {
    object([
        (
            "type",
            saved_workflow_arg_type_schema()
                .describe("Value type. \"json\" accepts any JSON value without further checking."),
        ),
        (
            "description",
            string()
                .optional()
                .describe("What this argument means, for whoever calls the workflow later."),
        ),
        (
            "required",
            boolean()
                .optional()
                .describe("When true the workflow cannot run without this argument."),
        ),
        // `default` is deliberately unknown rather than a union discriminated by `type`: the
        // type correctness of a default is checked by validateWorkflowArgs **after the defaults
        // are applied**, on the same path as passed values: one rule instead of two.
        (
            "default",
            unknown()
                .optional()
                .describe("Value used when the caller omits this argument."),
        ),
    ])
    .strict()
}

/// The type inferred from [`saved_workflow_arg_declaration_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWorkflowArgDeclaration {
    #[serde(rename = "type")]
    pub type_: SavedWorkflowArgType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// Absent, or any JSON value including `null`.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub default: Maybe<Value>,
}

pub fn saved_workflow_args_declaration_schema() -> Schema {
    record(string(), saved_workflow_arg_declaration_schema())
}

/// The type inferred from [`saved_workflow_args_declaration_schema`]: argument name ->
/// declaration, in object order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedWorkflowArgsDeclaration(pub Vec<(String, SavedWorkflowArgDeclaration)>);

impl SavedWorkflowArgsDeclaration {
    /// The declaration of `name`.
    pub fn get(&self, name: &str) -> Option<&SavedWorkflowArgDeclaration> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, declaration)| declaration)
    }
}

impl Serialize for SavedWorkflowArgsDeclaration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, declaration) in &self.0 {
            map.serialize_entry(name, declaration)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for SavedWorkflowArgsDeclaration {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ArgsVisitor;

        impl<'de> Visitor<'de> for ArgsVisitor {
            type Value = SavedWorkflowArgsDeclaration;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object of argument declarations")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries: Vec<(String, SavedWorkflowArgDeclaration)> = Vec::new();
                while let Some((name, declaration)) = access.next_entry()? {
                    // A repeated key replaces the earlier value in place, as in a JS object.
                    match entries.iter_mut().find(|(key, _)| *key == name) {
                        Some(entry) => entry.1 = declaration,
                        None => entries.push((name, declaration)),
                    }
                }
                Ok(SavedWorkflowArgsDeclaration(entries))
            }
        }

        deserializer.deserialize_map(ArgsVisitor)
    }
}

/// The metadata body in the frontmatter. `.strict()` turns "one misspelled key" into a visible
/// invalid row instead of a field dropped in silence: saved files are edited by hand, and a typo
/// must be pointed out.
pub fn saved_workflow_meta_schema() -> Schema {
    object([
        ("description", string().min(1)),
        ("whenToUse", string().min(1).optional()),
        ("args", saved_workflow_args_declaration_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`saved_workflow_meta_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedWorkflowMeta {
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<SavedWorkflowArgsDeclaration>,
}

/// One row of the list: metadata plus location, **without the script body** (listing is not
/// reading).
pub fn saved_workflow_entry_schema() -> Schema {
    object([
        ("name", string().min(1)),
        ("description", string()),
        ("whenToUse", string().optional()),
        ("args", saved_workflow_args_declaration_schema().optional()),
        ("scope", saved_workflow_scope_schema()),
        ("path", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`saved_workflow_entry_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedWorkflowEntry {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<SavedWorkflowArgsDeclaration>,
    pub scope: SavedWorkflowScope,
    pub path: String,
}

/// A file that exists but cannot be read. The list **does not fail because of one bad file**:
/// when the user breaks a frontmatter by hand, the other workflows must stay usable, and the bad
/// file must be named, otherwise it just disappears.
pub fn saved_workflow_invalid_entry_schema() -> Schema {
    object([("path", string().min(1)), ("reason", string().min(1))]).strict()
}

/// The type inferred from [`saved_workflow_invalid_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWorkflowInvalidEntry {
    pub path: String,
    pub reason: String,
}

/// `isValidSavedWorkflowName(name)`: whether the name can be used as a file name (that is,
/// whether it can denote a saved workflow at all).
pub fn is_valid_saved_workflow_name(name: &str) -> bool {
    let length = zc_json::utf16::len(name);
    if length == 0 || length > SAVED_WORKFLOW_MAX_NAME_CHARS {
        return false;
    }
    if !SAVED_WORKFLOW_NAME_PATTERN.is_match(name) {
        return false;
    }
    // `.` and `..` pass the character check above but are directory entries, not names.
    name.chars().any(|c| c != '.')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn valid_names_are_file_names_without_traversal() {
        let cases = [
            ("deploy", true),
            ("a.b-c_d", true),
            ("v1.2", true),
            ("", false),
            (".", false),
            ("..", false),
            ("...", false),
            ("a/b", false),
            ("../x", false),
            ("a b", false),
            ("caf\u{e9}", false),
        ];
        for (name, valid) in cases {
            assert_eq!(is_valid_saved_workflow_name(name), valid, "{name:?}");
        }
        assert!(is_valid_saved_workflow_name(&"a".repeat(64)));
        assert!(!is_valid_saved_workflow_name(&"a".repeat(65)));
    }

    #[test]
    fn meta_round_trips_and_keeps_argument_order_and_null_defaults() {
        let meta = json!({
            "description": "Deploys",
            "args": {
                "zeta": { "type": "string", "required": true },
                "alpha": { "type": "json", "default": null },
                "mid": { "type": "number", "default": 3 }
            }
        });
        let parsed = zc_schema::zod3::parse(&saved_workflow_meta_schema(), &meta).expect("valid");
        let typed: SavedWorkflowMeta = zc_schema::typed::from_value(parsed).expect("typed");
        let args = typed.args.as_ref().expect("args");
        let names: Vec<&str> = args.0.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["zeta", "alpha", "mid"]);
        assert_eq!(args.get("alpha").expect("alpha").default, Maybe::Null);
        assert_eq!(args.get("zeta").expect("zeta").default, Maybe::Absent);
        assert_eq!(
            serde_json::to_string(&typed).expect("serializes"),
            r#"{"description":"Deploys","args":{"zeta":{"type":"string","required":true},"alpha":{"type":"json","default":null},"mid":{"type":"number","default":3}}}"#
        );
    }

    #[test]
    fn meta_is_strict_about_misspelled_keys() {
        let schema = saved_workflow_meta_schema();
        let accepts = |value: Value| zc_schema::zod3::safe_parse(&schema, &value).success;
        assert!(accepts(json!({ "description": "x" })));
        assert!(!accepts(json!({ "description": "x", "whenTouse": "y" })));
        assert!(!accepts(json!({ "description": "" })));
        assert!(!accepts(
            json!({ "description": "x", "args": { "a": { "type": "date" } } })
        ));
    }
}

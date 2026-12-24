//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/store.ts` (405
//! lines): the storage layer of saved workflows (scope roots, resolve, list, write, move).
//!
//! Everything is synchronous file system access: the approval contract is synchronous and a
//! run started from a `saved` source must read the script before the prompt.
//!
//! Differences:
//! - `os.homedir()` is `HOME` (else `/`), as elsewhere in the port; `homeDir` is still the test
//!   injection.
//! - The `Error.message` of a Node file system error is rebuilt from the I/O error kind with
//!   Node's text for the codes the store meets (`ENOENT`, `ENOTDIR`, `EACCES`, `EISDIR`,
//!   `EEXIST`, `EXDEV`); any other error is its Rust text.
//! - `readdirSync` names sort by UTF-16 code units, as `Array.prototype.sort`.
//! - `saveSavedWorkflow` throws in TypeScript when the directory or the file cannot be written;
//!   here it returns `Err` with that message.

use std::io::ErrorKind;
use std::path::Path;

use zc_contracts::tools::saved_workflow::{
    ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR, SAVED_WORKFLOW_FILE_EXTENSION, SAVED_WORKFLOW_GLOBAL_DIR,
    SAVED_WORKFLOW_MAX_NAME_CHARS, SAVED_WORKFLOW_PROJECT_DIR, SavedWorkflowEntry,
    SavedWorkflowInvalidEntry, SavedWorkflowMeta, SavedWorkflowScope, SavedWorkflowShadowing,
    is_valid_saved_workflow_name,
};

use super::frontmatter::{
    SavedWorkflowParseResult, parse_saved_workflow, serialize_saved_workflow,
};

/// One lookup root: scope label + absolute directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedWorkflowRoot {
    pub scope: SavedWorkflowScope,
    pub dir: String,
}

/// The optional argument of `savedWorkflowRoots` and the functions built on it. `home_dir` is
/// for tests only: production always takes the home directory.
#[derive(Debug, Clone, Copy, Default)]
pub struct SavedWorkflowRootsOptions<'a> {
    pub home_dir: Option<&'a str>,
}

/// `os.homedir()`.
fn home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .unwrap_or_else(|| "/".to_string())
}

/// `path.join(dir, name)` for POSIX paths: an empty part is skipped, `.` and `..` are folded, a
/// trailing separator stays, `.` when nothing is left.
fn join(dir: &str, name: &str) -> String {
    let joined = match (dir, name) {
        ("", only) | (only, "") => only.to_string(),
        _ => format!("{dir}/{name}"),
    };
    let absolute = joined.starts_with('/');
    let mut kept: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            ".." if absolute => {}
            other => kept.push(other),
        }
    }
    let folded = kept.join("/");
    let trailing = if joined.ends_with('/') { "/" } else { "" };
    match (absolute, folded.is_empty()) {
        (true, true) => "/".to_string(),
        (true, false) => format!("/{folded}{trailing}"),
        (false, true) => format!(".{trailing}"),
        (false, false) => format!("{folded}{trailing}"),
    }
}

/// `savedWorkflowRoots(cwd, options)`: the lookup roots in priority order `[project, global]`.
pub fn saved_workflow_roots(
    cwd: &str,
    options: Option<&SavedWorkflowRootsOptions<'_>>,
) -> Vec<SavedWorkflowRoot> {
    let home = match options.and_then(|options| options.home_dir) {
        Some(home) => home.to_string(),
        None => home_dir(),
    };
    // Ruling R-ROOT-1 (project level): the project scope has two roots, `.polybius/workflows`
    // first (the one written) and the original's `.zcode/workflows` after it (read only; a
    // definition of the same name under the polybius name shadows it). Not the original's
    // name when the working directory is the home directory (ruling R-ROOT-2).
    let mut roots = vec![SavedWorkflowRoot {
        scope: SavedWorkflowScope::Project,
        dir: join(cwd, SAVED_WORKFLOW_PROJECT_DIR),
    }];
    let cwd_path = Path::new(cwd);
    if zc_shared::project_names::read_dir_names_with_home(cwd_path, Path::new(&home)).len() > 1 {
        roots.push(SavedWorkflowRoot {
            scope: SavedWorkflowScope::Project,
            dir: join(cwd, ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR),
        });
    }
    roots.push(SavedWorkflowRoot {
        scope: SavedWorkflowScope::Global,
        dir: join(&home, SAVED_WORKFLOW_GLOBAL_DIR),
    });
    roots
}

/// Every root of one scope, in priority order (the project scope may have two, see
/// [`saved_workflow_roots`]).
pub fn saved_workflow_scope_roots(
    cwd: &str,
    scope: SavedWorkflowScope,
    options: Option<&SavedWorkflowRootsOptions<'_>>,
) -> Vec<SavedWorkflowRoot> {
    saved_workflow_roots(cwd, options)
        .into_iter()
        .filter(|candidate| candidate.scope == scope)
        .collect()
}

/// `savedWorkflowRoot(cwd, scope, options)`: the root of one scope (for the project scope the
/// one that is written, `.polybius/workflows`).
pub fn saved_workflow_root(
    cwd: &str,
    scope: SavedWorkflowScope,
    options: Option<&SavedWorkflowRootsOptions<'_>>,
) -> SavedWorkflowRoot {
    // The roots cover every member of the scope enum, so the find never misses.
    saved_workflow_roots(cwd, options)
        .into_iter()
        .find(|candidate| candidate.scope == scope)
        .expect("every scope has a root")
}

/// `ResolvedSavedWorkflow`: one saved definition that parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSavedWorkflow {
    pub name: String,
    pub path: String,
    pub scope: SavedWorkflowScope,
    pub meta: SavedWorkflowMeta,
    pub script: String,
    /// The file text (metadata block + body), byte for byte.
    pub source: String,
    /// The number of lines before the body.
    pub body_line_offset: i64,
}

/// `SavedWorkflowResolveFailure`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedWorkflowResolveFailure {
    InvalidName { detail: String },
    NotFound,
    ParseError { path: String, detail: String },
    ReadError { path: String, detail: String },
}

/// `SavedWorkflowResolveResult`.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedWorkflowResolveResult {
    Ok(Box<ResolvedSavedWorkflow>),
    Failed(SavedWorkflowResolveFailure),
}

/// `SavedWorkflowListResult`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedWorkflowListResult {
    pub entries: Vec<SavedWorkflowEntry>,
    pub invalid: Vec<SavedWorkflowInvalidEntry>,
}

/// `savedWorkflowFileName(name)`.
pub fn saved_workflow_file_name(name: &str) -> String {
    format!("{name}{SAVED_WORKFLOW_FILE_EXTENSION}")
}

/// `savedWorkflowPath(root, name)`: where the name lands under the root (shared by the read
/// and the write side).
pub fn saved_workflow_path(root: &SavedWorkflowRoot, name: &str) -> String {
    join(&root.dir, &saved_workflow_file_name(name))
}

fn invalid_name_detail() -> String {
    format!(
        "workflow names may only contain letters, digits, '.', '-' and '_', and must be 1-{SAVED_WORKFLOW_MAX_NAME_CHARS} characters"
    )
}

fn roots_for(
    cwd: &str,
    scope: Option<SavedWorkflowScope>,
    home_dir: Option<&str>,
) -> Vec<SavedWorkflowRoot> {
    let options = SavedWorkflowRootsOptions { home_dir };
    match scope {
        None => saved_workflow_roots(cwd, Some(&options)),
        Some(scope) => saved_workflow_scope_roots(cwd, scope, Some(&options)),
    }
}

/// The options of `resolveSavedWorkflow`.
#[derive(Debug, Clone, Copy)]
pub struct ResolveSavedWorkflowOptions<'a> {
    pub cwd: &'a str,
    pub name: &'a str,
    pub scope: Option<SavedWorkflowScope>,
    pub home_dir: Option<&'a str>,
}

/// `resolveSavedWorkflow(options)`: the name is checked before a path is built (the path
/// traversal defence). With a scope only that root is searched; without, both in order, first
/// wins.
pub fn resolve_saved_workflow(
    options: &ResolveSavedWorkflowOptions<'_>,
) -> SavedWorkflowResolveResult {
    let ResolveSavedWorkflowOptions {
        cwd,
        name,
        scope,
        home_dir,
    } = *options;
    if !is_valid_saved_workflow_name(name) {
        return SavedWorkflowResolveResult::Failed(SavedWorkflowResolveFailure::InvalidName {
            detail: invalid_name_detail(),
        });
    }

    let roots = roots_for(cwd, scope, home_dir);

    for root in roots {
        let path = saved_workflow_path(&root, name);
        let source = match std::fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => {
                // Not in this root: look at the next. Any other read error is this file's.
                if is_not_found(&error) {
                    continue;
                }
                let detail = describe_error(&error, "open", &path);
                return SavedWorkflowResolveResult::Failed(
                    SavedWorkflowResolveFailure::ReadError { path, detail },
                );
            }
        };

        return match parse_saved_workflow(&source) {
            SavedWorkflowParseResult::Failed { detail, .. } => {
                SavedWorkflowResolveResult::Failed(SavedWorkflowResolveFailure::ParseError {
                    path,
                    detail,
                })
            }
            SavedWorkflowParseResult::Ok {
                meta,
                script,
                body_line_offset,
            } => SavedWorkflowResolveResult::Ok(Box::new(ResolvedSavedWorkflow {
                name: name.to_string(),
                path,
                scope: root.scope,
                meta,
                script,
                source,
                body_line_offset,
            })),
        };
    }

    SavedWorkflowResolveResult::Failed(SavedWorkflowResolveFailure::NotFound)
}

/// The options of `listSavedWorkflows`.
#[derive(Debug, Clone, Copy)]
pub struct ListSavedWorkflowsOptions<'a> {
    pub cwd: &'a str,
    pub scope: Option<SavedWorkflowScope>,
    pub home_dir: Option<&'a str>,
}

/// `listSavedWorkflows(options)`: a flat depth-1 scan. Bad files go to `invalid`. Without a
/// scope both roots in order, a shadowed definition not listed; with a scope only that root,
/// without shadowing.
pub fn list_saved_workflows(options: &ListSavedWorkflowsOptions<'_>) -> SavedWorkflowListResult {
    let mut entries: Vec<SavedWorkflowEntry> = Vec::new();
    let mut invalid: Vec<SavedWorkflowInvalidEntry> = Vec::new();
    let mut claimed: Vec<String> = Vec::new();

    let roots = roots_for(options.cwd, options.scope, options.home_dir);

    for root in roots {
        let mut file_names: Vec<String> = match std::fs::read_dir(&root.dir) {
            Ok(read) => read
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect(),
            Err(error) => {
                // A missing directory is the normal case, not an error.
                if is_not_found(&error) {
                    continue;
                }
                invalid.push(SavedWorkflowInvalidEntry {
                    path: root.dir.clone(),
                    reason: describe_error(&error, "scandir", &root.dir),
                });
                continue;
            }
        };

        // readdir order depends on the file system; sorting keeps the list the same everywhere.
        file_names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for file_name in file_names {
            let Some(name) = file_name.strip_suffix(SAVED_WORKFLOW_FILE_EXTENSION) else {
                continue;
            };
            let name = name.to_string();
            let path = join(&root.dir, &file_name);

            if !is_valid_saved_workflow_name(&name) {
                invalid.push(SavedWorkflowInvalidEntry {
                    path,
                    reason: "file name is not a usable workflow name".to_string(),
                });
                continue;
            }
            // Claimed by a higher priority scope: this copy never runs, so it is not listed.
            if claimed.contains(&name) {
                continue;
            }

            let source = match std::fs::read(&path) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) => {
                    // The entry exists but cannot be read (a directory, permissions).
                    let reason = describe_error(&error, "open", &path);
                    invalid.push(SavedWorkflowInvalidEntry { path, reason });
                    continue;
                }
            };

            let (meta, reason) = match parse_saved_workflow(&source) {
                SavedWorkflowParseResult::Failed { reason, detail } => {
                    (None, Some(format!("{}: {detail}", reason.as_str())))
                }
                SavedWorkflowParseResult::Ok { meta, .. } => (Some(meta), None),
            };
            let Some(meta) = meta else {
                invalid.push(SavedWorkflowInvalidEntry {
                    path,
                    reason: reason.unwrap_or_default(),
                });
                continue;
            };

            claimed.push(name.clone());
            entries.push(SavedWorkflowEntry {
                name,
                description: meta.description,
                when_to_use: meta.when_to_use,
                args: meta.args,
                scope: root.scope,
                path,
            });
        }
    }

    SavedWorkflowListResult { entries, invalid }
}

/// The options of `saveSavedWorkflow`.
#[derive(Debug, Clone, Copy)]
pub struct SaveSavedWorkflowOptions<'a> {
    pub cwd: &'a str,
    pub name: &'a str,
    pub meta: &'a SavedWorkflowMeta,
    pub script: &'a str,
    pub scope: Option<SavedWorkflowScope>,
    pub home_dir: Option<&'a str>,
}

/// The result of `saveSavedWorkflow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedWorkflowSaveResult {
    pub path: String,
    pub scope: SavedWorkflowScope,
    pub overwritten: bool,
}

/// `saveSavedWorkflow(options)`: writes one definition (scope defaults to `project`) and says
/// whether it replaced an existing file.
pub fn save_saved_workflow(
    options: &SaveSavedWorkflowOptions<'_>,
) -> Result<SavedWorkflowSaveResult, String> {
    let root = saved_workflow_root(
        options.cwd,
        options.scope.unwrap_or(SavedWorkflowScope::Project),
        Some(&SavedWorkflowRootsOptions {
            home_dir: options.home_dir,
        }),
    );
    let path = saved_workflow_path(&root, options.name);
    std::fs::create_dir_all(&root.dir)
        .map_err(|error| describe_error(&error, "mkdir", &root.dir))?;
    let overwritten = file_exists(&path);
    std::fs::write(
        &path,
        serialize_saved_workflow(options.meta, options.script),
    )
    .map_err(|error| describe_error(&error, "open", &path))?;
    Ok(SavedWorkflowSaveResult {
        path,
        scope: root.scope,
        overwritten,
    })
}

/// The options of `savedWorkflowExists` and `findSavedWorkflowShadowing`.
#[derive(Debug, Clone, Copy)]
pub struct SavedWorkflowLookupOptions<'a> {
    pub cwd: &'a str,
    pub name: &'a str,
    pub scope: Option<SavedWorkflowScope>,
    pub home_dir: Option<&'a str>,
}

/// `savedWorkflowExists(options)`: whether the target exists (project scope by default).
pub fn saved_workflow_exists(options: &SavedWorkflowLookupOptions<'_>) -> bool {
    if !is_valid_saved_workflow_name(options.name) {
        return false;
    }
    // Under either name of the project scope (ruling R-ROOT-1): a save replaces what is listed.
    saved_workflow_scope_roots(
        options.cwd,
        options.scope.unwrap_or(SavedWorkflowScope::Project),
        Some(&SavedWorkflowRootsOptions {
            home_dir: options.home_dir,
        }),
    )
    .iter()
    .any(|root| file_exists(&saved_workflow_path(root, options.name)))
}

/// The options of `findSavedWorkflowShadowing` (the scope is required).
#[derive(Debug, Clone, Copy)]
pub struct FindSavedWorkflowShadowingOptions<'a> {
    pub cwd: &'a str,
    pub name: &'a str,
    pub scope: SavedWorkflowScope,
    pub home_dir: Option<&'a str>,
}

/// `findSavedWorkflowShadowing(options)`: when saving to `scope`, whether the other scope
/// already has the name.
pub fn find_saved_workflow_shadowing(
    options: &FindSavedWorkflowShadowingOptions<'_>,
) -> Option<SavedWorkflowShadowing> {
    if !is_valid_saved_workflow_name(options.name) {
        return None;
    }
    let scope = options.scope;
    let other_scope = if scope == SavedWorkflowScope::Project {
        SavedWorkflowScope::Global
    } else {
        SavedWorkflowScope::Project
    };
    let other_roots = saved_workflow_scope_roots(
        options.cwd,
        other_scope,
        Some(&SavedWorkflowRootsOptions {
            home_dir: options.home_dir,
        }),
    );
    if !other_roots
        .iter()
        .any(|root| file_exists(&saved_workflow_path(root, options.name)))
    {
        return None;
    }
    Some(if scope == SavedWorkflowScope::Project {
        SavedWorkflowShadowing::HidesGlobal
    } else {
        SavedWorkflowShadowing::HiddenByProject
    })
}

/// `SavedWorkflowMoveResult`: the result of moving a global definition into the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedWorkflowMoveResult {
    Ok { from: String, to: String },
    InvalidName { detail: String },
    NotFound,
    TargetExists { path: String },
    ReadError { path: String, detail: String },
    WriteError { path: String, detail: String },
}

/// The options of `moveSavedWorkflow`.
#[derive(Debug, Clone, Copy)]
pub struct MoveSavedWorkflowOptions<'a> {
    pub cwd: &'a str,
    pub name: &'a str,
    pub home_dir: Option<&'a str>,
}

/// `moveSavedWorkflow(options)`: moves `name` from the global root to the project root of
/// `cwd` (that direction only), byte for byte; rename first, read + write + delete across
/// devices; an existing target is refused.
pub fn move_saved_workflow(options: &MoveSavedWorkflowOptions<'_>) -> SavedWorkflowMoveResult {
    let MoveSavedWorkflowOptions {
        cwd,
        name,
        home_dir,
    } = *options;
    if !is_valid_saved_workflow_name(name) {
        return SavedWorkflowMoveResult::InvalidName {
            detail: invalid_name_detail(),
        };
    }

    let roots_options = SavedWorkflowRootsOptions { home_dir };
    let from_root = saved_workflow_root(cwd, SavedWorkflowScope::Global, Some(&roots_options));
    let to_root = saved_workflow_root(cwd, SavedWorkflowScope::Project, Some(&roots_options));
    let from_path = saved_workflow_path(&from_root, name);
    let to_path = saved_workflow_path(&to_root, name);

    if !file_exists(&from_path) {
        return SavedWorkflowMoveResult::NotFound;
    }
    if file_exists(&to_path) {
        return SavedWorkflowMoveResult::TargetExists { path: to_path };
    }

    if let Err(error) = std::fs::create_dir_all(&to_root.dir) {
        return SavedWorkflowMoveResult::WriteError {
            detail: describe_error(&error, "mkdir", &to_root.dir),
            path: to_path,
        };
    }

    match std::fs::rename(&from_path, &to_path) {
        Ok(()) => {
            return SavedWorkflowMoveResult::Ok {
                from: from_path,
                to: to_path,
            };
        }
        Err(error) => {
            // Across devices rename fails with EXDEV: fall back to read, write, delete.
            if error.kind() != ErrorKind::CrossesDevices {
                return SavedWorkflowMoveResult::WriteError {
                    detail: describe_rename_error(&error, &from_path, &to_path),
                    path: to_path,
                };
            }
        }
    }

    let bytes = match std::fs::read(&from_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return SavedWorkflowMoveResult::ReadError {
                detail: describe_error(&error, "open", &from_path),
                path: from_path,
            };
        }
    };
    if let Err(detail) = std::fs::write(&to_path, bytes)
        .map_err(|error| describe_error(&error, "open", &to_path))
        .and_then(|()| {
            std::fs::remove_file(&from_path)
                .map_err(|error| describe_error(&error, "unlink", &from_path))
        })
    {
        return SavedWorkflowMoveResult::WriteError {
            path: to_path,
            detail,
        };
    }
    SavedWorkflowMoveResult::Ok {
        from: from_path,
        to: to_path,
    }
}

/// `fileExists(path)`: `statSync(path).isFile()`, false on any error.
fn file_exists(path: &str) -> bool {
    std::fs::metadata(path)
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

/// `isNotFound(error)`: `ENOENT` or `ENOTDIR` (a middle segment of the path is a file).
fn is_not_found(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Node's `code: description` for the error kinds the store meets.
fn node_code_text(error: &std::io::Error) -> Option<&'static str> {
    Some(match error.kind() {
        ErrorKind::NotFound => "ENOENT: no such file or directory",
        ErrorKind::NotADirectory => "ENOTDIR: not a directory",
        ErrorKind::PermissionDenied => "EACCES: permission denied",
        ErrorKind::IsADirectory => "EISDIR: illegal operation on a directory",
        ErrorKind::AlreadyExists => "EEXIST: file already exists",
        ErrorKind::CrossesDevices => "EXDEV: cross-device link not permitted",
        _ => return None,
    })
}

/// `describeError(error)`: the `Error.message` of a Node file system error of `syscall` on
/// `path`.
fn describe_error(error: &std::io::Error, syscall: &str, path: &str) -> String {
    // Reading a directory opens it fine and fails on the read, which names no path.
    if error.kind() == ErrorKind::IsADirectory && syscall == "open" {
        return "EISDIR: illegal operation on a directory, read".to_string();
    }
    match node_code_text(error) {
        Some(text) => format!("{text}, {syscall} '{path}'"),
        None => error.to_string(),
    }
}

/// `describeError(error)` of a failed `renameSync(from, to)`.
fn describe_rename_error(error: &std::io::Error, from: &str, to: &str) -> String {
    match node_code_text(error) {
        Some(text) => format!("{text}, rename '{from}' -> '{to}'"),
        None => error.to_string(),
    }
}

/// Expected values: `lanes/t14/saved_probe.ts` run against the original on 2026-12-09.
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::args::{WorkflowArgsValidation, validate_workflow_args};
    use super::super::frontmatter::{SavedWorkflowParseResult, parse_saved_workflow};
    use super::*;

    const SERIALIZED: &str = "/* zcode-workflow\ndescription: Review a PR\nwhenToUse: on review\nargs:\n  pr:\n    type: string\n    required: true\n  n:\n    type: number\n    default: 3\n*/\nawait agent(\"x\");\n";

    /// Node's answers for `join` of two parts (lanes/t23/path_join_probe.out).
    #[test]
    fn join_answers_as_node_does() {
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../../../../lanes/t23/path_join_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let args = row["args"].as_array().expect("args");
            if row["fn"] != "join" || args.len() != 2 {
                continue;
            }
            rows += 1;
            let part = |index: usize| args[index].as_str().expect("a text");
            let answer = join(part(0), part(1));
            if row["out"] != answer.as_str() {
                wrong.push(format!("{line} port {answer}"));
            }
        }
        assert_eq!(rows, 1225);
        assert!(wrong.is_empty(), "{} wrong: {}", wrong.len(), wrong[0]);
    }

    fn meta() -> SavedWorkflowMeta {
        serde_json::from_value(json!({ "description": "Review a PR", "whenToUse": "on review", "args": { "pr": { "type": "string", "required": true }, "n": { "type": "number", "default": 3 } } })).expect("meta")
    }

    fn failed(source: &str) -> (String, String) {
        match parse_saved_workflow(source) {
            SavedWorkflowParseResult::Failed { reason, detail } => {
                (reason.as_str().to_string(), detail)
            }
            SavedWorkflowParseResult::Ok { .. } => panic!("expected a failure"),
        }
    }

    fn errors(validation: WorkflowArgsValidation) -> Vec<String> {
        match validation {
            WorkflowArgsValidation::Failed { errors } => errors,
            WorkflowArgsValidation::Ok { args } => panic!("expected errors, got {args:?}"),
        }
    }

    #[test]
    fn frontmatter_codec_matches_the_original() {
        let meta = meta();
        assert_eq!(
            super::super::frontmatter::serialize_saved_workflow(&meta, "await agent(\"x\");\n"),
            SERIALIZED
        );
        match parse_saved_workflow(&format!("\n{SERIALIZED}")) {
            SavedWorkflowParseResult::Ok {
                meta: parsed,
                script,
                body_line_offset,
            } => {
                assert_eq!(parsed, meta);
                assert_eq!(script, "await agent(\"x\");\n");
                assert_eq!(body_line_offset, 12);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            failed("const x = 1;"),
            (
                "missing_frontmatter".into(),
                "file does not start with the `/* zcode-workflow` metadata block".into()
            )
        );
        assert_eq!(
            failed("/* zcode-workflow\ndescription: x\n"),
            (
                "unterminated_frontmatter".into(),
                "metadata block is never closed with `*/`".into()
            )
        );
        assert_eq!(
            failed("/* zcode-workflow\ndescription: [x\n*/\n"),
            ("invalid_yaml".into(), "Flow sequence in block collection must be sufficiently indented and end with a ] at line 1, column 16:\n\ndescription: [x\n               ^\n".into())
        );
        assert_eq!(
            failed("/* zcode-workflow\ndescriptio: x\n*/\n"),
            (
                "invalid_metadata".into(),
                "description: Required; (root): Unrecognized key(s) in object: 'descriptio'".into()
            )
        );
        assert_eq!(
            failed("/* zcode-workflow\n*/\n"),
            (
                "invalid_metadata".into(),
                "(root): Expected object, received null".into()
            )
        );
    }

    #[test]
    fn args_validation_matches_the_original() {
        let meta = meta();
        let given = |value: Value| value.as_object().cloned().expect("object");
        assert_eq!(
            validate_workflow_args(meta.args.as_ref(), Some(&given(json!({ "pr": "12" })))),
            WorkflowArgsValidation::Ok {
                args: given(json!({ "pr": "12", "n": 3 }))
            }
        );
        assert_eq!(
            errors(validate_workflow_args(
                meta.args.as_ref(),
                Some(&given(json!({ "pr": 3, "extra": true })))
            )),
            vec![
                "unknown argument 'extra' (declared: pr, n)",
                "argument 'pr': expected a string, got a number (value)"
            ]
        );
        assert_eq!(
            errors(validate_workflow_args(
                None,
                Some(&given(json!({ "x": [1] })))
            )),
            vec!["unknown argument 'x': this workflow declares no arguments"]
        );
        let declared =
            serde_json::from_value(json!({ "b": { "type": "boolean", "default": null } }))
                .expect("declaration");
        assert_eq!(
            errors(validate_workflow_args(Some(&declared), None)),
            vec!["argument 'b': expected a boolean, got null (default value)"]
        );
    }

    #[test]
    fn store_saves_lists_resolves_and_refuses_a_move_onto_a_project_copy() {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let base = exe
            .parent()
            .expect("the test executable has a directory")
            .join(format!("t14-saved-workflows-{}", std::process::id()));
        let cwd = base.join("saved-proj").to_string_lossy().into_owned();
        let home = base.join("saved-home").to_string_lossy().into_owned();
        let global = Path::new(&home).join(".polybius/workflows");
        std::fs::create_dir_all(&global).expect("scratch");
        std::fs::write(global.join("shared.dwf.ts"), SERIALIZED).expect("write");
        std::fs::write(global.join("bad.dwf.ts"), "no block").expect("write");
        std::fs::write(global.join("bad name.dwf.ts"), SERIALIZED).expect("write");
        let meta = meta();

        let saved = save_saved_workflow(&SaveSavedWorkflowOptions {
            cwd: &cwd,
            name: "shared",
            meta: &meta,
            script: "1;\n",
            scope: None,
            home_dir: Some(&home),
        })
        .expect("saved");
        // The original's rows with the project directory mapped to this program's (R-ROOT-1:
        // a save lands under `.polybius/workflows`).
        let ported = |row: &str| {
            row.replace(
                ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR,
                SAVED_WORKFLOW_PROJECT_DIR,
            )
        };
        assert_eq!(
            saved.path,
            ported(&format!("{cwd}/.zcode/workflows/shared.dwf.ts"))
        );
        assert_eq!(saved.scope, SavedWorkflowScope::Project);
        assert!(!saved.overwritten);

        let rel = |value: Value| -> Value {
            serde_json::from_str(
                &value
                    .to_string()
                    .split(base.to_string_lossy().as_ref())
                    .collect::<Vec<_>>()
                    .join("<S>"),
            )
            .expect("json")
        };
        let list_json = |scope: Option<SavedWorkflowScope>| {
            let list = list_saved_workflows(&ListSavedWorkflowsOptions {
                cwd: &cwd,
                scope,
                home_dir: Some(&home),
            });
            rel(json!({ "entries": list.entries, "invalid": list.invalid }))
        };
        let invalid = json!([{"path":"<S>/saved-home/.polybius/workflows/bad name.dwf.ts","reason":"file name is not a usable workflow name"},{"path":"<S>/saved-home/.polybius/workflows/bad.dwf.ts","reason":"missing_frontmatter: file does not start with the `/* zcode-workflow` metadata block"}]);
        let args =
            json!({"pr":{"type":"string","required":true},"n":{"type":"number","default":3}});
        assert_eq!(
            list_json(None),
            json!({"entries":[{"name":"shared","description":"Review a PR","whenToUse":"on review","args":args,"scope":"project","path":ported("<S>/saved-proj/.zcode/workflows/shared.dwf.ts")}],"invalid":invalid})
        );
        assert_eq!(
            list_json(Some(SavedWorkflowScope::Global)),
            json!({"entries":[{"name":"shared","description":"Review a PR","whenToUse":"on review","args":args,"scope":"global","path":"<S>/saved-home/.polybius/workflows/shared.dwf.ts"}],"invalid":invalid})
        );

        let resolve = |name: &str| {
            resolve_saved_workflow(&ResolveSavedWorkflowOptions {
                cwd: &cwd,
                name,
                scope: None,
                home_dir: Some(&home),
            })
        };
        match resolve("shared") {
            SavedWorkflowResolveResult::Ok(found) => {
                assert_eq!(found.scope, SavedWorkflowScope::Project);
                assert_eq!(found.script, "1;\n");
                assert_eq!(found.body_line_offset, 11);
                assert_eq!(
                    found.source,
                    SERIALIZED.replace("await agent(\"x\");\n", "1;\n")
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            resolve("../x"),
            SavedWorkflowResolveResult::Failed(SavedWorkflowResolveFailure::InvalidName {
                detail: "workflow names may only contain letters, digits, '.', '-' and '_', and must be 1-64 characters".into()
            })
        );
        assert_eq!(
            resolve("nope"),
            SavedWorkflowResolveResult::Failed(SavedWorkflowResolveFailure::NotFound)
        );
        assert_eq!(
            find_saved_workflow_shadowing(&FindSavedWorkflowShadowingOptions {
                cwd: &cwd,
                name: "shared",
                scope: SavedWorkflowScope::Project,
                home_dir: Some(&home),
            }),
            Some(SavedWorkflowShadowing::HidesGlobal)
        );
        assert_eq!(
            move_saved_workflow(&MoveSavedWorkflowOptions {
                cwd: &cwd,
                name: "shared",
                home_dir: Some(&home),
            }),
            SavedWorkflowMoveResult::TargetExists {
                path: ported(&format!("{cwd}/.zcode/workflows/shared.dwf.ts"))
            }
        );
        std::fs::remove_dir_all(&base).expect("scratch removed");
    }
}

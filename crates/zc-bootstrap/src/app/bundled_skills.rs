//! Port of `apps/zcode-cli/packages/bootstrap/src/app/bundled-skills.ts` (225 lines): the pack of
//! skills an application brings along.
//!
//! The pack is no plugin: it is in no marketplace, has no switch, cannot be uninstalled and shows
//! up neither in the settings nor in the panel of references. The tools of a product feature are
//! registered by the runtime, so the skill that teaches the model these tools must be just as
//! impossible to remove.
//!
//! Where the pack comes from:
//! - beside the program: the candidates below each of the base directories, read in place;
//! - from a program that is one file: the assets below `zcode-bundled-skills/` are unpacked into
//!   `<cli storage>/bundled-skills/<hash>/`. The name of the directory is the identity of the
//!   content: a second start changes nothing, and of two starts at once one wins.
//!
//! THE PACK IS AN INPUT and empty in this build: `BundledPluginsHost::of_process` has neither assets
//! nor base directories, so the answer is a warning and no root.
//!
//! DIFFERENCES OF FORM: what the original takes from its process is [`BundledPluginsHost`]; a
//! missing asset has a message of this port's own. The one error that leaves the function, as in
//! the original, is that of removing the temporary directory.
//!
//! READ, NOT PROBED: another process that finishes the same target first; a list of files whose
//! entries have no path or are no objects.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::plugins::helpers::{make_directories, path_exists, read_directory};
use zc_adapters::plugins::zip_source::sha256_hex;
use zc_adapters::skills::roots::{dirname, join, resolve_path};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::skills::index::{SkillRoot, SkillScope, SkillSource};
use zc_json::stringify::to_string_pretty;

use super::bundled_plugins::{BundledPluginAssets, BundledPluginsHost, read_json};
use super::official_plugin_cache_fs::{
    OfficialPluginError, remove_tree, rename, write_file, write_file_with_mode,
};

pub use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;

pub const BUNDLED_SKILL_PACK_DIRECTORY_NAME: &str = "bundled-skills";
pub const BUNDLED_SKILL_PACK_SKILLS_DIRECTORY: &str = "skills";
pub const SEA_BUNDLED_SKILL_ASSET_PREFIX: &str = "zcode-bundled-skills/";

/// The files of the skill [`DYNAMIC_WORKFLOW_SKILL_NAME`] that make a pack complete.
const REQUIRED_SKILL_FILES: [&str; 3] = ["SKILL.md", "patterns.md", "examples.md"];

/// The places of the pack relative to a base directory: beside the sources, beside the built
/// program, in the resources of a desktop application.
const BUNDLED_SKILL_PACK_ROOT_CANDIDATES: [&str; 4] = ["packages", "..", "../..", "../../.."];

const SEED_MARKER_FILE: &str = ".zcode-bundled-skills-seed.json";
const DEFAULT_FILE_MODE: u32 = 0o644;

/// After every root of a plugin: of skills with the same name the first found is taken, and those of
/// the user, of the project and of a plugin all go before the pack's.
const BUNDLED_SKILL_ROOT_PRIORITY: i64 = 1_000_000;

struct SeaBundledSkillManifest {
    files: Vec<Value>,
    hash: String,
}

/// The input of [`resolve_bundled_skill_roots`].
#[derive(Clone, Default)]
pub struct ResolveBundledSkillRootsOptions {
    /// The storage of the command line program; only unpacking needs it.
    pub cli_storage_root: String,
    pub logger: Option<Arc<dyn Logger>>,
}

/// Every file here is required: a pack that lacks one is refused as a whole, instead of giving a
/// skill whose references lead nowhere.
pub fn bundled_skill_pack_required_paths() -> [String; 3] {
    REQUIRED_SKILL_FILES.map(|file| {
        format!("{BUNDLED_SKILL_PACK_SKILLS_DIRECTORY}/{DYNAMIC_WORKFLOW_SKILL_NAME}/{file}")
    })
}

/// The root of the pack's skills; none, and a warning, when there is no complete pack.
pub fn resolve_bundled_skill_roots(
    options: &ResolveBundledSkillRootsOptions,
    host: &BundledPluginsHost,
) -> Result<Vec<SkillRoot>, OfficialPluginError> {
    let pack_root = materialize_sea_bundled_skill_pack(options, host)?
        .or_else(|| resolve_filesystem_bundled_skill_pack_root(host));
    let Some(pack_root) = pack_root else {
        // Without the pack the model cannot load the skill behind `/workflow`. Not fatal, the
        // tool's description still holds the whole interface, but without this line the only
        // symptom would be worse scripts.
        warn(
            options,
            "Bundled skill pack unavailable",
            [("requiredPaths", json!(bundled_skill_pack_required_paths()))],
        );
        return Ok(Vec::new());
    };
    Ok(vec![SkillRoot {
        namespace: None,
        path: join(&pack_root, BUNDLED_SKILL_PACK_SKILLS_DIRECTORY),
        scope: SkillScope::System,
        source: SkillSource::Bundled,
        priority: BUNDLED_SKILL_ROOT_PRIORITY,
        plugin_id: None,
    }])
}

/// The required files `pack_root` lacks.
pub fn find_missing_bundled_skill_pack_paths(pack_root: &str) -> Vec<String> {
    let mut paths = bundled_skill_pack_required_paths().to_vec();
    paths.retain(|path| !path_exists(&join(pack_root, path)));
    paths
}

fn resolve_filesystem_bundled_skill_pack_root(host: &BundledPluginsHost) -> Option<String> {
    let mut places = host.base_dirs.iter().flat_map(|base_dir| {
        let base_dir = resolve_path(&host.process.cwd, base_dir);
        BUNDLED_SKILL_PACK_ROOT_CANDIDATES.map(|above| {
            resolve_path(
                &base_dir,
                &format!("{above}/{BUNDLED_SKILL_PACK_DIRECTORY_NAME}"),
            )
        })
    });
    places.find(|pack_root| {
        path_exists(&join(pack_root, BUNDLED_SKILL_PACK_SKILLS_DIRECTORY))
            && find_missing_bundled_skill_pack_paths(pack_root).is_empty()
    })
}

/// Unpacks the assets of a program that is one file; `None` when it has none, or when unpacking
/// failed and no complete pack is there.
fn materialize_sea_bundled_skill_pack(
    options: &ResolveBundledSkillRootsOptions,
    host: &BundledPluginsHost,
) -> Result<Option<String>, OfficialPluginError> {
    let Some(assets) = host.assets.as_deref() else {
        return Ok(None);
    };
    let Some(manifest) = read_sea_manifest(assets) else {
        return Ok(None);
    };
    let packs_root = join(&options.cli_storage_root, BUNDLED_SKILL_PACK_DIRECTORY_NAME);
    let target_root = join(&packs_root, &manifest.hash);
    if is_seed_complete(&target_root, &manifest.hash) {
        return Ok(Some(target_root));
    }

    // The files go into a directory of this process and are moved in one step. When that fails and
    // the target is complete, another process came first; any other failure falls back to a complete
    // older pack.
    let temporary_root = format!(
        "{target_root}.tmp-{}-{}",
        std::process::id(),
        host.clock.wall_ms()
    );
    let Err(error) = write_pack(
        assets,
        &manifest,
        &packs_root,
        &temporary_root,
        &target_root,
    ) else {
        return Ok(Some(target_root));
    };
    remove_tree(&temporary_root, 0, 0, host.clock.as_ref())?;
    if is_seed_complete(&target_root, &manifest.hash) {
        return Ok(Some(target_root));
    }
    let fallback_root = find_usable_seeded_pack(&packs_root);
    let mut details = vec![("error", json!(error.message))];
    details.extend(
        fallback_root
            .iter()
            .map(|root| ("fallbackRoot", json!(root))),
    );
    details.push(("targetRoot", json!(target_root)));
    warn(options, "Bundled skill pack seed degraded", details);
    Ok(fallback_root)
}

fn write_pack(
    assets: &dyn BundledPluginAssets,
    manifest: &SeaBundledSkillManifest,
    packs_root: &str,
    temporary_root: &str,
    target_root: &str,
) -> Result<(), OfficialPluginError> {
    make_directories(temporary_root)?;
    for file in &manifest.files {
        let path = file["path"].as_str().unwrap_or("undefined");
        let key = format!("{SEA_BUNDLED_SKILL_ASSET_PREFIX}{path}");
        let bytes = assets.asset(&key).ok_or_else(|| {
            OfficialPluginError::new(format!("Bundled skill asset is missing: {key}"))
        })?;
        if file["sha256"] != sha256_hex(&bytes) {
            return Err(OfficialPluginError::new(format!(
                "Bundled skill asset hash mismatch: {path}"
            )));
        }
        let output_path = join(temporary_root, path);
        make_directories(&dirname(&output_path))?;
        let mode = file["mode"].as_u64().map(|mode| mode as u32);
        write_file_with_mode(&output_path, &bytes, mode.unwrap_or(DEFAULT_FILE_MODE))?;
    }
    let marker = to_string_pretty(&json!({ "hash": manifest.hash, "version": 1 }), 2);
    write_file(&join(temporary_root, SEED_MARKER_FILE), marker.as_bytes())?;
    make_directories(packs_root)?;
    rename(temporary_root, target_root)
}

fn is_seed_complete(target_root: &str, expected_hash: &str) -> bool {
    let marker = read_json(&join(target_root, SEED_MARKER_FILE));
    marker.is_some_and(|marker| marker["hash"] == expected_hash)
        && find_missing_bundled_skill_pack_paths(target_root).is_empty()
}

fn find_usable_seeded_pack(packs_root: &str) -> Option<String> {
    let entries = read_directory(packs_root).ok()?.into_iter();
    let mut packs = entries
        .filter(|(name, kind)| kind.is_dir() && !name.contains(".tmp-"))
        .map(|(name, _)| join(packs_root, &name));
    packs.find(|pack_root| {
        let marker = read_json(&join(pack_root, SEED_MARKER_FILE));
        marker.is_some_and(|marker| {
            let hash = marker["hash"].as_str();
            hash.is_some_and(|hash| is_seed_complete(pack_root, hash))
        })
    })
}

fn read_sea_manifest(assets: &dyn BundledPluginAssets) -> Option<SeaBundledSkillManifest> {
    let bytes = assets.asset(&format!("{SEA_BUNDLED_SKILL_ASSET_PREFIX}manifest.json"))?;
    let mut manifest = js_json_parse(&String::from_utf8_lossy(&bytes)).ok()?;
    if manifest.get("version")?.as_f64() != Some(1.0) {
        return None;
    }
    let hash = manifest.get("hash")?.as_str()?.to_string();
    match manifest.get_mut("files")?.take() {
        Value::Array(files) => Some(SeaBundledSkillManifest { files, hash }),
        _ => None,
    }
}

fn warn(
    options: &ResolveBundledSkillRootsOptions,
    message: &str,
    details: impl IntoIterator<Item = (&'static str, Value)>,
) {
    let Some(logger) = &options.logger else {
        return;
    };
    let details = details.into_iter();
    let context = LogContext {
        module: Some("bootstrap.bundled_skills".to_string()),
        extra: details
            .map(|(key, value)| (key.to_string(), value))
            .collect::<Map<_, _>>(),
        ..LogContext::default()
    };
    logger.warn(message, Some(&context));
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    use super::*;
    use crate::app::bundled_plugins::candidate_base_dirs;
    use crate::app::bundled_plugins::tests::{Warnings, at, members, set_mode};
    use crate::app::official_plugin_cache_fs::probe::scratch;
    use crate::app::official_plugin_runtime::PluginHostProcess;

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let record = include_str!("../../../../lanes/t23/skills_probe.out");
        let start = format!("{{\"kind\":\"{kind}\"");
        let rows = record.lines().filter(|line| line.starts_with(&start));
        let rows: Vec<Value> = rows
            .map(|line| serde_json::from_str(line).expect("a JSON row"))
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    /// What stands below `directory`, in the form of the record.
    fn dump(directory: &Path, prefix: &str, tree: &mut BTreeMap<String, Value>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries {
            let entry = entry.expect("an entry");
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().expect("a type");
            let value = if kind.is_dir() {
                dump(&entry.path(), &format!("{name}/"), tree);
                Value::Null
            } else if kind.is_symlink() {
                json!("a link")
            } else {
                let mode = entry.metadata().expect("the metadata").permissions().mode();
                let text = fs::read_to_string(entry.path()).expect("a text");
                json!([mode & 0o777, text])
            };
            tree.insert(name, value);
        }
    }

    /// The case's directory and the name of the temporary directory become the record's words. A
    /// file system says EEXIST or ENOTEMPTY about a directory that is not empty; the record has the
    /// first.
    fn mask(value: &Value, place: &str) -> Value {
        let mut text = value.to_string().replace(place, "SCRATCH").replace(
            "ENOTEMPTY: directory not empty",
            "EEXIST: file already exists",
        );
        let own = format!(".tmp-{}-", std::process::id());
        while let Some(start) = text.find(&own) {
            let rest = &text[start + own.len()..];
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            let end = start + own.len() + digits;
            text.replace_range(start..end, ".tmp-STAMP");
        }
        serde_json::from_str(&text).expect("a value")
    }

    /// Runs one recorded step in `root` and compares it.
    fn check(name: &str, root: &Path, step: &Value) {
        let place = root.display().to_string();
        let real = |value: &Value| value.as_str().map(|text| text.replace("SCRATCH", &place));
        for (path, text) in members(&step["files"]) {
            fs::write(at(root, path), text.as_str().expect("a text")).expect("a file");
            set_mode(&root.join(path), 0o644);
        }
        for (path, target) in members(&step["links"]) {
            symlink(real(target).expect("a target"), at(root, path)).expect("a link");
        }
        for (path, mode) in members(&step["modes"]) {
            set_mode(&root.join(path), mode.as_u64().expect("a mode"));
        }
        let store = root.join("store");
        let mut before = BTreeMap::new();
        dump(&store, "", &mut before);
        let assets = step["assets"].as_object().map(|assets| {
            let assets = assets.iter().map(|(key, text)| {
                let bytes = text.as_str().expect("a text").as_bytes().to_vec();
                (key.clone(), bytes)
            });
            Arc::new(assets.collect::<HashMap<_, _>>()) as Arc<dyn BundledPluginAssets>
        });
        let cwd = root.join(step["bases"][2].as_str().expect("a directory"));
        let process = PluginHostProcess {
            exec_path: "EXEC".to_string(),
            exec_argv: Vec::new(),
            entrypoint: real(&step["bases"][0]),
            cwd: cwd.display().to_string(),
            is_sea: assets.is_some(),
        };
        let host = BundledPluginsHost {
            base_dirs: candidate_base_dirs(&process, real(&step["bases"][1]).as_deref()),
            process,
            assets,
            ..BundledPluginsHost::of_process()
        };
        let warnings = Arc::new(Warnings::default());
        let options = ResolveBundledSkillRootsOptions {
            cli_storage_root: store.display().to_string(),
            logger: Some(warnings.clone()),
        };
        let result = resolve_bundled_skill_roots(&options, &host);
        for (path, _) in members(&step["modes"]) {
            set_mode(&root.join(path), 0o755);
        }

        let mut after = BTreeMap::new();
        dump(&store, "", &mut after);
        let missing = before.keys().filter(|path| !after.contains_key(*path));
        let gone: Vec<&String> = missing.collect();
        let changed = after
            .iter()
            .filter(|(path, entry)| before.get(*path) != Some(entry));
        let tree: Map<String, Value> = changed
            .map(|(path, entry)| (path.clone(), entry.clone()))
            .collect();
        let (result, error) = match result {
            Ok(roots) => (json!(roots), Value::Null),
            Err(error) => (Value::Null, json!(error.message)),
        };
        let logs = json!(*warnings.0.lock().expect("the warnings"));
        for (part, own) in [
            ("result", result),
            ("error", error),
            ("logs", logs),
            ("tree", Value::Object(tree)),
            ("gone", json!(gone)),
        ] {
            assert_eq!(mask(&own, &place), step[part], "{name}: {part}");
        }
    }

    /// The rows `pack` of skills_probe.out.
    #[test]
    fn the_pack_is_found_or_unpacked_as_in_the_original() {
        let scratch = scratch("bundled-skills");
        let mut count = 0;
        for row in rows("pack", 42) {
            let name = row["case"].as_str().expect("a name");
            let root = scratch.join(name);
            for directory in ["d/e/entry", "d/e/run", "d/e/work"] {
                fs::create_dir_all(root.join(directory)).expect("a directory");
            }
            for step in row["steps"].as_array().expect("steps") {
                count += 1;
                check(name, &root, step);
            }
        }
        assert_eq!(count, 57);
    }

    /// The rows `missing` of skills_probe.out.
    #[test]
    fn a_pack_names_what_it_lacks() {
        let scratch = scratch("bundled-skills-missing");
        for row in rows("missing", 4) {
            let root = scratch.join(row["case"].as_str().expect("a name"));
            for (path, text) in members(&row["files"]) {
                fs::write(at(&root, path), text.as_str().expect("a text")).expect("a file");
            }
            let missing = find_missing_bundled_skill_pack_paths(&root.display().to_string());
            assert_eq!(json!(missing), row["value"], "{}", row["case"]);
        }
    }
}

//! Port of `packages/services/src/remote-projects/validation.ts` (47 lines): the schemas of a
//! remote project, its target, its roots and its cache entry.
//!
//! The file has no type of its own. A target names its credentials by their keys and holds none.
//!
//! Proven by the 73 `schema` rows of lanes/t26/group_j_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured): the parsed value, or code, path and message of every issue.

use std::collections::HashSet;

use serde_json::Value;
use zc_schema::schema::url;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string,
};
use zc_shared::remote_asset_install_mode::{REMOTE_ASSET_INSTALL_MODES, RemoteAssetInstallMode};

/// A text that is not empty once the white space around it is gone.
pub fn text() -> Schema {
    string().trim().min(1)
}

/// Where a remote project runs.
pub fn target_schema() -> Schema {
    let install_modes = REMOTE_ASSET_INSTALL_MODES.map(RemoteAssetInstallMode::as_str);
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("ssh")),
                ("host", text()),
                ("username", text()),
                ("port", number().int().min(1).max(65535).optional()),
                ("sshConfigAlias", string().optional()),
                ("privateKeyPath", string().optional()),
                ("passwordCredentialKey", text().optional()),
                ("privateKeyPassphraseCredentialKey", text().optional()),
                ("assetInstallMode", enum_(&install_modes).optional()),
                (
                    "resourcePackages",
                    object([("selectedPackageIds", array(string()).optional())])
                        .strict()
                        .optional(),
                ),
            ])
            .strict(),
            object([
                ("kind", literal("wsl")),
                ("distro", text().optional()),
                ("user", text().optional()),
            ])
            .strict(),
            object([("kind", literal("docker")), ("container", text())]).strict(),
            object([
                ("kind", literal("server")),
                ("url", url()),
                ("name", text().optional()),
                ("workspacePath", text().optional()),
                ("serverId", text().optional()),
                ("tokenCredentialKey", text().optional()),
            ])
            .strict(),
        ],
    )
}

/// One root directory of a project.
pub fn root_schema() -> Schema {
    object([
        ("rootPath", text()),
        ("position", number().int().nonnegative()),
        ("isPrimary", boolean()),
    ])
    .strict()
}

/// The cache entry of a project: no root twice, and one primary root unless there is none at all.
pub fn cache_schema() -> Schema {
    object([
        ("projectId", text()),
        ("name", text()),
        ("roots", array(root_schema())),
    ])
    .strict()
    .refine(has_valid_roots, "remote-project.invalid-roots")
}

fn has_valid_roots(entry: &Value) -> bool {
    let roots = entry["roots"].as_array().map_or(&[][..], Vec::as_slice);
    let paths: HashSet<_> = roots.iter().map(|root| root["rootPath"].as_str()).collect();
    let primary = roots.iter().filter(|root| root["isPrimary"] == true);
    paths.len() == roots.len() && (roots.is_empty() || primary.count() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const RECORD: &str = include_str!("../../../../lanes/t26/group_j_probe.out");

    #[test]
    fn remote_projects_are_validated_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "schema" {
                continue;
            }
            count += 1;
            let schema = match row["name"].as_str().expect("a name") {
                "text" => text(),
                "target" => target_schema(),
                "root" => root_schema(),
                _ => cache_schema(),
            };
            match schema.parse(&row["input"]) {
                Ok(value) => assert_eq!(row.get("value"), Some(&value), "row {count}"),
                Err(error) => {
                    let issues: Vec<Value> = error
                        .issues
                        .iter()
                        .map(|issue| {
                            let all = issue.to_json();
                            json!({"code": all["code"], "path": all["path"], "message": all["message"]})
                        })
                        .collect();
                    assert_eq!(row.get("issues"), Some(&Value::from(issues)), "row {count}");
                }
            }
        }
        assert_eq!(count, 73);
    }
}

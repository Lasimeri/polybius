//! The hosts of the original's vendor are not built in to this program (the owner's order: no
//! connection to the vendor's or to Chinese services). This test reads every file under
//! `crates/` and fails when a line that is not a comment names such a host in a file that is not
//! in [`BASELINE`], or in more lines than the baseline allows for that file.
//!
//! A line names a vendor host when it holds one of the names of [`host_names`]. The company name
//! counts in lower case only, as hosts, identifiers of the wire and module names spell it; the
//! type names of the ported account access (`...Account`) are no hosts. Backslashes are removed
//! before a line is read, so a host inside a regular expression counts as well.
//!
//! The names are put together from parts here, and [`BASELINE`] writes `VENDOR` for the company
//! name in a path, so that this file does not match its own rule.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use zc_shared::official_platform_policy::set_official_service_switches;
use zc_shared::plugin_marketplaces::{
    CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID, default_plugin_marketplaces,
    resolve_default_plugin_marketplaces,
};

/// The files that may name a vendor host: the path under `crates/`, the number of lines, why.
/// A smaller count than the one written here is welcome: lower the number then.
const BASELINE: [(&str, usize, &str); 34] = [
    (
        "zc-adapters/src/model/tool_search.rs",
        3,
        "access type names of the original's configuration",
    ),
    (
        "zc-bootstrap/src/app/official_plugin_definitions.rs",
        1,
        "a data table of the original: the author's name in a store entry, no address",
    ),
    (
        "zc-contracts/src/interfaces/model_catalog_port.rs",
        3,
        "test fixture: a provider id",
    ),
    (
        "zc-contracts/src/tools/workflow_settings.rs",
        3,
        "test fixture: model references",
    ),
    (
        "zc-i18n/src/locales/en_us.rs",
        7,
        "the original's texts: the product name",
    ),
    (
        "zc-i18n/src/locales/fa.rs",
        7,
        "the original's texts: the product name",
    ),
    (
        "zc-i18n/src/locales/zh_cn.rs",
        7,
        "the original's texts: the product name",
    ),
    (
        "zc-provider-node/src/index.rs",
        1,
        "the name of a module of this crate",
    ),
    (
        "zc-provider-node/src/lib.rs",
        1,
        "the name of a module of this crate",
    ),
    (
        "zc-provider-node/src/provider_config_runtime.rs",
        5,
        "function and module names",
    ),
    (
        "zc-provider-node/src/retired_VENDOR_provider_migration.rs",
        3,
        "ids of the retired providers the migration removes",
    ),
    (
        "zc-provider-node/src/zcode_builtin_cache_paths.rs",
        5,
        "test fixture: origins that name a cache directory",
    ),
    (
        "zc-provider/src/account_provider_resolution.rs",
        6,
        "access type names and function names",
    ),
    (
        "zc-provider/src/config/provider_config.rs",
        11,
        "access type names and function names",
    ),
    (
        "zc-provider/src/config/provider_data_schema.rs",
        9,
        "access type names of the schema",
    ),
    (
        "zc-provider/src/config/schema.rs",
        7,
        "schema functions; test fixture: a provider name",
    ),
    (
        "zc-provider/src/config_service.rs",
        2,
        "a function name; test fixture: a provider name",
    ),
    (
        "zc-provider/src/resolver.rs",
        3,
        "access type names and function names",
    ),
    ("zc-provider/src/sources.rs", 1, "a function name"),
    (
        "zc-shared/src/conversation_share.rs",
        9,
        "test fixture: share links",
    ),
    (
        "zc-shared/src/model_provider_family.rs",
        1,
        "test fixture: a base address",
    ),
    (
        "zc-shared/src/off_peak_types.rs",
        1,
        "test fixture: a provider name",
    ),
    (
        "zc-shared/src/official_mcp_auth.rs",
        10,
        "test fixture: origins the declaration accepts and refuses",
    ),
    (
        "zc-shared/src/official_platform_policy.rs",
        17,
        "the hosts the egress check REFUSES, and its tests",
    ),
    (
        "zc-shared/src/project_access_token_client.rs",
        1,
        "test fixture: an origin",
    ),
    (
        "zc-shared/src/rewards_embedded.rs",
        9,
        "the origins of the original's rewards page, without a caller; its tests",
    ),
    (
        "zc-shared/src/usage_stats.rs",
        1,
        "test fixture: an access type name",
    ),
    (
        "zc-shared/src/validation_app_settings.rs",
        2,
        "test fixture: an endpoint setting",
    ),
    (
        "zc-shared/src/web_remote_control.rs",
        2,
        "test fixture: a remote control link",
    ),
    (
        "zc-shared/src/zcode_endpoint.rs",
        28,
        "the original's product endpoint constants, and their tests",
    ),
    (
        "zc-shared/src/zcode_protocol/index.rs",
        9,
        "access type names of the protocol schema",
    ),
    (
        "zc-shared/src/zcode_protocol_v4/command.rs",
        1,
        "test fixture: a model reference",
    ),
    (
        "zc-shared/src/zcode_protocol_v4/shared_context_import.rs",
        8,
        "test fixture: share links",
    ),
    (
        "zc-shared/src/zcode_slash_command_help.rs",
        3,
        "the original's texts: the product name",
    ),
];

/// The company name, in lower case.
fn company() -> String {
    ["zhi", "pu"].concat()
}

/// The host names, in lower case. The first counts only as a whole word with whatever subdomain
/// before it; the others count anywhere.
fn host_names() -> (String, [String; 3]) {
    (
        ["z", ".ai"].concat(),
        [
            ["bigmodel", ".cn"].concat(),
            ["chatglm", ".cn"].concat(),
            ["tsing", "hua"].concat(),
        ],
    )
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether `line` names a vendor host (see the file comment).
fn names_vendor_host(line: &str) -> bool {
    let line = line.replace('\\', "");
    if line.contains(&company()) {
        return true;
    }
    let line = line.to_ascii_lowercase();
    let (short, others) = host_names();
    if others.iter().any(|name| line.contains(name.as_str())) {
        return true;
    }
    let bytes = line.as_bytes();
    line.match_indices(short.as_str()).any(|(at, _)| {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(at + short.len()).copied();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            files_below(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn no_new_line_names_a_vendor_host() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    files_below(crates, &mut files);
    files.sort();
    assert!(
        files.len() > 1000,
        "the workspace's sources: {}",
        files.len()
    );
    let allowed: BTreeMap<String, usize> = BASELINE
        .iter()
        .map(|(path, count, _)| (path.replace("VENDOR", &company()), *count))
        .collect();
    assert_eq!(allowed.len(), BASELINE.len(), "a file is listed twice");
    let mut broken = Vec::new();
    for path in &files {
        let relative = path
            .strip_prefix(crates)
            .expect("under crates")
            .to_str()
            .expect("a UTF-8 path")
            .to_owned();
        let rust = relative.ends_with(".rs");
        let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<usize> = text
            .lines()
            .enumerate()
            .filter(|(_, line)| !(rust && line.trim_start().starts_with("//")))
            .filter(|(_, line)| names_vendor_host(line))
            .map(|(index, _)| index + 1)
            .collect();
        let limit = allowed.get(&relative).copied().unwrap_or(0);
        if lines.len() > limit {
            broken.push(format!(
                "{relative}: {} lines, {limit} allowed (lines {lines:?})",
                lines.len()
            ));
        }
    }
    assert!(
        broken.is_empty(),
        "a vendor host is named in a new place:\n{}\n\
         Do not build the host in: make the address an input without a default, or leave the \
         value out and record the deviation in the file header. Only a data table of the \
         original, a schema example or a test fixture that no network call can reach may stay: \
         then add the file, its count and the reason to BASELINE in \
         crates/zc-shared/tests/vendor_hosts.rs.",
        broken.join("\n")
    );
}

#[test]
fn the_line_rule_tells_a_host_from_other_words() {
    let (short, others) = host_names();
    for host in [
        format!("https://{short}"),
        format!("\"https://cdn.{short}/x\""),
        format!("API.{}:443", short.to_uppercase()),
        format!("api\\\\.{}", short.replace('.', "\\\\.")),
        format!("https://open.{}/api", others[0]),
        format!("https://{}", others[1]),
        format!("https://mirrors.{}.edu.cn", others[2]),
        format!("https://{}ai.cn", company()),
    ] {
        assert!(names_vendor_host(&host), "{host}");
    }
    for other in [
        format!("https://xy{short}"),
        format!("{short}r"),
        format!("{}Account", ["Zhi", "pu"].concat()),
        "https://github.com".to_owned(),
    ] {
        assert!(!names_vendor_host(&other), "{other}");
    }
}

/// The original's default marketplaces hold the vendor's address: always in the full list, and
/// in the resolved list while its marketplace switch is on
/// (`lanes/t23/plugin_marketplaces_probe.out`). Here it is in neither, whatever the switch says.
/// This test alone in this process sets the switches.
#[test]
fn no_default_marketplace_comes_from_the_vendor() {
    for switches in [
        json!({}),
        json!({ "marketplace": true }),
        json!({ "marketplace": true, "clientConfig": true }),
    ] {
        set_official_service_switches(&switches);
        for list in [
            default_plugin_marketplaces(),
            resolve_default_plugin_marketplaces(),
        ] {
            let ids: Vec<&str> = list.iter().map(|entry| entry.id.as_str()).collect();
            assert_eq!(ids, [CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID], "{switches}");
            assert_eq!(list[0].source, "anthropics/claude-plugins-official");
            assert!(!list.iter().any(|entry| names_vendor_host(&entry.source)));
        }
    }
    set_official_service_switches(&json!({}));
}

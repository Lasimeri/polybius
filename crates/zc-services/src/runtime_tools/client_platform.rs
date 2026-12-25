//! Port of `packages/services/src/runtime-tools/clientPlatform.ts` (33 lines): the names of the
//! machine's system and processor as a release's file names spell them.
//!
//! Three variables replace an answer when they hold more than white space. They are read through
//! `zc_shared::port_env`; the inner functions take the lookup, so that a test hands one in.
//!
//! The original looks a name up in a plain object, which also answers names that every object
//! inherits. Its rows for a system `constructor` and a processor `toString` hold the text of the
//! function found there, and so do the answers here. The other inherited names answer themselves
//! here; the original's answer for them is READ, NOT PROBED. No machine has such a name.
//!
//! Proven by the 36 `client-platform` rows of lanes/t26/group_d_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use zc_libs::node_os;
use zc_shared::port_env::process_var;

/// How a variable of the environment is read.
type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The system as a release names it; without an argument the one this program runs on.
pub fn resolve_release_target(platform: Option<&str>) -> String {
    release_target(&process_var, platform.unwrap_or(node_os::platform()))
}

/// The processor as a release names it; without an argument the one this program runs on.
pub fn resolve_release_arch(arch: Option<&str>) -> String {
    release_arch(&process_var, arch.unwrap_or(node_os::arch()))
}

/// System and processor in one name, joined by a hyphen.
pub fn resolve_client_config_platform(platform: Option<&str>, arch: Option<&str>) -> String {
    client_config_platform(
        &process_var,
        platform.unwrap_or(node_os::platform()),
        arch.unwrap_or(node_os::arch()),
    )
}

/// The value of a variable without white space at its ends; `None` when nothing is left.
fn read_override(lookup: Lookup, name: &str) -> Option<String> {
    let value = lookup(name)?;
    let value = value.trim_matches(zc_json::number::is_js_whitespace);
    (!value.is_empty()).then(|| value.to_owned())
}

/// What the original's object answers for a name that is none of its own.
fn unmapped(name: &str) -> &str {
    match name {
        "constructor" => "function Object() { [native code] }",
        "toString" => "function toString() { [native code] }",
        other => other,
    }
}

fn release_target(lookup: Lookup, platform: &str) -> String {
    read_override(lookup, "ZCODE_TEST_RELEASE_TARGET").unwrap_or_else(|| {
        match platform {
            "win32" => "windows",
            other => unmapped(other),
        }
        .to_owned()
    })
}

fn release_arch(lookup: Lookup, arch: &str) -> String {
    read_override(lookup, "ZCODE_TEST_RELEASE_ARCH").unwrap_or_else(|| {
        match arch {
            "x64" => "x86_64",
            "arm64" => "aarch64",
            other => unmapped(other),
        }
        .to_owned()
    })
}

fn client_config_platform(lookup: Lookup, platform: &str, arch: &str) -> String {
    read_override(lookup, "ZCODE_TEST_CLIENT_CONFIG_PLATFORM").unwrap_or_else(|| {
        let target = release_target(lookup, platform);
        let arch = release_arch(lookup, arch);
        format!("{target}-{arch}")
    })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_names_are_those_of_the_rows() {
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/group_d_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == "client-platform")
            .collect();
        assert_eq!(rows.len(), 36);
        for row in &rows {
            let lookup = |name: &str| row["env"][name].as_str().map(str::to_owned);
            let platform = row["platform"].as_str().expect("a platform");
            let arch = row["arch"].as_str().expect("an architecture");
            assert_eq!(row["target"], release_target(&lookup, platform), "{row}");
            assert_eq!(row["releaseArch"], release_arch(&lookup, arch), "{row}");
            assert_eq!(
                row["client"],
                client_config_platform(&lookup, platform, arch),
                "{row}"
            );
        }
    }
}

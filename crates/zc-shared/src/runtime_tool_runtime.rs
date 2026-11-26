//! Port of `packages/shared/src/runtime-tool-runtime.ts`: the search tools bundled with the
//! runtime and the versions deployed to remotes.
//!
//! `Record<RuntimeToolId, ...>` tables are arrays of `(id, descriptor)` pairs in the TypeScript
//! key order; `resolveEntrySegments` is a function pointer.

use serde::{Deserialize, Serialize};

/// A bundled runtime tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeToolId {
    /// `"bfs"`
    Bfs,
    /// `"ripgrep"`
    Ripgrep,
    /// `"ugrep"`
    Ugrep,
}

/// How a runtime tool is found.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeToolRuntimeDescriptor {
    /// The environment variable that overrides the binary.
    pub binary_env_var: &'static str,
    /// The resource directory of the bundled binary.
    pub bundled_resource_dir: &'static str,
    /// The path segments of the binary inside the resource directory, per platform.
    pub resolve_entry_segments: fn(&str) -> Vec<String>,
}

/// A runtime tool deployed to remotes.
#[derive(Debug, Clone, Copy)]
pub struct RemoteRuntimeToolDescriptor {
    /// The environment variable that overrides the binary.
    pub binary_env_var: &'static str,
    /// The resource directory of the bundled binary.
    pub bundled_resource_dir: &'static str,
    /// The path segments of the binary inside the resource directory, per platform.
    pub resolve_entry_segments: fn(&str) -> Vec<String>,
    /// The deployed version per platform (`process.platform` names).
    pub versions: &'static [(&'static str, &'static str)],
}

/// A tool to deploy to a remote platform.
#[derive(Debug, Clone)]
pub struct ResolvedRemoteRuntimeTool {
    /// The tool.
    pub tool_id: RuntimeToolId,
    /// Its descriptor.
    pub runtime: RemoteRuntimeToolDescriptor,
    /// The version for the platform.
    pub version: String,
}

fn resolve_platform_binary_name(binary_name: &str, platform: &str) -> String {
    if platform == "win32" {
        format!("{binary_name}.exe")
    } else {
        binary_name.to_owned()
    }
}

fn bfs_entry_segments(platform: &str) -> Vec<String> {
    vec![resolve_platform_binary_name("bfs", platform)]
}

fn ripgrep_entry_segments(platform: &str) -> Vec<String> {
    vec![resolve_platform_binary_name("rg", platform)]
}

fn ugrep_entry_segments(platform: &str) -> Vec<String> {
    vec![resolve_platform_binary_name("ugrep", platform)]
}

const BFS: RuntimeToolRuntimeDescriptor = RuntimeToolRuntimeDescriptor {
    binary_env_var: "ZCODE_BFS_BINARY",
    bundled_resource_dir: "bfs",
    resolve_entry_segments: bfs_entry_segments,
};

const RIPGREP: RuntimeToolRuntimeDescriptor = RuntimeToolRuntimeDescriptor {
    binary_env_var: "ZCODE_RG_BINARY",
    bundled_resource_dir: "ripgrep",
    resolve_entry_segments: ripgrep_entry_segments,
};

const UGREP: RuntimeToolRuntimeDescriptor = RuntimeToolRuntimeDescriptor {
    binary_env_var: "ZCODE_UGREP_BINARY",
    bundled_resource_dir: "ugrep",
    resolve_entry_segments: ugrep_entry_segments,
};

/// The runtime tools.
pub const RUNTIME_TOOL_RUNTIME: [(RuntimeToolId, RuntimeToolRuntimeDescriptor); 3] = [
    (RuntimeToolId::Bfs, BFS),
    (RuntimeToolId::Ripgrep, RIPGREP),
    (RuntimeToolId::Ugrep, UGREP),
];

const fn remote(
    base: RuntimeToolRuntimeDescriptor,
    versions: &'static [(&'static str, &'static str)],
) -> RemoteRuntimeToolDescriptor {
    RemoteRuntimeToolDescriptor {
        binary_env_var: base.binary_env_var,
        bundled_resource_dir: base.bundled_resource_dir,
        resolve_entry_segments: base.resolve_entry_segments,
        versions,
    }
}

/// The runtime tools deployed to remotes, with their versions per platform.
pub const REMOTE_RUNTIME_TOOL_RUNTIME: [(RuntimeToolId, RemoteRuntimeToolDescriptor); 3] = [
    (RuntimeToolId::Bfs, remote(BFS, &[("linux", "v4.1.1-2")])),
    (
        RuntimeToolId::Ripgrep,
        remote(RIPGREP, &[("darwin", "v13.0.0-10"), ("linux", "v14.1.1-1")]),
    ),
    (
        RuntimeToolId::Ugrep,
        remote(UGREP, &[("linux", "v7.8.4-1")]),
    ),
];

/// The tools to deploy to a remote of `platform`.
pub fn get_remote_runtime_tools_for_platform(platform: &str) -> Vec<ResolvedRemoteRuntimeTool> {
    // Linux remotes moved to the three native-search tools, but Darwin still depends on the
    // legacy rg13. The deployment set must be resolved per target platform; one global version
    // must not let the two release lines overwrite each other.
    REMOTE_RUNTIME_TOOL_RUNTIME
        .iter()
        .filter_map(|(tool_id, runtime)| {
            runtime
                .versions
                .iter()
                .find(|(name, _)| *name == platform)
                .map(|(_, version)| ResolvedRemoteRuntimeTool {
                    tool_id: *tool_id,
                    runtime: *runtime,
                    version: (*version).to_owned(),
                })
        })
        .collect()
}

/// The descriptor of a runtime tool.
pub fn get_runtime_tool_runtime(tool_id: RuntimeToolId) -> RuntimeToolRuntimeDescriptor {
    match tool_id {
        RuntimeToolId::Bfs => BFS,
        RuntimeToolId::Ripgrep => RIPGREP,
        RuntimeToolId::Ugrep => UGREP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_tools_per_platform() {
        let linux: Vec<(RuntimeToolId, String)> = get_remote_runtime_tools_for_platform("linux")
            .into_iter()
            .map(|tool| (tool.tool_id, tool.version))
            .collect();
        assert_eq!(
            linux,
            vec![
                (RuntimeToolId::Bfs, "v4.1.1-2".to_owned()),
                (RuntimeToolId::Ripgrep, "v14.1.1-1".to_owned()),
                (RuntimeToolId::Ugrep, "v7.8.4-1".to_owned()),
            ]
        );
        let darwin = get_remote_runtime_tools_for_platform("darwin");
        assert_eq!(darwin.len(), 1);
        assert_eq!(darwin[0].tool_id, RuntimeToolId::Ripgrep);
        assert!(get_remote_runtime_tools_for_platform("win32").is_empty());
        let ripgrep = get_runtime_tool_runtime(RuntimeToolId::Ripgrep);
        assert_eq!(
            (ripgrep.resolve_entry_segments)("win32"),
            vec!["rg.exe".to_owned()]
        );
        assert_eq!(
            (ripgrep.resolve_entry_segments)("linux"),
            vec!["rg".to_owned()]
        );
    }
}

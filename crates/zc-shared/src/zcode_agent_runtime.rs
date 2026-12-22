//! Port of `packages/shared/src/zcode-agent-runtime.ts`: the descriptor of the bundled agent
//! runtime (binary name, environment variable, resource directory, spawn arguments).
//!
//! Differences from the TypeScript: the descriptor is a `const` struct of static data;
//! `resolveEntrySegments` is a function pointer, and `resolveNodeBundleSegments` (which reads
//! `this.nodeBundleEntryFile`) is a method.

/// The kind of the agent binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ZCodeAgentBinaryKind {
    /// `"native-binary"`
    #[serde(rename = "native-binary")]
    NativeBinary,
}

/// How the bundled agent runtime is found and started.
#[derive(Debug, Clone, Copy)]
pub struct ZCodeAgentRuntimeDescriptor {
    /// The binary kind.
    pub binary_kind: ZCodeAgentBinaryKind,
    /// The environment variable that overrides the binary path.
    pub binary_env_var: &'static str,
    /// The bundled resource directory.
    pub bundled_resource_dir: &'static str,
    /// The runtime version.
    pub version: &'static str,
    /// The spawn arguments.
    pub spawn_args: &'static [&'static str],
    /// The native configuration directory.
    pub native_config_dir: &'static str,
    /// The native configuration file name.
    pub native_config_file_name: &'static str,
    /// The message shown when the binary is missing.
    pub missing_binary_message: &'static str,
    /// The path segments of the native entry for a platform.
    pub resolve_entry_segments: fn(&str) -> Vec<String>,
    /// The desktop packs the agent's JS bundle (zcode.cjs) into resources/glm and runs it
    /// directly with the app's built-in Electron Node runtime (ELECTRON_RUN_AS_NODE), so no
    /// separate Node binary has to ship in the package. Only the plain JS entry file name lives
    /// here, platform independent (parallel to the native binary path of
    /// `resolve_entry_segments`).
    pub node_bundle_entry_file: &'static str,
}

impl ZCodeAgentRuntimeDescriptor {
    /// The path segments of the Node bundle entry.
    pub fn resolve_node_bundle_segments(&self) -> Vec<String> {
        vec![self.node_bundle_entry_file.to_string()]
    }
}

/// `resolvePlatformBinaryName`: appends `.exe` on Windows.
pub fn resolve_platform_binary_name(binary_name: &str, platform: &str) -> String {
    if platform == "win32" {
        format!("{binary_name}.exe")
    } else {
        binary_name.to_string()
    }
}

fn resolve_entry_segments(platform: &str) -> Vec<String> {
    vec![resolve_platform_binary_name("zcode-agent", platform)]
}

/// The agent runtime descriptor.
pub const ZCODE_AGENT_RUNTIME: ZCodeAgentRuntimeDescriptor = ZCodeAgentRuntimeDescriptor {
    binary_kind: ZCodeAgentBinaryKind::NativeBinary,
    binary_env_var: "GLM_BINARY_PATH",
    bundled_resource_dir: "glm",
    version: "0.13.3",
    spawn_args: &["app-server", "--stdio"],
    native_config_dir: concat!(crate::legacy_data_root_dir_name!(), "/cli"),
    native_config_file_name: "config.json",
    missing_binary_message: "[ZCode Agent] glm binary 未找到，请设置 ZCODE_AGENT_WORKDIR、GLM_BINARY_PATH 或先准备 GLM 运行时资源",
    resolve_entry_segments,
    node_bundle_entry_file: "zcode.cjs",
};

/// `getZCodeAgentRuntime`.
pub fn get_zcode_agent_runtime() -> ZCodeAgentRuntimeDescriptor {
    ZCODE_AGENT_RUNTIME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_resolves_entries() {
        let runtime = get_zcode_agent_runtime();
        assert_eq!(
            (runtime.resolve_entry_segments)("win32"),
            ["zcode-agent.exe"]
        );
        assert_eq!((runtime.resolve_entry_segments)("linux"), ["zcode-agent"]);
        assert_eq!(runtime.resolve_node_bundle_segments(), ["zcode.cjs"]);
        assert_eq!(runtime.spawn_args, ["app-server", "--stdio"]);
    }
}

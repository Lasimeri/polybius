//! Port of `apps/zcode-cli/packages/core/src/environment.ts` (14 lines): facts about the
//! running program.
//!
//! The original reads Node's `process`. The port has no Node runtime, so three fields carry
//! the port's own facts (one to one cannot hold there):
//! - `node` is the version of this crate (`v<CARGO_PKG_VERSION>`), the runtime the program is;
//! - `versions` holds that one entry under `zc-core`;
//! - `sea` is `true`: a Rust program is always one native executable, which is what Node's
//!   `isSea()` reports for a single executable application.
//!
//! `arch` and `platform` use Node's names (`x64`, `arm64`; `linux`, `darwin`, `win32`).

use std::collections::BTreeMap;

pub use zc_shared_types::index::RuntimeInfo;

/// Node's `process.arch` name of a Rust `std::env::consts::ARCH`.
fn node_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        "loongarch64" => "loong64",
        "powerpc64" => "ppc64",
        "powerpc" => "ppc",
        other => other,
    }
}

/// Node's `process.platform` name of a Rust `std::env::consts::OS`.
fn node_platform(os: &str) -> &str {
    match os {
        "windows" => "win32",
        "macos" => "darwin",
        "solaris" | "illumos" => "sunos",
        other => other,
    }
}

/// `getRuntimeInfo`.
pub fn get_runtime_info() -> RuntimeInfo {
    let version = env!("CARGO_PKG_VERSION");
    RuntimeInfo {
        arch: node_arch(std::env::consts::ARCH).to_string(),
        cwd: std::env::current_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        exec_path: std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        node: format!("v{version}"),
        platform: node_platform(std::env::consts::OS).to_string(),
        sea: true,
        versions: BTreeMap::from([("zc-core".to_string(), version.to_string())]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_info_uses_node_names() {
        assert_eq!(node_arch("x86_64"), "x64");
        assert_eq!(node_arch("aarch64"), "arm64");
        assert_eq!(node_platform("windows"), "win32");
        assert_eq!(node_platform("macos"), "darwin");
        assert_eq!(node_platform("linux"), "linux");
        let info = get_runtime_info();
        assert_eq!(info.arch, node_arch(std::env::consts::ARCH));
        assert_eq!(info.platform, node_platform(std::env::consts::OS));
        assert!(info.node.starts_with('v'));
        assert!(info.sea);
        assert!(!info.exec_path.is_empty());
    }
}

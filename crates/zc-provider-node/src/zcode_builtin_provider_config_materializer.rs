//! Port of `packages/provider-node/src/zcode-builtin-provider-config-materializer.ts`: writing
//! the single bundled baseline of the ZCode Built-in configuration into the environment
//! directory.
//!
//! Differences from the TypeScript: `withFileLock` and `atomicWritePrivateTextFile` of
//! `@zcode/shared/node` are `zc_libs::fsx::{with_file_lock, atomic_write_private}` (the same lock
//! protocol); the function blocks and takes a cancel token.

use std::path::Path;

use serde_json::Value;
use zc_libs::fsx::{
    FileLockOptions, atomic_write_private, read_to_string_if_exists, with_file_lock,
};
use zc_rt::CancelToken;

use crate::provider_config_file_codec::ProviderNodeError;
use crate::zcode_builtin_cache_paths::join_path;
use crate::zcode_builtin_release::{decode_zcode_builtin_release, serialize_zcode_builtin_release};

/// What to materialize and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterializeZCodeBuiltinProviderConfigOptions {
    /// The root of the environment's configuration directory.
    pub environment_config_root: String,
    /// The bundled release text.
    pub content: String,
}

/// Releases the single bundled baseline into the environment directory; an upgrade presumes
/// the old processes exit, so no historical hash copies are kept. It is separate from the
/// downloaded configuration and reuses the common lock and atomic write, so concurrent starts
/// never read half a JSON document.
pub fn materialize_zcode_builtin_provider_config(
    options: &MaterializeZCodeBuiltinProviderConfigOptions,
    cancel: &CancelToken,
) -> Result<String, ProviderNodeError> {
    let parsed: Value = serde_json::from_str(&options.content)?;
    let content = format!(
        "{}\n",
        serialize_zcode_builtin_release(&decode_zcode_builtin_release(&parsed)?)?
    );
    let file_path = join_path(&[
        &options.environment_config_root,
        "runtime",
        "provider",
        "bundled",
        "zcode-builtin.json",
    ]);
    let path = Path::new(&file_path);
    with_file_lock(path, cancel, &FileLockOptions::default(), || {
        if read_to_string_if_exists(path)?.as_deref() != Some(content.as_str()) {
            atomic_write_private(path, content.as_bytes(), cancel)?;
        }
        Ok::<(), ProviderNodeError>(())
    })??;
    Ok(file_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> std::path::PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let base = exe
            .parent()
            .expect("the test executable lives in a directory");
        base.join(format!("q3-materializer-{name}-{}", std::process::id()))
    }

    #[test]
    fn the_bundled_release_is_written_once_in_canonical_form() {
        let root = scratch_dir("write");
        let content = r#"{"schemaVersion":1,"revision":3,"config":{"providerConfigRules":{"templateRules":[],"providerRules":[]},"modelConfigRules":{"modelRules":[],"modelApiRules":[],"providerSiteRules":[],"templateModelRules":[],"builtinProviderModelRules":[]}}}"#;
        let options = MaterializeZCodeBuiltinProviderConfigOptions {
            environment_config_root: root.to_string_lossy().into_owned(),
            content: format!(" {content} "),
        };
        let cancel = CancelToken::new();
        let path = materialize_zcode_builtin_provider_config(&options, &cancel)
            .expect("the release materializes");
        assert!(path.ends_with("/runtime/provider/bundled/zcode-builtin.json"));
        let written = std::fs::read_to_string(&path).expect("the file exists");
        assert_eq!(written, format!("{content}\n"));
        assert!(
            materialize_zcode_builtin_provider_config(&options, &cancel).is_ok(),
            "an equal file is left alone"
        );
    }
}

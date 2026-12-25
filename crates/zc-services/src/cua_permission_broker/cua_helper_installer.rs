//! Port of `packages/services/src/cua-permission-broker/cuaHelperInstaller.ts` (53 lines): gives
//! the installer of the Computer Use helper a reader that names an architecture as node does.
//! `lipo` says `x86_64` where node says `x64`; compared as texts, a sound helper for Intel would be
//! refused.
//!
//! Nothing is installed: the installer of zc-cua answers that Computer Use is not available in this
//! build, as the original's does.
//!
//! Differences: the reader and the factory are blocking calls. No type of its own; the options have
//! no Debug, for they hold an environment.
//!
//! Proven by the rows `arch`, `archs` and `installer` of lanes/t26/cua_helper_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured), with doubles for the reader and the
//! factory.

use std::sync::Arc;

use zc_cua::broker_server::{
    CuaHelperInstaller, CuaHelperInstallerOptions, create_cua_helper_installer,
    default_cua_helper_verifier_dependencies,
};
use zc_json::number::is_js_whitespace;

/// Makes the installer from its options.
pub type CuaHelperInstallerFactory<'a> =
    &'a dyn Fn(CuaHelperInstallerOptions) -> Arc<dyn CuaHelperInstaller>;

/// The name node gives an architecture; an unknown one is only trimmed.
pub fn normalize_cua_helper_arch(raw_arch: &str) -> String {
    let trimmed = raw_arch.trim_matches(is_js_whitespace);
    match trimmed.to_lowercase().as_str() {
        "amd64" | "x86_64" | "x64" => "x64".to_owned(),
        "aarch64" | "arm64" => "arm64".to_owned(),
        _ => trimmed.to_owned(),
    }
}

/// Each name once, in the order of its first place, the empty ones left out.
pub fn normalize_cua_helper_archs(archs: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for arch in archs {
        let name = normalize_cua_helper_arch(arch);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub fn canonicalize_cua_helper_installer_options(
    options: CuaHelperInstallerOptions,
) -> CuaHelperInstallerOptions {
    let mut dependencies = options.dependencies.unwrap_or_default();
    let read_executable_archs = dependencies
        .read_executable_archs
        .unwrap_or_else(|| default_cua_helper_verifier_dependencies().read_executable_archs);
    dependencies.read_executable_archs = Some(Arc::new(move |executable_path| {
        read_executable_archs(executable_path).map(|archs| normalize_cua_helper_archs(&archs))
    }));
    CuaHelperInstallerOptions {
        dependencies: Some(dependencies),
        ..options
    }
}

/// `create_installer` is the installer of zc-cua when none is given.
pub fn create_canonical_cua_helper_installer(
    options: CuaHelperInstallerOptions,
    create_installer: Option<CuaHelperInstallerFactory<'_>>,
) -> Arc<dyn CuaHelperInstaller> {
    let options = canonicalize_cua_helper_installer_options(options);
    match create_installer {
        Some(create) => create(options),
        None => create_cua_helper_installer(options),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_cua::broker::{CallError, CuaHelperError};
    use zc_cua::broker_server::{PartialCuaHelperVerifierDependencies, ReadExecutableArchs};
    use zc_rt::CancelToken;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/cua_helper_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    fn texts(value: &Value) -> Vec<String> {
        serde_json::from_value(value.clone()).expect("a list of texts")
    }

    /// An answer or an error as a row writes it.
    fn outcome<T: Into<Value>>(result: Result<T, CallError>) -> Value {
        let error = match result {
            Ok(answer) => return json!({ "answer": answer.into() }),
            Err(error) => error,
        };
        let message = error.to_string();
        match error.downcast_ref::<CuaHelperError>() {
            Some(it) => json!({ "error": {
                "name": "CuaHelperError", "message": message, "code": it.code,
            } }),
            None => json!({ "error": { "name": "Error", "message": message } }),
        }
    }

    struct Installed;

    impl CuaHelperInstaller for Installed {
        fn ensure_installed(&self, _cancel: &CancelToken) -> Result<String, CallError> {
            Ok("/installed".to_owned())
        }

        fn verify_installed(
            &self,
            _app_path: &str,
            _options: Option<&Value>,
            _cancel: &CancelToken,
        ) -> Result<(), CallError> {
            Ok(())
        }
    }

    #[test]
    fn an_architecture_has_the_name_node_gives_it() {
        for row in rows("arch", 17) {
            let raw = row["raw"].as_str().expect("a name");
            assert_eq!(normalize_cua_helper_arch(raw), row["answer"], "{raw:?}");
        }
    }

    #[test]
    fn a_list_names_each_architecture_once() {
        for (at, row) in rows("archs", 6).iter().enumerate() {
            let answer = normalize_cua_helper_archs(&texts(&row["archs"]));
            assert_eq!(answer, texts(&row["answer"]), "row {at}");
        }
    }

    #[test]
    fn the_installer_is_given_the_reader_that_names_them_so() {
        let cancel = CancelToken::new();
        for (at, row) in rows("installer", 5).iter().enumerate() {
            let asked: Arc<Mutex<Vec<String>>> = Arc::default();
            let (seen, archs) = (asked.clone(), row["archs"].clone());
            let reader: ReadExecutableArchs = Arc::new(move |path| {
                seen.lock().expect("the paths").push(path.to_owned());
                if archs == "fails" {
                    return Err("the reader failed".into());
                }
                Ok(texts(&archs))
            });
            let dependencies =
                row.get("archs")
                    .is_some()
                    .then(|| PartialCuaHelperVerifierDependencies {
                        read_executable_archs: Some(reader),
                        verify_code_signature: Some(Arc::new(|_| Ok(()))),
                        verify_team_identifier: None,
                    });
            let options = CuaHelperInstallerOptions {
                env: serde_json::from_value(row["given"]["env"].clone()).ok(),
                logger: None,
                bundled_app_path: Some("/bundled".to_owned()),
                plan: Some(json!({ "step": 1 })),
                dependencies,
            };
            let signature = |options: &CuaHelperInstallerOptions| {
                let dependencies = options.dependencies.as_ref()?;
                dependencies.verify_code_signature.clone()
            };
            let own_signature = signature(&options);
            let given = Mutex::new(None);
            let factory = |options: CuaHelperInstallerOptions| -> Arc<dyn CuaHelperInstaller> {
                *given.lock().expect("the options") = Some(options);
                Arc::new(Installed)
            };
            let installer = create_canonical_cua_helper_installer(options.clone(), Some(&factory));
            assert_eq!(
                outcome(installer.ensure_installed(&cancel)),
                json!({ "answer": row["installed"] })
            );

            let given = given.into_inner().expect("the options").expect("options");
            assert!(given.env == options.env, "row {at}: another environment");
            assert!(given.env.is_some(), "row {at}: no environment");
            let expected = &row["given"];
            assert_eq!(
                given.bundled_app_path.as_deref(),
                expected["bundledAppPath"].as_str()
            );
            assert!(given.plan.as_ref() == expected.get("plan"), "row {at}");
            let kept = match (own_signature, signature(&given)) {
                (Some(own), Some(kept)) => Arc::ptr_eq(&own, &kept),
                (own, kept) => own.is_none() && kept.is_none(),
            };
            assert_eq!(kept, row["keepsSignature"], "row {at}");
            let dependencies = given.dependencies.expect("the dependencies");
            assert!(dependencies.verify_team_identifier.is_none(), "row {at}");
            let read = dependencies.read_executable_archs.expect("the reader");
            assert_eq!(outcome(read("/a")), row["read"], "row {at}");
            assert_eq!(json!(*asked.lock().expect("the paths")), row["asked"]);

            let own = create_canonical_cua_helper_installer(options, None);
            let answer = outcome(own.ensure_installed(&cancel));
            assert_eq!(answer, row["unasked"], "row {at}");
        }
    }
}

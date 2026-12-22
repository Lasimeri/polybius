//! Port of `apps/zcode-cli/packages/cli/src/env.ts` (141 lines): the runtime environment of a
//! CLI process and the `.env` file nearest to the working directory.
//!
//! Differences from the TypeScript:
//! - `argv` is always passed in (the original defaults to `process.argv`), as is the home
//!   directory of the beta storage default (`os.homedir()`).
//! - The `dotenv` package's `config({ override: false, quiet: true })` is carried here for the one
//!   call: its parser ([`parse_dotenv`], the package's own pattern) and its `populate` without
//!   override. Its debug and tip output (`DOTENV_CONFIG_DEBUG`, `DOTENV_CONFIG_QUIET`) is not
//!   ported.
//! - The storage directory of the beta channel is named after this program's data root.

use std::path::Path;
use std::sync::OnceLock;

use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::env_names::{read_external_env_var, write_external_env_var};
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_RUNTIME_ENV_KEY, ZCodeRuntimeEnv, build_zcode_tool_env_passthrough_env,
    normalize_zcode_runtime_env, sanitize_zcode_runtime_env, sanitize_zcode_runtime_env_in_place,
};

use crate::cwd::resolve_path;

/// `CliEnv`.
pub type CliEnv = EnvRecord;

/// `DotenvLoadResult`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DotenvLoadResult {
    /// `error`: why the file could not be read.
    pub error: Option<String>,
    /// `keys`: the names in the file, in its order.
    pub keys: Vec<String>,
    /// `loaded`.
    pub loaded: bool,
    /// `path`.
    pub path: Option<String>,
}

/// `prepareCliRuntimeEnv(env, argv)`: a sanitized copy of `env` with the tool passthrough
/// variable and the runtime defaults.
pub fn prepare_cli_runtime_env(env: &CliEnv, argv: &[String], home: &str) -> CliEnv {
    let mut prepared = sanitize_zcode_runtime_env(env);
    prepared.extend(build_zcode_tool_env_passthrough_env(env));
    apply_cli_runtime_env_defaults(&mut prepared, argv, home);
    prepared
}

/// `applyCliRuntimeEnvSanitization(env, argv)`: the same in place.
pub fn apply_cli_runtime_env_sanitization(env: &mut CliEnv, argv: &[String], home: &str) {
    let tool_env_passthrough = build_zcode_tool_env_passthrough_env(env);
    sanitize_zcode_runtime_env_in_place(env);
    env.extend(tool_env_passthrough);
    apply_cli_runtime_env_defaults(env, argv, home);
}

/// `findDotenv(startDir)`: the nearest `.env` FILE from `start_dir` upwards. A user may keep a
/// directory of that name (`~/.env/modelscope`), so a directory is passed over.
pub fn find_dotenv(start_dir: &str) -> Option<String> {
    let mut current = resolve_path("/", start_dir);
    loop {
        let candidate = resolve_path(&current, ".env");
        if Path::new(&candidate).is_file() {
            return Some(candidate);
        }
        if current == "/" {
            return None;
        }
        current = resolve_path(&current, "..");
    }
}

/// `loadCliDotenv({ cwd, env })`: adds the variables of the nearest `.env` file that `env` does
/// not have. Loading at the CLI boundary keeps secrets runtime-scoped and lets users rotate the
/// file without rebuilding.
pub fn load_cli_dotenv(cwd: &str, env: &mut CliEnv) -> DotenvLoadResult {
    let Some(path) = find_dotenv(cwd) else {
        return DotenvLoadResult::default();
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return DotenvLoadResult {
                error: Some(error.to_string()),
                path: Some(path),
                ..DotenvLoadResult::default()
            };
        }
    };
    let parsed = parse_dotenv(&String::from_utf8_lossy(&bytes));
    let keys = parsed.iter().map(|(key, _)| key.clone()).collect();
    for (key, value) in parsed {
        env.entry(key).or_insert(value);
    }
    DotenvLoadResult {
        error: None,
        keys,
        loaded: true,
        path: Some(path),
    }
}

fn dotenv_line_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(
            r#"(?:^|^)\s*(?:export\s+)?([\w.-]+)(?:\s*=\s*?|:\s+?)(\s*'(?:\\'|[^'])*'|\s*"(?:\\"|[^"])*"|\s*`(?:\\`|[^`])*`|[^#\r\n]+)?\s*(?:#.*)?(?:$|$)"#,
            "mg",
        )
        .expect("the dotenv line pattern is a valid expression")
    })
}

/// `parse(src)` of the `dotenv` package: the assignments in file order; a repeated name keeps
/// its first place and its last value.
pub fn parse_dotenv(source: &str) -> Vec<(String, String)> {
    let lines = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut parsed: Vec<(String, String)> = Vec::new();
    for captures in dotenv_line_pattern().captures_iter(&lines) {
        let Some(key) = captures.get(1) else {
            continue;
        };
        let raw = captures
            .get(2)
            .map_or("", |value| value.as_str())
            .trim_matches(is_js_whitespace);
        let mut value = strip_surrounding_quotes(raw).to_string();
        if raw.starts_with('"') {
            value = value.replace("\\n", "\n").replace("\\r", "\r");
        }
        match parsed.iter_mut().find(|(name, _)| name == key.as_str()) {
            Some(slot) => slot.1 = value,
            None => parsed.push((key.as_str().to_string(), value)),
        }
    }
    parsed
}

/// `value.replace(/^(['"`])([\s\S]*)\1$/mg, "$2")` for a trimmed value of the line pattern.
fn strip_surrounding_quotes(value: &str) -> &str {
    ['\'', '"', '`']
        .iter()
        .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
        .unwrap_or(value)
}

/// `shouldLoadCliDotenvForProtocolServer(env)`.
pub fn should_load_cli_dotenv_for_protocol_server(env: &CliEnv, argv: &[String]) -> bool {
    resolve_cli_runtime_env(env, argv) == ZCodeRuntimeEnv::Development
}

fn apply_cli_runtime_env_defaults(env: &mut CliEnv, argv: &[String], home: &str) {
    let runtime_env = match resolve_cli_runtime_env(env, argv) {
        ZCodeRuntimeEnv::Development => "development",
        ZCodeRuntimeEnv::Production => "production",
        ZCodeRuntimeEnv::Test => "test",
    };
    env.insert(ZCODE_RUNTIME_ENV_KEY.to_string(), runtime_env.to_string());
    apply_beta_storage_default(env, argv, home);
}

/// `resolveCliRuntimeEnv(env, argv)`: NODE_ENV is not read. A source entry still means local
/// development, but that comes from the entry path (`argv[1]`), not from the user's shell.
fn resolve_cli_runtime_env(env: &CliEnv, argv: &[String]) -> ZCodeRuntimeEnv {
    if let Some(explicit) =
        normalize_zcode_runtime_env(env.get(ZCODE_RUNTIME_ENV_KEY).map(String::as_str))
    {
        return explicit;
    }
    let entrypoint = argv
        .get(1)
        .map(|entry| entry.replace('\\', "/"))
        .unwrap_or_default();
    if entrypoint.ends_with(".ts") && entrypoint.contains("packages/cli/src") {
        ZCodeRuntimeEnv::Development
    } else {
        ZCodeRuntimeEnv::Production
    }
}

fn beta_command_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"(^|[/\\])zcode-beta(?:$|\.)", "u")
            .expect("the beta command pattern is a valid expression")
    })
}

fn apply_beta_storage_default(env: &mut CliEnv, argv: &[String], home: &str) {
    if read_external_env_var(env, "ZCODE_STORAGE_DIR").is_some() {
        return;
    }
    let is = |name: &str, value: &str| env.get(name).is_some_and(|found| found == value);
    let explicit_beta = is("ZCODE_BETA", "1") || is("ZCODE_ENV", "beta");
    let invoked_as_beta = argv.iter().any(|arg| beta_command_pattern().is_match(arg));
    if !explicit_beta && !invoked_as_beta {
        return;
    }
    let directory = resolve_path(home, &format!("{ZCODE_DATA_ROOT_DIR_NAME}-beta"));
    // Both the new and the old name are written, for a mix of old and new programs.
    write_external_env_var(env, "ZCODE_STORAGE_DIR", Some(&directory));
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../lanes/t23/leaves_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a recorded row"))
            .filter(|row| row[0] == kind)
            .collect()
    }

    fn scratch(name: &str) -> String {
        let dir = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t23-env-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir.display().to_string()
    }

    /// Every `dotenv` row of lanes/t23/leaves_probe.out.
    #[test]
    fn dotenv_files_load_as_recorded() {
        let rows = rows("dotenv");
        assert_eq!(rows.len(), 16);
        for (index, row) in rows.iter().enumerate() {
            let base = scratch(&format!("dotenv-{index}"));
            let text = row[1][0].as_str().expect("the file text");
            std::fs::write(format!("{base}/.env"), text).expect("the .env file");
            let mut env: CliEnv = serde_json::from_value(row[1][1].clone()).expect("env");
            let result = load_cli_dotenv(&base, &mut env);
            assert_eq!(result.error, None);
            let answer = json!({
                "result": {
                    "keys": result.keys,
                    "loaded": result.loaded,
                    "path": result.path.map(|path| path.replace(&base, "<base>")),
                },
                "env": env,
            });
            assert_eq!(answer, row[2], "row {row}");
        }
    }

    /// Every `find-dotenv` row: a directory named `.env` is passed over.
    #[test]
    fn the_nearest_dotenv_file_is_found_as_recorded() {
        let base = scratch("find");
        std::fs::create_dir_all(format!("{base}/find/a/.env")).expect("a .env directory");
        std::fs::create_dir_all(format!("{base}/find/a/b")).expect("a directory");
        std::fs::write(format!("{base}/find/.env"), "X=1\n").expect("the .env file");
        let rows = rows("find-dotenv");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let start = row[1].as_str().expect("a start");
            let found =
                find_dotenv(&format!("{base}/{start}")).map(|path| path.replace(&base, "<base>"));
            assert_eq!(json!(found), row[2], "row {row}");
        }
    }

    /// Every `runtime-env` row; the passthrough variable's text is compared as JSON.
    #[test]
    fn the_runtime_environment_is_prepared_as_recorded() {
        const PASSTHROUGH: &str = "ZCODE_TOOL_ENV_PASSTHROUGH_JSON";
        let normalized = |mut env: Value| {
            if let Some(text) = env[PASSTHROUGH].as_str() {
                env[PASSTHROUGH] = serde_json::from_str(text).expect("passthrough JSON");
            }
            env
        };
        let rows = rows("runtime-env");
        assert_eq!(rows.len(), 7);
        for row in rows {
            let env: CliEnv = serde_json::from_value(row[1][0].clone()).expect("env");
            let argv: Vec<String> = serde_json::from_value(row[1][1].clone()).expect("argv");
            let prepared = prepare_cli_runtime_env(&env, &argv, "/home/u");
            let mut in_place = env.clone();
            apply_cli_runtime_env_sanitization(&mut in_place, &argv, "/home/u");
            assert_eq!(in_place, prepared, "row {row}");
            let mut answer = json!(prepared);
            if answer[PASSTHROUGH].is_null() {
                answer
                    .as_object_mut()
                    .expect("an object")
                    .remove(PASSTHROUGH);
            }
            assert_eq!(normalized(answer), normalized(row[2].clone()), "row {row}");
        }
    }
}

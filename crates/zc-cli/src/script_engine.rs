//! The engine of the script workflows and the environment of its child. Not a port of a file of the
//! original: the original starts the program that runs itself, and this program is no engine.
//!
//! THE COORDINATOR'S RULING ON THE OWNER'S ORDER OF 2026-12-29, which the owner may overturn:
//! - The engine is bun, the original's own: the child's text and its switches are bun's.
//! - It is found once, from the environment list that the command line holds; nothing here asks the
//!   process. `POLYBIUS_BUN` decides alone where it is set and not empty: the absolute path of an
//!   executable file, or an error; `PATH` is then not searched. The two prefixes of the original name
//!   no engine, because the original has no such setting.
//! - Else the ABSOLUTE entries of `PATH` in their order, the first `bun` that is a regular file with
//!   an execute bit, asked through a link. An empty or a relative entry is passed over: it would
//!   name a file of the workspace.
//! - THE LIST IS THE PROCESS'S, NEVER THE ONE THAT HOLDS THE `.env` FILE OF THE WORKSPACE: the caller
//!   sees to that, because a repository must not name the program that this program starts.
//! - No program is started to find it, no version is asked, nothing is written.
//! - Not found is no failure of the start: the starter and the evaluator are made in every case and
//!   answer with the finder's text when they are asked.
//!
//! A RECORDED DEVIATION: the original's child inherits the host's whole environment. This one gets
//! the names of [`SCRIPT_CHILD_ENV_NAMES`] where they are set and nothing else: no key, no token and
//! no proxy reaches a script that a model wrote. Its model calls go through the host.
//!
//! No type here has a debug text: the parts hold an environment, the error a path. The error's text
//! is the answer to the user; it shows the path escaped to ASCII and cut.
//!
//! READ, NOT TESTED: that the parts of an engine that was found start it. No test starts a program.

use std::fmt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use zc_bootstrap::app::script_workflow_meta::{ChildMetaEvaluator, MetaEvaluator};
use zc_bootstrap::app::script_workflow_process::{
    ChildScriptWorkflowStarter, ScriptWorkflowChildStarter, StartedScriptWorkflowChild,
};
use zc_rt::child::ChildOutput;
use zc_rt::{CancelToken, Clock, RtError, RtResult};
use zc_shared::runtime_env::EnvRecord;

/// The variable that names the engine.
pub const SCRIPT_ENGINE_VARIABLE: &str = "POLYBIUS_BUN";

/// What the child of a script workflow gets of the host's environment, in this order.
pub const SCRIPT_CHILD_ENV_NAMES: [&str; 14] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "TZ",
    "TMPDIR",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "BUN_INSTALL",
];

/// The longest path that an error shows, in letters of its escaped form.
const SHOWN_PATH: usize = 256;

/// Why there is no engine.
pub enum ScriptEngineError {
    /// The variable holds a path that is not absolute.
    NamedNotAbsolute(String),
    /// The variable names nothing, a directory, or a file without an execute bit.
    NamedNotExecutable(String),
    /// The variable is not set and no absolute entry of `PATH` holds one.
    NotFound,
}

impl fmt::Display for ScriptEngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptEngineError::NamedNotAbsolute(path) => write!(
                f,
                "{SCRIPT_ENGINE_VARIABLE} must be the absolute path of a bun executable, but it is \"{}\".",
                shown(path)
            ),
            ScriptEngineError::NamedNotExecutable(path) => write!(
                f,
                "{SCRIPT_ENGINE_VARIABLE} names no executable file: \"{}\".",
                shown(path)
            ),
            ScriptEngineError::NotFound => write!(
                f,
                "No bun was found in the absolute entries of PATH. Script workflows need it: install bun, or set {SCRIPT_ENGINE_VARIABLE} to the absolute path of its executable."
            ),
        }
    }
}

/// `path` in ASCII, cut between two escapes.
fn shown(path: &str) -> String {
    let mut text = String::new();
    for letter in path.chars() {
        let escaped = letter.escape_default();
        if text.len() + escaped.len() > SHOWN_PATH {
            text.push_str("...");
            break;
        }
        text.extend(escaped);
    }
    text
}

/// Asks the file behind a link too.
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

/// The absolute path of the engine, by the ruling in the header.
pub fn find_script_engine(env: &EnvRecord) -> Result<String, ScriptEngineError> {
    let set = |name: &str| env.get(name).filter(|value| !value.is_empty());
    if let Some(named) = set(SCRIPT_ENGINE_VARIABLE) {
        let path = Path::new(named);
        return if !path.is_absolute() {
            Err(ScriptEngineError::NamedNotAbsolute(named.clone()))
        } else if !is_executable_file(path) {
            Err(ScriptEngineError::NamedNotExecutable(named.clone()))
        } else {
            Ok(named.clone())
        };
    }
    set("PATH")
        .into_iter()
        .flat_map(|entries| entries.split(':'))
        .map(Path::new)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join("bun"))
        .find(|path| is_executable_file(path))
        .map(|path| path.display().to_string())
        .ok_or(ScriptEngineError::NotFound)
}

/// The whole environment of the child: the names of [`SCRIPT_CHILD_ENV_NAMES`] that are set.
pub fn script_child_env(env: &EnvRecord) -> Vec<(String, String)> {
    SCRIPT_CHILD_ENV_NAMES
        .iter()
        .filter_map(|name| Some((name.to_string(), env.get(*name)?.clone())))
        .collect()
}

/// What the host of the app takes for its script workflows.
pub struct ScriptEngineParts {
    pub child_starter: Arc<dyn ScriptWorkflowChildStarter>,
    pub meta_evaluator: Arc<dyn MetaEvaluator>,
}

/// Both parts over the one engine and the one list. The clock measures the evaluator's limit.
pub fn script_engine_parts(env: &EnvRecord, clock: Arc<dyn Clock>) -> ScriptEngineParts {
    match find_script_engine(env) {
        Ok(program) => {
            let child_env = script_child_env(env);
            ScriptEngineParts {
                child_starter: Arc::new(ChildScriptWorkflowStarter::new(
                    program.as_str(),
                    child_env.clone(),
                )),
                meta_evaluator: Arc::new(ChildMetaEvaluator::new(program, child_env, clock)),
            }
        }
        Err(error) => {
            let none = Arc::new(NoEngine(error.to_string()));
            ScriptEngineParts {
                child_starter: none.clone(),
                meta_evaluator: none,
            }
        }
    }
}

/// Stands where no engine was found, with the finder's text.
struct NoEngine(String);

impl ScriptWorkflowChildStarter for NoEngine {
    fn start(&self, _: &str) -> RtResult<StartedScriptWorkflowChild> {
        Err(RtError::Other(self.0.clone()))
    }
}

impl MetaEvaluator for NoEngine {
    fn evaluate(&self, _: Vec<u8>, cancel: &CancelToken) -> RtResult<ChildOutput> {
        cancel.check()?;
        Err(RtError::Other(self.0.clone()))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    use zc_rt::{CancelReason, SystemClock};

    use super::*;

    const NOTHING_FOUND: &str = "No bun was found in the absolute entries of PATH. Script workflows need it: install bun, or set POLYBIUS_BUN to the absolute path of its executable.";

    fn env(pairs: &[(&str, &str)]) -> EnvRecord {
        let owned = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
        pairs.iter().map(owned).collect()
    }

    /// The names of the cases that are wrong; never a value.
    fn wrong(checks: &[(&'static str, bool)]) -> Vec<&'static str> {
        let wrong = checks.iter().filter(|(_, right)| !right);
        wrong.map(|(name, _)| *name).collect()
    }

    /// A file of the test. NO TEST STARTS IT.
    fn file(path: &Path, mode: u32) {
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("its directory");
        std::fs::write(path, "never started\n").expect("the file");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("its mode");
    }

    /// `path`, which is absolute, as seen from the working directory of the tests.
    fn relative(path: &Path) -> PathBuf {
        let cwd = std::env::current_dir().expect("the working directory");
        let up: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
        up.join(path.strip_prefix("/").expect("an absolute path"))
    }

    #[test]
    fn the_engine_is_found_by_the_variable_alone_or_by_the_absolute_entries() {
        let program = std::env::current_exe().expect("the test executable");
        let root = program
            .parent()
            .expect("its directory")
            .join("t23-script-engine");
        let _ = std::fs::remove_dir_all(&root);
        file(&root.join("good/bun"), 0o755);
        file(&root.join("second/bun"), 0o755);
        file(&root.join("plain/bun"), 0o644);
        std::fs::create_dir_all(root.join("folder/bun")).expect("a directory named bun");
        std::fs::create_dir_all(root.join("linked")).expect("the directory of the link");
        symlink(root.join("good/bun"), root.join("linked/bun")).expect("the link");

        let near = relative(&root.join("good"));
        assert!(
            near.is_relative() && near.join("bun").is_file(),
            "a real case"
        );
        let near = near.display().to_string();
        let at = |rest: &str| root.join(rest).display().to_string();
        let good = at("good/bun");
        let missing = at("nothing/bun");
        let not_absolute = |path: &str| {
            format!(
                "POLYBIUS_BUN must be the absolute path of a bun executable, but it is \"{path}\"."
            )
        };
        let no_file = |path: &str| format!("POLYBIUS_BUN names no executable file: \"{path}\".");
        let entries = |list: &[&str]| list.join(":");

        let second = at("second");
        let named = |value: &str| env(&[("POLYBIUS_BUN", value), ("PATH", second.as_str())]);
        let path = |value: String| env(&[("PATH", value.as_str())]);
        let cases: Vec<(&'static str, EnvRecord, String)> = vec![
            ("named, absolute", named(&good), good.clone()),
            ("named, a link", named(&at("linked/bun")), at("linked/bun")),
            (
                "named, relative",
                named(&format!("{near}/bun")),
                not_absolute(&format!("{near}/bun")),
            ),
            ("named, missing", named(&missing), no_file(&missing)),
            (
                "named, a directory",
                named(&at("folder/bun")),
                no_file(&at("folder/bun")),
            ),
            (
                "named, no execute bit",
                named(&at("plain/bun")),
                no_file(&at("plain/bun")),
            ),
            ("named, empty", named(""), at("second/bun")),
            (
                "the first entry wins",
                path(entries(&[&at("good"), &second])),
                good.clone(),
            ),
            (
                "an empty entry",
                path(entries(&["", &at("good"), ""])),
                good.clone(),
            ),
            (
                "a relative entry that holds one",
                path(entries(&[&near, &second])),
                at("second/bun"),
            ),
            (
                "a relative entry alone",
                path(near.clone()),
                NOTHING_FOUND.to_string(),
            ),
            (
                "a directory named bun",
                path(entries(&[&at("folder"), &at("good")])),
                good.clone(),
            ),
            (
                "no execute bit in front",
                path(entries(&[&at("plain"), &at("good")])),
                good.clone(),
            ),
            ("a link", path(at("linked")), at("linked/bun")),
            (
                "nothing found",
                path(entries(&[&at("nothing"), &at("folder"), &at("plain")])),
                NOTHING_FOUND.to_string(),
            ),
            ("no PATH", env(&[]), NOTHING_FOUND.to_string()),
        ];
        let checks: Vec<(&'static str, bool)> = cases
            .iter()
            .map(|(name, env, expected)| {
                let told = find_script_engine(env).unwrap_or_else(|error| error.to_string());
                (*name, told == *expected)
            })
            .collect();
        std::fs::remove_dir_all(&root).expect("the test's own directory");
        let wrong = wrong(&checks);
        assert!(
            wrong.is_empty(),
            "{} of {}: {wrong:?}",
            wrong.len(),
            checks.len()
        );
    }

    #[test]
    fn an_error_shows_its_path_in_ascii_and_cut_between_two_escapes() {
        let shown = |path: String| ScriptEngineError::NamedNotExecutable(path).to_string();
        let text = |path: &str| format!("POLYBIUS_BUN names no executable file: \"{path}\".");
        let x = |count: usize| "x".repeat(count);
        let checks = [
            (
                "escaped",
                shown("/a\n\u{e9}\"".to_string()) == text("/a\\n\\u{e9}\\\""),
            ),
            ("256 stay whole", shown(x(256)) == text(&x(256))),
            (
                "257 are cut",
                shown(x(257)) == text(&format!("{}...", x(256))),
            ),
            (
                "no escape is cut",
                shown(format!("{}\n", x(255))) == text(&format!("{}...", x(255))),
            ),
        ];
        let wrong = wrong(&checks);
        assert!(wrong.is_empty(), "{} of 4: {wrong:?}", wrong.len());
    }

    #[test]
    fn the_child_gets_fourteen_names_and_no_key_no_token_and_no_proxy() {
        let fourteen = [
            "PATH",
            "HOME",
            "USER",
            "LOGNAME",
            "LANG",
            "LC_ALL",
            "LC_CTYPE",
            "LC_MESSAGES",
            "TZ",
            "TMPDIR",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "BUN_INSTALL",
        ];
        let held_back = [
            "INVENTED_API_KEY",
            "INVENTED_TOKEN",
            "HTTPS_PROXY",
            "http_proxy",
            "POLYBIUS_BUN",
        ];
        let pair = |name: &&str| (name.to_string(), format!("the value of {name}"));
        let host: EnvRecord = fourteen.iter().chain(&held_back).map(pair).collect();
        let given = script_child_env(&host);
        let few = env(&[("TZ", ""), ("INVENTED_TOKEN", "t"), ("HOME", "/h")]);
        let few = script_child_env(&few);
        let passes = |name: &str| given.iter().any(|(given, _)| given == name);
        let checks = [
            (
                "the fourteen in their order",
                given == fourteen.iter().map(pair).collect::<Vec<_>>(),
            ),
            ("no key", !passes("INVENTED_API_KEY")),
            ("no token", !passes("INVENTED_TOKEN")),
            ("no proxy", !passes("HTTPS_PROXY") && !passes("http_proxy")),
            ("not the engine's variable", !passes("POLYBIUS_BUN")),
            (
                "only what is set, an empty one too",
                few == [("HOME", "/h"), ("TZ", "")]
                    .map(|(name, value)| (name.to_string(), value.to_string())),
            ),
        ];
        let wrong = wrong(&checks);
        assert!(wrong.is_empty(), "{} of 6: {wrong:?}", wrong.len());
    }

    /// The engine is not there, so nothing can be started by these calls.
    #[test]
    fn without_an_engine_the_parts_are_made_and_answer_when_they_are_asked() {
        let told = |error: Option<RtError>, expected: &str| matches!(error, Some(RtError::Other(text)) if text == expected);
        let named =
            "POLYBIUS_BUN must be the absolute path of a bun executable, but it is \"bun\".";
        let parts = |env: &EnvRecord| script_engine_parts(env, Arc::new(SystemClock::new()));
        let none = parts(&env(&[]));
        let wrong_name = parts(&env(&[("POLYBIUS_BUN", "bun")]));
        let open = CancelToken::new();
        let cancelled = CancelToken::new();
        cancelled.cancel(CancelReason::User);
        let evaluate = |parts: &ScriptEngineParts, token: &CancelToken| {
            parts.meta_evaluator.evaluate(Vec::new(), token).err()
        };
        let checks = [
            (
                "the starter",
                told(none.child_starter.start("/").err(), NOTHING_FOUND),
            ),
            ("the evaluator", told(evaluate(&none, &open), NOTHING_FOUND)),
            (
                "the starter, a wrong name",
                told(wrong_name.child_starter.start("/").err(), named),
            ),
            (
                "the evaluator, a wrong name",
                told(evaluate(&wrong_name, &open), named),
            ),
            (
                "the evaluator, cancelled",
                matches!(
                    evaluate(&none, &cancelled),
                    Some(RtError::Cancelled(CancelReason::User))
                ),
            ),
        ];
        let wrong = wrong(&checks);
        assert!(wrong.is_empty(), "{} of 5: {wrong:?}", wrong.len());
    }
}

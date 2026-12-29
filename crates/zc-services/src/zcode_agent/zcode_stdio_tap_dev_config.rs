//! Port of `packages/services/src/zcode-agent/zcodeStdioTapDevConfig.ts` (69 lines): the switch of
//! the development tap on the agent's stdio.
//!
//! WHAT THE TAP RECORDS: THE RAW FRAMES OF THE AGENT'S PROTOCOL, AND WITH THEM A WHOLE CONVERSATION.
//! WHERE: FILES UNDER `dev/stdio-traffic` IN THE APP'S DIRECTORY. THIS FILE HOLDS THE SWITCH AND
//! NAMES THAT PLACE; IT WRITES NO FRAME.
//!
//! The recording would begin in zcodeAgentProcessManager.ts, lines 505 to 541, which reads the switch
//! and starts the agent behind the script `scripts/dev/zcode-stdio-tap.mjs`. That file is not ported,
//! so nothing of the port records. The desktop's menu, its commands and its export of logs also name
//! the switch and have no port.
//!
//! THE SWITCH IS OFF where its file is missing, cannot be read, is no JSON, is no object, or holds
//! anything but `true` as `enabled`; and off in every build that is not a development one, whatever
//! the file holds. There a set still writes the file, with `enabled: false`, as the original's does.
//!
//! RECORDED DEVIATION: the file is replaced through `atomic_write_text` of fs/atomic_file_utils.rs,
//! under that file's lock and no other. When a write is cut, the old file or the new one stands
//! whole; the original writes in place and can leave a part of a file, which reads as off.
//!
//! Other differences: the app's directory, the environment and the clock are handed in. A set takes a
//! token and can answer that it was cancelled. A read takes none: it reads one small file. What
//! `js_json_parse` refuses and the original's parser takes (more than 1,000 levels) reads as off.
//!
//! The file has no type of its own. Its state (`zc_shared::platform`) holds two flags and two paths.
//!
//! Proven by the 68 rows behind `meta` of lanes/t26/stdio_tap_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured), taken over doubles of the file system.

use std::fs;

use serde_json::{Value, json};
use zc_json::date::to_iso;
use zc_json::js_parse::js_json_parse;
use zc_json::stringify::to_string_pretty;
use zc_libs::posix_path::join;
use zc_rt::{CancelToken, Clock};
use zc_shared::platform::ZCodeStdioTapDevState;
use zc_shared::runtime_env::EnvRecord;

use crate::fs::atomic_file_utils::{AtomicFileError, AtomicWriteTextOptions, atomic_write_text};
use crate::runtime_tools::node_env::is_effective_development_node_env;

/// Whether the switch is offered at all: in a development build alone.
pub fn is_zcode_stdio_tap_dev_visible(env: &EnvRecord) -> bool {
    is_effective_development_node_env(env)
}

/// The directory of the development files.
pub fn get_zcode_stdio_tap_dev_dir(app_config_dir: &str) -> String {
    join(&[app_config_dir, "dev"])
}

/// The directory the tap's recordings would go to.
pub fn get_zcode_stdio_tap_dev_log_dir(app_config_dir: &str) -> String {
    join(&[
        &get_zcode_stdio_tap_dev_dir(app_config_dir),
        "stdio-traffic",
    ])
}

/// The file of the switch.
pub fn get_zcode_stdio_tap_dev_state_path(app_config_dir: &str) -> String {
    join(&[
        &get_zcode_stdio_tap_dev_dir(app_config_dir),
        "zcode-stdio-tap.json",
    ])
}

/// `readStateFile`: whether the file at `path` turns the switch on.
fn file_turns_on(path: &str) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    match js_json_parse(&String::from_utf8_lossy(&bytes)) {
        Ok(Value::Object(file)) => file.get("enabled") == Some(&Value::Bool(true)),
        _ => false,
    }
}

/// The state of the switch.
pub fn read_zcode_stdio_tap_dev_state(
    app_config_dir: &str,
    env: &EnvRecord,
) -> ZCodeStdioTapDevState {
    let visible = is_zcode_stdio_tap_dev_visible(env);
    let state_path = get_zcode_stdio_tap_dev_state_path(app_config_dir);
    ZCodeStdioTapDevState {
        enabled: visible && file_turns_on(&state_path),
        visible,
        log_dir: get_zcode_stdio_tap_dev_log_dir(app_config_dir),
        state_path,
    }
}

/// Turns the switch and answers the state that stands afterwards.
pub fn set_zcode_stdio_tap_dev_enabled(
    enabled: bool,
    app_config_dir: &str,
    env: &EnvRecord,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<ZCodeStdioTapDevState, AtomicFileError> {
    let switch = json!({
        // The tap writes every frame of a conversation: only an explicit switch of a development
        // build may turn it on, so that no frame ever reaches the files of a shipped build.
        "enabled": is_zcode_stdio_tap_dev_visible(env) && enabled,
        "updatedAt": to_iso(clock.wall_ms()),
    });
    atomic_write_text(
        &get_zcode_stdio_tap_dev_state_path(app_config_dir),
        &format!("{}\n", to_string_pretty(&switch, 2)),
        AtomicWriteTextOptions::default(),
        clock,
        cancel,
    )?;
    Ok(read_zcode_stdio_tap_dev_state(app_config_dir, env))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::{Value, json};
    use zc_rt::{CancelReason, FakeClock};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/stdio_tap_probe.out");
    /// The time of the record: 2026-01-01T00:00:00.123Z.
    const NOW_MS: i64 = 1_767_225_600_123;

    /// An app's directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("stdio-tap-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        fn app(&self) -> &str {
            self.0.to_str().expect("a path that is a text")
        }

        fn state_file(&self) -> PathBuf {
            self.0.join("dev/zcode-stdio-tap.json")
        }

        /// Puts these bytes in the place of the state file.
        fn put(&self, content: &[u8]) {
            fs::create_dir_all(self.0.join("dev")).expect("made");
            fs::write(self.state_file(), content).expect("written");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect()
    }

    /// The variables of an environment of the record.
    fn env_of(name: &Value) -> EnvRecord {
        let row = rows("visible")
            .into_iter()
            .find(|row| row["env"] == *name)
            .expect("an environment of the record");
        serde_json::from_value(row["variables"].clone()).expect("texts")
    }

    /// A state as the record writes it, whose app's directory is `/app`.
    fn recorded(state: &ZCodeStdioTapDevState, app: &str) -> Value {
        let masked = |path: &str| path.replacen(app, "/app", 1);
        json!({
            "enabled": state.enabled,
            "visible": state.visible,
            "logDir": masked(&state.log_dir),
            "statePath": masked(&state.state_path),
        })
    }

    fn bytes_of(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("two digits"))
            .collect()
    }

    #[test]
    fn only_a_development_build_offers_the_switch() {
        let rows = rows("visible");
        assert_eq!(rows.len(), 5);
        let failed: Vec<&Value> = rows
            .iter()
            .filter(|row| row["answer"] != is_zcode_stdio_tap_dev_visible(&env_of(&row["env"])))
            .map(|row| &row["env"])
            .collect();
        assert!(failed.is_empty(), "environments {failed:?}");
    }

    #[test]
    fn the_places_lie_under_the_app_directory() {
        let answer = json!([{
            "kind": "paths",
            "dir": get_zcode_stdio_tap_dev_dir("/app"),
            "logDir": get_zcode_stdio_tap_dev_log_dir("/app"),
            "statePath": get_zcode_stdio_tap_dev_state_path("/app"),
        }]);
        assert_eq!(json!(rows("paths")), answer);
    }

    #[test]
    fn a_file_turns_the_switch_on_as_in_the_original_and_never_else() {
        let rows = rows("read");
        assert_eq!(rows.len(), 50);
        let mut failed = Vec::new();
        for row in &rows {
            let name = row["case"].as_str().expect("a name");
            let scratch = Scratch::new(&format!("read-{name}"));
            match (row["hex"].as_str(), name) {
                (Some(hex), _) => scratch.put(&bytes_of(hex)),
                (None, "unreadable") => {
                    fs::create_dir_all(scratch.state_file()).expect("a directory in its place");
                }
                (None, _) => {}
            }
            let state = read_zcode_stdio_tap_dev_state(scratch.app(), &env_of(&row["env"]));
            if recorded(&state, scratch.app()) != row["answer"] {
                failed.push((&row["env"], name));
            }
        }
        assert!(failed.is_empty(), "cases {failed:?}");
    }

    #[test]
    fn a_set_writes_the_original_text_and_answers_what_stands() {
        let rows = rows("set");
        assert_eq!(rows.len(), 10);
        let clock = FakeClock::new(NOW_MS);
        let mut failed = Vec::new();
        for (at, row) in rows.iter().enumerate() {
            let scratch = Scratch::new(&format!("set-{at}"));
            let state = set_zcode_stdio_tap_dev_enabled(
                row["enabled"] == true,
                scratch.app(),
                &env_of(&row["env"]),
                &clock,
                &CancelToken::new(),
            );
            let answered = state.is_ok_and(|it| recorded(&it, scratch.app()) == row["answer"]);
            let written = fs::read_to_string(scratch.state_file()).ok();
            let left = fs::read_dir(scratch.0.join("dev")).map_or(0, Iterator::count);
            if !answered || written.as_deref() != row["calls"][1][2].as_str() || left != 1 {
                failed.push((&row["env"], &row["enabled"]));
            }
        }
        assert!(failed.is_empty(), "cases {failed:?}");
    }

    #[test]
    fn a_set_that_fails_is_an_error_and_leaves_the_file_as_it_was() {
        assert_eq!(rows("set-fails").len(), 2);
        let env = env_of(&json!("development"));
        let clock = FakeClock::new(NOW_MS);
        let old = br#"{"enabled":true}"#;

        let blocked = Scratch::new("blocked");
        fs::write(blocked.0.join("dev"), old).expect("a file in the directory's place");
        let set = set_zcode_stdio_tap_dev_enabled(
            false,
            blocked.app(),
            &env,
            &clock,
            &CancelToken::new(),
        );
        assert!(set.is_err(), "a directory that cannot be made");
        assert!(
            fs::read(blocked.0.join("dev")).is_ok_and(|it| it == old),
            "what stood in the directory's place"
        );

        let stopped = Scratch::new("stopped");
        stopped.put(old);
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let set = set_zcode_stdio_tap_dev_enabled(false, stopped.app(), &env, &clock, &cancel);
        assert!(
            matches!(set, Err(AtomicFileError::Cancelled(_))),
            "a set that was cancelled"
        );
        assert!(
            fs::read(stopped.state_file()).is_ok_and(|it| it == old),
            "the file behind a set that was cancelled"
        );
    }
}

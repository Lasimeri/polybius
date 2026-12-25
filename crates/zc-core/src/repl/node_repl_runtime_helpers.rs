//! Port of `apps/zcode-cli/packages/core/src/repl/node-repl-runtime-helpers.ts` (72 lines): the parts
//! that Rust gives. The model's code runs in a `bun` child; what holds a live value of it stays
//! JavaScript there, written new in the child's text, which `executors.rs` holds:
//! - lines 5 to 24 of the original: the facade of `process`, its functions and its freezing;
//! - lines 26 to 40: `require` with the facade in the place of the process module;
//! - lines 42 to 56: the text of a value;
//! - lines 58 to 72: name, message and stack of whatever the code threw.
//!
//! WHOSE VALUES the facade shows: `argv`, `env`, `execArgv` and `pid` are the host's, for the original's
//! worker shares the process of its host. All others are the child's own, the truth about the engine that
//! runs the code: `arch`, `cwd`, `execPath`, `hrtime`, `memoryUsage`, `nextTick`, `platform`, `release`,
//! `resourceUsage`, `uptime`, `version`, `versions`.
//!
//! What differs:
//! - `version`, `versions`, `release` and `execPath` are those of `bun`; `versions` has a key `bun`.
//! - `memoryUsage`, `resourceUsage` and `uptime` speak of the child, not of the host.
//! - `env` keeps the order the host was given; node's worker shows the order of its engine's own table.
//! - `execArgv` is empty, for the host is no engine that has options; the original's is empty too, when it is
//!   started without any (the row `exec_argv`).
//!
//! The rows are of node 26.15.0; 24.14.0, which the original pins, is not measured.

use serde_json::{Value, json};

/// The names under which the code asks for the process module.
pub const PROCESS_MODULE_IDS: [&str; 2] = ["process", "node:process"];

/// What the host gives to the facade of `process`.
///
/// No `Debug`: the environment holds the token of the browser's broker, as it does in the original.
#[derive(Clone)]
pub struct RestrictedProcess {
    pub argv: Vec<String>,
    /// Names and values in the order the host was given.
    pub env: Vec<(String, String)>,
    pub exec_argv: Vec<String>,
    pub pid: u32,
}

/// The host's part of the facade; the caller reads its own arguments, environment and number.
pub fn create_restricted_process_facade(
    argv: Vec<String>,
    env: Vec<(String, String)>,
    pid: u32,
) -> RestrictedProcess {
    RestrictedProcess {
        argv,
        env,
        exec_argv: Vec::new(),
        pid,
    }
}

impl RestrictedProcess {
    /// The member `process` of the frame that starts the child. The environment is a list of pairs: an
    /// object would move the names that are numbers to its front.
    pub fn to_frame(&self) -> Value {
        json!({
            "argv": self.argv,
            "env": self.env,
            "execArgv": self.exec_argv,
            "pid": self.pid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer of one row of kind `facade` of lanes/t18/node_repl_helpers_probe.out, as JSON.
    fn answer(name: &str) -> Value {
        let rows = include_str!("../../../../lanes/t18/node_repl_helpers_probe.out").lines();
        let rows = rows.map(|line| serde_json::from_str::<Value>(line).unwrap());
        let row = rows
            .into_iter()
            .find(|row| row["kind"] == "facade" && row["name"] == name)
            .unwrap();
        let text = row["answer"].as_str().unwrap();
        serde_json::from_str(text.strip_prefix("=> ").unwrap()).unwrap()
    }

    fn facade() -> RestrictedProcess {
        let env = [("B", "1"), ("7", "2"), ("A", ""), ("3", "4")];
        let env = env.map(|(name, value)| (name.to_string(), value.to_string()));
        let argv = vec!["host".to_string(), "--option".to_string()];
        create_restricted_process_facade(argv, env.to_vec(), 42)
    }

    #[test]
    fn the_host_gives_four_of_the_sixteen_names_and_the_child_has_the_others() {
        let frame = facade().to_frame();
        let given: Vec<&String> = frame.as_object().unwrap().keys().collect();
        let names = answer("names");
        let names: Vec<&str> = names
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 16);
        let (of_the_host, of_the_child): (Vec<&str>, Vec<&str>) = names
            .iter()
            .partition(|name| given.iter().any(|one| one == *name));
        assert_eq!(of_the_host, ["argv", "env", "execArgv", "pid"]);
        assert_eq!(of_the_host.len(), given.len());
        assert_eq!(
            of_the_child,
            [
                "arch",
                "cwd",
                "execPath",
                "hrtime",
                "memoryUsage",
                "nextTick",
                "platform",
                "release",
                "resourceUsage",
                "uptime",
                "version",
                "versions",
            ]
        );
    }

    #[test]
    fn the_frame_keeps_the_order_of_the_environment() {
        let frame = facade().to_frame();
        assert_eq!(
            frame["env"],
            json!([["B", "1"], ["7", "2"], ["A", ""], ["3", "4"]])
        );
        assert_eq!(frame["argv"], json!(["host", "--option"]));
        assert_eq!(frame["pid"], json!(42));
        assert_eq!(frame["execArgv"], answer("exec_argv"));
    }

    #[test]
    fn the_process_module_has_two_names() {
        assert_eq!(json!(PROCESS_MODULE_IDS), answer("resolve_of_process"));
    }
}

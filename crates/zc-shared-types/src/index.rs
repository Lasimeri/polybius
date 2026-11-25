//! Port of `apps/zcode-cli/packages/shared-types/src/index.ts`: the types the CLI packages share.
//!
//! Differences from the TypeScript:
//! - `JsonValue` (the recursive JSON union) is `serde_json::Value`, re-exported here under the
//!   TypeScript name (docs/PORTING.md section 4).
//! - `RunContext` holds the process streams as trait objects (`OutputStream`, `InputStream`),
//!   because Rust has no `NodeJS.WriteStream`; the one property the CLI reads besides `write`,
//!   `isTTY`, is `is_tty`. `RunContext::process` builds the context of the running process.
//! - `RuntimeInfo` carries Node's `arch`, `platform`, `node` and `versions` as strings (the
//!   values are produced by `zc-core`, not by Node); `versions` is a sorted map.

use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Read, Write};

use serde::{Deserialize, Serialize};

pub use serde_json::Value as JsonValue;

/// A writable stream of the process (`NodeJS.WriteStream`): `Write` plus the `isTTY` flag.
pub trait OutputStream: Write + Send {
    /// True when the stream is a terminal.
    fn is_tty(&self) -> bool;
}

/// A readable stream of the process (`NodeJS.ReadStream`): `Read` plus the `isTTY` flag.
pub trait InputStream: Read + Send {
    /// True when the stream is a terminal.
    fn is_tty(&self) -> bool;
}

/// Standard output of the process.
#[derive(Debug, Default)]
pub struct ProcessStdout;

impl Write for ProcessStdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        io::stdout().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

impl OutputStream for ProcessStdout {
    fn is_tty(&self) -> bool {
        io::stdout().is_terminal()
    }
}

/// Standard error of the process.
#[derive(Debug, Default)]
pub struct ProcessStderr;

impl Write for ProcessStderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        io::stderr().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

impl OutputStream for ProcessStderr {
    fn is_tty(&self) -> bool {
        io::stderr().is_terminal()
    }
}

/// Standard input of the process.
#[derive(Debug, Default)]
pub struct ProcessStdin;

impl Read for ProcessStdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        io::stdin().read(buf)
    }
}

impl InputStream for ProcessStdin {
    fn is_tty(&self) -> bool {
        io::stdin().is_terminal()
    }
}

/// What a CLI command runs with (`RunContext`): its arguments and the three process streams.
pub struct RunContext {
    /// The command line arguments after the program name.
    pub argv: Vec<String>,
    /// Standard error.
    pub stderr: Box<dyn OutputStream>,
    /// Standard input.
    pub stdin: Box<dyn InputStream>,
    /// Standard output.
    pub stdout: Box<dyn OutputStream>,
}

impl RunContext {
    /// The context of the running process with `argv` as its arguments.
    pub fn process(argv: Vec<String>) -> Self {
        RunContext {
            argv,
            stderr: Box::new(ProcessStderr),
            stdin: Box::new(ProcessStdin),
            stdout: Box::new(ProcessStdout),
        }
    }
}

impl std::fmt::Debug for RunContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunContext")
            .field("argv", &self.argv)
            .finish_non_exhaustive()
    }
}

/// The interface languages, plus `auto` to follow the environment (`GlobalLocale`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlobalLocale {
    /// Detect the locale from the environment.
    #[serde(rename = "auto")]
    Auto,
    /// American English.
    #[serde(rename = "en-US")]
    EnUs,
    /// Simplified Chinese.
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// Persian.
    #[serde(rename = "fa-IR")]
    FaIr,
}

impl GlobalLocale {
    /// The language tag the TypeScript uses.
    pub fn as_str(self) -> &'static str {
        match self {
            GlobalLocale::Auto => "auto",
            GlobalLocale::EnUs => "en-US",
            GlobalLocale::ZhCn => "zh-CN",
            GlobalLocale::FaIr => "fa-IR",
        }
    }

    /// The detected locale this value stands for; `None` for `Auto`.
    pub fn detected(self) -> Option<GlobalDetectedLocale> {
        match self {
            GlobalLocale::Auto => None,
            GlobalLocale::EnUs => Some(GlobalDetectedLocale::EnUs),
            GlobalLocale::ZhCn => Some(GlobalDetectedLocale::ZhCn),
            GlobalLocale::FaIr => Some(GlobalDetectedLocale::FaIr),
        }
    }
}

/// `GlobalLocale` without `auto` (`GlobalDetectedLocale`, `Exclude<GlobalLocale, "auto">`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlobalDetectedLocale {
    /// American English.
    #[serde(rename = "en-US")]
    EnUs,
    /// Simplified Chinese.
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// Persian.
    #[serde(rename = "fa-IR")]
    FaIr,
}

impl GlobalDetectedLocale {
    /// The language tag the TypeScript uses.
    pub fn as_str(self) -> &'static str {
        GlobalLocale::from(self).as_str()
    }
}

impl From<GlobalDetectedLocale> for GlobalLocale {
    fn from(locale: GlobalDetectedLocale) -> Self {
        match locale {
            GlobalDetectedLocale::EnUs => GlobalLocale::EnUs,
            GlobalDetectedLocale::ZhCn => GlobalLocale::ZhCn,
            GlobalDetectedLocale::FaIr => GlobalLocale::FaIr,
        }
    }
}

/// How a headless run reports itself.
///
/// `Text` prints the answer only. `Json` prints one summary document after the turn.
/// `StreamJson` additionally writes each session event as its own line (NDJSON) while the turn
/// runs, for callers that drive the CLI as a subprocess and need progress (a bridge rendering a
/// chat UI, for instance) rather than only the finished answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlobalOutputFormat {
    /// The answer only.
    #[serde(rename = "text")]
    Text,
    /// One summary document after the turn.
    #[serde(rename = "json")]
    Json,
    /// One JSON document per session event while the turn runs.
    #[serde(rename = "stream-json")]
    StreamJson,
}

impl GlobalOutputFormat {
    /// The value of the `--output-format` flag.
    pub fn as_str(self) -> &'static str {
        match self {
            GlobalOutputFormat::Text => "text",
            GlobalOutputFormat::Json => "json",
            GlobalOutputFormat::StreamJson => "stream-json",
        }
    }
}

/// The browser use modes (`"headless"` is the only one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserUse {
    /// Drive a headless browser.
    #[serde(rename = "headless")]
    Headless,
}

/// The options every command shares (`GlobalOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalOptions {
    /// The browser executable to drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_executable: Option<String>,
    /// How the browser is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_use: Option<BrowserUse>,
    /// The locale detected from the environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_locale: Option<GlobalDetectedLocale>,
    /// Skip confirmations.
    pub force: bool,
    /// Print JSON instead of text.
    pub json: bool,
    /// The locale chosen by the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<GlobalLocale>,
    /// Run the memory benchmark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bench: Option<bool>,
    /// Disable colour output.
    pub no_color: bool,
    /// How a headless run reports itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_format: Option<GlobalOutputFormat>,
    /// Print more detail.
    pub verbose: bool,
}

/// Facts about the running program (`RuntimeInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    /// The CPU architecture (`x64`, `arm64`, ...).
    pub arch: String,
    /// The working directory.
    pub cwd: String,
    /// The path of the running executable.
    pub exec_path: String,
    /// The runtime version string.
    pub node: String,
    /// The operating system (`linux`, `darwin`, `win32`).
    pub platform: String,
    /// True when running as a single executable application.
    pub sea: bool,
    /// The versions of the runtime and its components, by name.
    pub versions: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::IntoDeserializer;
    use serde::de::value::{Error as DeError, StrDeserializer};
    use std::sync::{Arc, Mutex};

    // This crate has no JSON library (see the header), so the serde attributes are checked with
    // serde's own value deserializers.
    fn from_tag<T: for<'de> Deserialize<'de>>(tag: &'static str) -> Result<T, String> {
        let deserializer: StrDeserializer<'_, DeError> = tag.into_deserializer();
        T::deserialize(deserializer).map_err(|error| error.to_string())
    }

    #[test]
    fn locales_read_their_language_tags() {
        for (locale, tag) in [
            (GlobalLocale::Auto, "auto"),
            (GlobalLocale::EnUs, "en-US"),
            (GlobalLocale::ZhCn, "zh-CN"),
            (GlobalLocale::FaIr, "fa-IR"),
        ] {
            assert_eq!(locale.as_str(), tag);
            assert_eq!(from_tag::<GlobalLocale>(tag), Ok(locale));
        }
        assert!(from_tag::<GlobalLocale>("de-DE").is_err());
        assert!(from_tag::<GlobalLocale>("zh_CN").is_err());
    }

    #[test]
    fn detected_locale_excludes_auto_and_converts_both_ways() {
        assert_eq!(GlobalLocale::Auto.detected(), None);
        assert_eq!(
            GlobalLocale::ZhCn.detected(),
            Some(GlobalDetectedLocale::ZhCn)
        );
        assert_eq!(
            GlobalLocale::from(GlobalDetectedLocale::FaIr),
            GlobalLocale::FaIr
        );
        assert_eq!(GlobalDetectedLocale::EnUs.as_str(), "en-US");
        assert_eq!(
            from_tag::<GlobalDetectedLocale>("fa-IR"),
            Ok(GlobalDetectedLocale::FaIr)
        );
        assert!(from_tag::<GlobalDetectedLocale>("auto").is_err());
    }

    #[test]
    fn output_formats_and_browser_use_read_their_flag_values() {
        for (format, text) in [
            (GlobalOutputFormat::Text, "text"),
            (GlobalOutputFormat::Json, "json"),
            (GlobalOutputFormat::StreamJson, "stream-json"),
        ] {
            assert_eq!(format.as_str(), text);
            assert_eq!(from_tag::<GlobalOutputFormat>(text), Ok(format));
        }
        assert!(from_tag::<GlobalOutputFormat>("ndjson").is_err());
        assert_eq!(from_tag::<BrowserUse>("headless"), Ok(BrowserUse::Headless));
        assert!(from_tag::<BrowserUse>("headed").is_err());
    }

    #[test]
    fn global_options_default_to_everything_off() {
        let options = GlobalOptions::default();
        assert!(!options.force && !options.json && !options.no_color && !options.verbose);
        assert!(options.browser_executable.is_none() && options.locale.is_none());
        assert_eq!(options.clone(), options);
    }

    #[test]
    fn runtime_info_keeps_versions_sorted() {
        let info = RuntimeInfo {
            arch: "x64".into(),
            cwd: "/work".into(),
            exec_path: "/usr/bin/zcode".into(),
            node: "v24.0.0".into(),
            platform: "linux".into(),
            sea: true,
            versions: BTreeMap::from([
                ("v8".to_string(), "13.0".to_string()),
                ("node".to_string(), "24.0.0".to_string()),
            ]),
        };
        assert_eq!(
            info.versions.keys().map(String::as_str).collect::<Vec<_>>(),
            ["node", "v8"]
        );
        assert_eq!(info.clone(), info);
    }

    struct Capture(Arc<Mutex<Vec<u8>>>, bool);

    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl OutputStream for Capture {
        fn is_tty(&self) -> bool {
            self.1
        }
    }

    struct Script(io::Cursor<Vec<u8>>);

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl InputStream for Script {
        fn is_tty(&self) -> bool {
            false
        }
    }

    #[test]
    fn run_context_streams_are_usable_through_trait_objects() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let err = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = RunContext {
            argv: vec!["trust".into(), "--json".into()],
            stderr: Box::new(Capture(err.clone(), false)),
            stdin: Box::new(Script(io::Cursor::new(b"yes\n".to_vec()))),
            stdout: Box::new(Capture(out.clone(), true)),
        };
        assert!(ctx.stdout.write_all(b"hello ").is_ok());
        assert!(ctx.stdout.write_all(b"world\n").is_ok());
        assert!(ctx.stderr.write_all(b"warning\n").is_ok());
        let mut answer = String::new();
        assert!(ctx.stdin.read_to_string(&mut answer).is_ok());
        assert_eq!(answer, "yes\n");
        assert!(ctx.stdout.is_tty());
        assert!(!ctx.stderr.is_tty());
        assert!(!ctx.stdin.is_tty());
        assert_eq!(
            out.lock().unwrap_or_else(|p| p.into_inner()).as_slice(),
            b"hello world\n"
        );
        assert_eq!(
            err.lock().unwrap_or_else(|p| p.into_inner()).as_slice(),
            b"warning\n"
        );
        assert!(format!("{ctx:?}").contains("trust"));
    }

    #[test]
    fn process_context_reports_its_arguments() {
        let ctx = RunContext::process(vec!["a".into()]);
        assert_eq!(ctx.argv, ["a"]);
    }
}

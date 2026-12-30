//! Port of `packages/services/src/terminal/terminalProfileMacOs.ts` (367 lines).
//!
//! The font and the colours of the user's own terminal on macOS, out of the settings of iTerm2 and
//! of the system's Terminal.
//!
//! IT STARTS A PROGRAM AND SO READS TWO PREFERENCE FILES OF A USER: `plutil -convert json -o -
//! <path>`, at most once for a call of `detect`, only where the platform is `darwin` and the file
//! exists, for at most 2,000 ms and 2 MiB. The files are `com.googlecode.iterm2.plist` and
//! `com.apple.Terminal.plist` in `Library/Preferences` below HOME, else USERPROFILE, else the home
//! that the sources answer. THE PATH, WITH THE NAME OF THE USER'S HOME, STANDS IN THE PROCESS LIST
//! FOR UP TO 2 SECONDS, as in the original. The file writes and removes nothing, holds no lock and
//! no thread of its own, opens no connection and writes no log.
//!
//! The platform, the home and the program are handed in ([`MacOsTerminalSources`]).
//! [`PlutilProgram`] is the real program: READ, NOT TESTED, for no test and no probe starts a
//! program. It judges nothing; whether a run counts is decided here, over the double too.
//!
//! Every failure is "nothing found", as in the original: no file, a program that does not start,
//! fails, takes too long or writes too much, a text that is no JSON object.
//!
//! RECORDED DEVIATIONS:
//! - A cancel token; its firing is `Err`, never "nothing found". It is asked before anything else
//!   and by the program.
//! - At the limit of time the program's whole group is ended with SIGKILL; the original sends
//!   SIGTERM.
//! - What the program writes to its error stream is dropped; the original passes it on to its own.
//! - Where the original throws out of `detect`, the port finds nothing: an object with a member
//!   named `toString` in the place of a font (11 rows), and a system that names no home (read, not
//!   probed).
//! - The search for the name of an archived font (line 109) is one pass over the runs of its
//!   letters instead of a regex that goes back; 346 rows show the two equal.
//! - A PATH THAT WOULD BEGIN WITH `-` GETS `./` IN FRONT, so that the program cannot take it for an
//!   option. It is judged on the joined path, for the join takes a leading `./` away (4 rows). What
//!   the program makes of `--` cannot be measured here, so that is not used.
//!
//! A debt of crates/zc-json/src/js_parse.rs (its lines 240 to 241), read and not probed: it holds a
//! number beyond the range of a float at `f64::MAX`, where JSON.parse gives Infinity, so a font
//! that the file gives as such a number has another name here than in the original.
//!
//! A COLOUR THAT BEGINS WITH `rgb(` IS KEPT WHOLE, AS IN THE ORIGINAL, AND IS A TEXT OF A USER'S
//! FILE: WHOEVER WRITES IT TO A TERMINAL OR INTO A STYLE CHECKS IT FIRST.
//!
//! Not measured: that `plutil` refuses JSON for a file with data or dates in it. If it does, an
//! archived font is never reached on a real system; it is ported all the same.
//!
//! No Debug: [`MacOsTerminalSources`], [`PlutilProgram`], [`PlistRun`] and
//! [`TerminalProfileDetector`], which hold an environment, a user's file or the way to one.
//!
//! Proven by the 794 rows of lanes/t26/terminal_profile_mac_os_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured), taken over doubles.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use zc_json::js_parse::js_json_parse;
use zc_json::number::{is_js_whitespace, parse_float, to_fixed, to_js_string};
use zc_libs::codec::base64_decode_lenient;
use zc_libs::posix_path::join;
use zc_rt::child::{ChildSpec, KillPolicy, run_child_with};
use zc_rt::{CancelToken, Clock};
use zc_shared::errors::SharedError;

use super::terminal_profile_types::{TerminalDetectedProfile, TerminalThemeProfile};

const MACOS_PLIST_READ_TIMEOUT: Duration = Duration::from_millis(2_000);
const MACOS_PLIST_MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

/// The limits of one run of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlistLimits {
    /// The most time.
    pub timeout: Duration,
    /// The most output, in bytes.
    pub max_output_bytes: usize,
}

/// How a run of the program ended.
pub struct PlistRun {
    /// The exit status; `None` when it did not start or a signal ended it.
    pub status: Option<i32>,
    /// It ran into the limit of time.
    pub timed_out: bool,
    /// It wrote more than the limit.
    pub truncated: bool,
    /// What it wrote: the content of a user's file.
    pub stdout: Vec<u8>,
}

/// The two things that are asked of the system; a test puts a double here.
pub trait PlistProgram: Send + Sync {
    /// Whether something stands at this path.
    fn exists(&self, path: &str) -> bool;

    /// Runs `plutil` once with these arguments and waits for its end. `Err` is a cancellation;
    /// every failure of the program is part of the answer.
    fn convert_to_json(
        &self,
        args: &[&str],
        limits: &PlistLimits,
        cancel: &CancelToken,
    ) -> Result<PlistRun, SharedError>;
}

/// The real `plutil`. No test runs it.
pub struct PlutilProgram {
    /// The program's path.
    pub program: String,
    /// Its whole environment; nothing is inherited.
    pub environment: Vec<(String, String)>,
    /// The clock of the limit of time.
    pub clock: Arc<dyn Clock>,
}

impl PlistProgram for PlutilProgram {
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn convert_to_json(
        &self,
        args: &[&str],
        limits: &PlistLimits,
        cancel: &CancelToken,
    ) -> Result<PlistRun, SharedError> {
        let mut spec = ChildSpec::new(self.program.as_str())
            .args(args.iter().copied())
            .clear_env()
            .max_output(limits.max_output_bytes);
        for (name, value) in &self.environment {
            spec = spec.env(name.as_str(), value.as_str());
        }
        let policy = KillPolicy {
            term_to_kill: Duration::ZERO,
            ..KillPolicy::default()
        };
        let output = run_child_with(&spec, cancel, Some(limits.timeout), &*self.clock, &policy);
        // A run that the token ended answers `Ok` with what was written so far.
        cancel.check()?;
        Ok(match output {
            Ok(output) => PlistRun {
                status: output.status,
                timed_out: output.timed_out,
                truncated: output.truncated,
                stdout: output.stdout,
            },
            Err(_) => PlistRun {
                status: None,
                timed_out: false,
                truncated: false,
                stdout: Vec::new(),
            },
        })
    }
}

/// What the detectors ask of the system.
#[derive(Clone)]
pub struct MacOsTerminalSources {
    /// The platform by node's name; a caller gives `zc_libs::node_os::platform()`.
    pub platform: String,
    /// The system's home of the user, asked only where the environment names none.
    pub home: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// The reader of a preference file.
    pub program: Arc<dyn PlistProgram>,
}

/// The original throws a TypeError here: an object with a member of its own named `toString` stands
/// where a text is made of it.
struct Throws;

type Record = Map<String, Value>;
type Found = Result<Option<TerminalDetectedProfile>, Throws>;

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn resolve_home_dir(
    env: &BTreeMap<String, String>,
    home: &dyn Fn() -> Option<String>,
) -> Option<String> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(|name| env.get(name))
        .find_map(|value| normalize_font_family(value))
        .or_else(home)
}

/// The trimmed text, unless nothing is left of it.
fn normalize_font_family(value: &str) -> Option<String> {
    let trimmed = js_trim(value);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// A number, or the number that a text begins with.
fn leading_number(value: Option<&Value>) -> Option<f64> {
    let parsed = match value? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => parse_float(js_trim(text)),
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn accepted_font_size(size: f64) -> Option<f64> {
    (6.0..=72.0).contains(&size).then_some(size)
}

fn normalize_font_size(value: Option<&Value>) -> Option<f64> {
    leading_number(value).and_then(accepted_font_size)
}

fn read_string(record: &Record, name: &str) -> Option<String> {
    record
        .get(name)
        .and_then(Value::as_str)
        .and_then(normalize_font_family)
}

/// The content of a preference file, or `None` for every failure. `Err` is a cancellation.
fn read_mac_os_plist_file(
    sources: &MacOsTerminalSources,
    path: &str,
    cancel: &CancelToken,
) -> Result<Option<Record>, SharedError> {
    if sources.platform != "darwin" || !sources.program.exists(path) {
        return Ok(None);
    }
    // The guard of the header: no path of a user is an option of the program.
    let guarded = if path.starts_with('-') {
        format!("./{path}")
    } else {
        path.to_owned()
    };
    let limits = PlistLimits {
        timeout: MACOS_PLIST_READ_TIMEOUT,
        max_output_bytes: MACOS_PLIST_MAX_OUTPUT_BYTES,
    };
    let args = ["-convert", "json", "-o", "-", guarded.as_str()];
    let run = sources.program.convert_to_json(&args, &limits, cancel)?;
    if run.status != Some(0) || run.timed_out || run.truncated {
        return Ok(None);
    }
    match js_json_parse(&String::from_utf8_lossy(&run.stdout)) {
        Ok(Value::Object(record)) => Ok(Some(record)),
        _ => Ok(None),
    }
}

/// The name in front of the blanks and the number at the end of a font's text: the pattern
/// `\s+(\d+(?:\.\d+)?)$`.
fn trailing_size(text: &str) -> Option<(&str, &str)> {
    let without_digits = |text: &str| text.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let mut start = without_digits(text);
    if start == text.len() {
        return None;
    }
    if let Some(whole) = text[..start].strip_suffix('.') {
        start = without_digits(whole);
        if start == whole.len() {
            return None;
        }
    }
    let (before, number) = text.split_at(start);
    let name = before.trim_end_matches(is_js_whitespace);
    (name.len() < before.len()).then_some((name, number))
}

fn normalize_mac_os_font_name(value: &str) -> Option<String> {
    let normalized = normalize_font_family(value)?;
    let without_size = trailing_size(&normalized).map_or(normalized.as_str(), |(name, _)| name);
    normalize_font_family(&without_size.replace('-', " "))
}

/// `value.toString()`; nothing stands in a list as an empty text. The parser bounds the depth.
fn js_text(value: &Value) -> Result<String, Throws> {
    Ok(match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => to_js_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::String(text) => text.clone(),
        Value::Array(items) => {
            let texts: Result<Vec<String>, Throws> = items.iter().map(js_text).collect();
            texts?.join(",")
        }
        Value::Object(members) if members.contains_key("toString") => return Err(Throws),
        Value::Object(_) => "[object Object]".to_owned(),
    })
}

/// `value?.toString()`.
fn optional_text(value: Option<&Value>) -> Result<Option<String>, Throws> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => js_text(value).map(Some),
    }
}

/// The family and the size out of a font's text, such as `Menlo-Regular 13`.
fn read_mac_os_font_descriptor(
    value: Option<&Value>,
) -> Result<(Option<String>, Option<f64>), Throws> {
    let Some(raw) = optional_text(value)? else {
        return Ok((None, None));
    };
    let size = trailing_size(&raw).and_then(|(_, number)| accepted_font_size(parse_float(number)));
    Ok((normalize_mac_os_font_name(&raw), size))
}

/// The words of line 109, one of which stands in the name of an archived font.
const FONT_WORDS: [&str; 12] = [
    "mono",
    "code",
    "nerd",
    "powerline",
    "console",
    "menlo",
    "monaco",
    "courier",
    "cascadia",
    "consolas",
    "hack",
    "meslo",
];

/// The first run of a name's signs that holds one of the words behind its first letter, from that
/// letter to its end: what the pattern of line 109 matches.
fn find_font_name(decoded: &[u8]) -> Option<String> {
    decoded
        .split(|byte| !(byte.is_ascii_alphanumeric() || b" ._-".contains(byte)))
        .find_map(|run| {
            let first = run.iter().position(u8::is_ascii_alphabetic)?;
            let name = &run[first..];
            let rest = name[1..].to_ascii_lowercase();
            FONT_WORDS
                .iter()
                .any(|word| {
                    rest.windows(word.len())
                        .any(|piece| piece == word.as_bytes())
                })
                .then(|| String::from_utf8_lossy(name).into_owned())
        })
}

/// The font's name out of an archived font: base64 in a text or in the member `NS`.
fn read_mac_os_archived_font_name(value: Option<&Value>) -> Result<Option<String>, Throws> {
    let raw = match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Object(members)) => optional_text(members.get("NS"))?,
        _ => None,
    };
    Ok(raw
        .and_then(|raw| normalize_font_family(&raw))
        .and_then(|data| find_font_name(&base64_decode_lenient(&data)))
        .and_then(|name| normalize_mac_os_font_name(&name)))
}

/// A part of a colour between 0 and 1, given so, in 8 bits or in 16.
fn normalize_color_component(value: Option<&Value>) -> Option<f64> {
    let parsed = leading_number(value)?;
    if !(0.0..=65_535.0).contains(&parsed) {
        None
    } else if parsed <= 1.0 {
        Some(parsed)
    } else if parsed <= 255.0 {
        Some(parsed / 255.0)
    } else {
        Some(parsed / 65_535.0)
    }
}

/// The part under the first of its names that is there, also where null stands there.
fn read_color_component(record: &Record, names: &[&str]) -> Option<f64> {
    normalize_color_component(names.iter().find_map(|name| record.get(*name)))
}

/// `#` with 3, 5, 6 or 8 hexadecimal digits, or the beginning of `rgb(` or `rgba(`.
fn is_css_color(text: &str) -> bool {
    if let Some(digits) = text.strip_prefix('#') {
        return matches!(digits.len(), 3 | 5 | 6 | 8)
            && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    ["rgb(", "rgba("].iter().any(|start| {
        text.get(..start.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(start))
    })
}

fn normalize_mac_os_color(value: Option<&Value>) -> Option<String> {
    let record = match value? {
        Value::String(text) => {
            let trimmed = js_trim(text);
            return is_css_color(trimmed).then(|| trimmed.to_owned());
        }
        Value::Object(record) => record,
        _ => return None,
    };
    let red = read_color_component(record, &["Red Component", "red", "Red"])?;
    let green = read_color_component(record, &["Green Component", "green", "Green"])?;
    let blue = read_color_component(record, &["Blue Component", "blue", "Blue"])?;
    let alpha = read_color_component(record, &["Alpha Component", "alpha", "Alpha", "Opacity"])
        .unwrap_or(1.0);
    // Each part lies between 0 and 1.
    let [r, g, b] = [red, green, blue].map(|part| (part * 255.0).round() as u8);
    if alpha < 1.0 {
        let alpha = to_js_string(parse_float(&to_fixed(alpha, 3)));
        return Some(format!("rgba({r}, {g}, {b}, {alpha})"));
    }
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The first of these members that is a colour.
fn read_theme_color(profile: &Record, names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| normalize_mac_os_color(profile.get(*name)))
}

/// Puts the sixteen colours of a terminal, in their order, into a theme.
fn with_ansi_colors(
    theme: TerminalThemeProfile,
    color: impl Fn(usize) -> Option<String>,
) -> TerminalThemeProfile {
    TerminalThemeProfile {
        black: color(0),
        red: color(1),
        green: color(2),
        yellow: color(3),
        blue: color(4),
        magenta: color(5),
        cyan: color(6),
        white: color(7),
        bright_black: color(8),
        bright_red: color(9),
        bright_green: color(10),
        bright_yellow: color(11),
        bright_blue: color(12),
        bright_magenta: color(13),
        bright_cyan: color(14),
        bright_white: color(15),
        ..theme
    }
}

fn compact_theme(theme: TerminalThemeProfile) -> Option<TerminalThemeProfile> {
    (theme != TerminalThemeProfile::default()).then_some(theme)
}

fn read_iterm2_theme(profile: &Record) -> Option<TerminalThemeProfile> {
    let theme = TerminalThemeProfile {
        foreground: read_theme_color(profile, &["Foreground Color"]),
        background: read_theme_color(profile, &["Background Color"]),
        cursor: read_theme_color(profile, &["Cursor Color"]),
        cursor_accent: read_theme_color(profile, &["Cursor Text Color"]),
        selection_background: read_theme_color(profile, &["Selection Color"]),
        ..TerminalThemeProfile::default()
    };
    compact_theme(with_ansi_colors(theme, |index| {
        let names = [format!("Ansi {index} Color"), format!("ANSI {index} Color")];
        read_theme_color(profile, &[&names[0], &names[1]])
    }))
}

/// The sixteen colours by the names of the system's Terminal.
const TERMINAL_ANSI_NAMES: [&str; 16] = [
    "ANSIBlackColor",
    "ANSIRedColor",
    "ANSIGreenColor",
    "ANSIYellowColor",
    "ANSIBlueColor",
    "ANSIMagentaColor",
    "ANSICyanColor",
    "ANSIWhiteColor",
    "ANSIBrightBlackColor",
    "ANSIBrightRedColor",
    "ANSIBrightGreenColor",
    "ANSIBrightYellowColor",
    "ANSIBrightBlueColor",
    "ANSIBrightMagentaColor",
    "ANSIBrightCyanColor",
    "ANSIBrightWhiteColor",
];

fn read_mac_os_terminal_theme(profile: &Record) -> Option<TerminalThemeProfile> {
    let theme = TerminalThemeProfile {
        foreground: read_theme_color(profile, &["TextColor"]),
        background: read_theme_color(profile, &["BackgroundColor"]),
        cursor: read_theme_color(profile, &["CursorColor"]),
        selection_background: read_theme_color(profile, &["SelectionColor"]),
        ..TerminalThemeProfile::default()
    };
    compact_theme(with_ansi_colors(theme, |index| {
        read_theme_color(profile, &[TERMINAL_ANSI_NAMES[index]])
    }))
}

/// The profile, unless it says nothing. A family is never empty and a size never 0.
fn detected(profile: TerminalDetectedProfile) -> Option<TerminalDetectedProfile> {
    (profile != TerminalDetectedProfile::default()).then_some(profile)
}

/// The first profile that says something, the default one asked before the others.
fn find_iterm2_profile(plist: &Record) -> Found {
    let Some(Value::Array(profiles)) = plist.get("New Bookmarks") else {
        return Ok(None);
    };
    let default = profiles
        .iter()
        .position(|profile| profile.get("Default Bookmark") == Some(&Value::Bool(true)));
    let others = (0..profiles.len()).filter(|index| Some(*index) != default);
    for index in default.into_iter().chain(others) {
        let Some(profile) = profiles[index].as_object() else {
            continue;
        };
        let (font_family, font_size) = read_mac_os_font_descriptor(profile.get("Normal Font"))?;
        let found = detected(TerminalDetectedProfile {
            font_family,
            font_size,
            theme: read_iterm2_theme(profile),
        });
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The settings of the first window, else those of every other, whichever say something first.
fn find_mac_os_terminal_profile(plist: &Record) -> Found {
    let names = ["Startup Window Settings", "Default Window Settings"];
    for name in names.iter().filter_map(|name| read_string(plist, name)) {
        let Some(settings) = plist.get(&name).and_then(Value::as_object) else {
            continue;
        };
        let font = settings.get("Font");
        let named = read_string(settings, "FontName").or_else(|| {
            read_string(settings, "Font").and_then(|font| normalize_mac_os_font_name(&font))
        });
        let font_family = match named {
            Some(name) => Some(name),
            None => read_mac_os_archived_font_name(font)?,
        };
        let font_size = match normalize_font_size(settings.get("FontSize")) {
            Some(size) => Some(size),
            None => read_mac_os_font_descriptor(font)?.1,
        };
        let found = detected(TerminalDetectedProfile {
            font_family,
            font_size,
            theme: read_mac_os_terminal_theme(settings),
        });
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// Finds the profile of one terminal.
pub struct TerminalProfileDetector {
    /// The terminal.
    pub id: &'static str,
    /// The platforms on which it is asked.
    pub platforms: &'static [&'static str],
    file_name: &'static str,
    find: fn(&Record) -> Found,
    sources: MacOsTerminalSources,
}

impl TerminalProfileDetector {
    /// The font and the colours, or `None` where nothing is found. `Err` is a cancellation.
    pub fn detect(
        &self,
        env: &BTreeMap<String, String>,
        cancel: &CancelToken,
    ) -> Result<Option<TerminalDetectedProfile>, SharedError> {
        cancel.check()?;
        let Some(home) = resolve_home_dir(env, &*self.sources.home) else {
            return Ok(None);
        };
        let path = join(&[&home, "Library", "Preferences", self.file_name]);
        let plist = read_mac_os_plist_file(&self.sources, &path, cancel)?;
        Ok(plist.and_then(|plist| (self.find)(&plist).unwrap_or(None)))
    }
}

/// The detectors of iTerm2 and of the system's Terminal, in the order in which they are asked.
pub fn create_mac_os_terminal_profile_detectors(
    sources: &MacOsTerminalSources,
) -> Vec<TerminalProfileDetector> {
    vec![
        TerminalProfileDetector {
            id: "iterm2",
            platforms: &["darwin"],
            file_name: "com.googlecode.iterm2.plist",
            find: find_iterm2_profile,
            sources: sources.clone(),
        },
        TerminalProfileDetector {
            id: "macos-terminal",
            platforms: &["darwin"],
            file_name: "com.apple.Terminal.plist",
            find: find_mac_os_terminal_profile,
            sources: sources.clone(),
        },
    ]
}

#[cfg(test)]
mod tests {
    //! The program is a double in every test. A failure names a case, never a value.

    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_json::js_parse::js_json_parse;
    use zc_json::stringify::to_string;
    use zc_libs::codec::base64_decode_lenient;
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/terminal_profile_mac_os_probe.out");
    const FOUND: &str = r#"{"New Bookmarks":[{"Normal Font":"F 13"}]}"#;

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| js_json_parse(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// What the program does in a case.
    type Run = dyn Fn(&CancelToken) -> Result<PlistRun, SharedError> + Send + Sync;

    /// The double: answers what a case says and records every call as the probe does.
    struct Double {
        present: bool,
        run: Box<Run>,
        calls: Arc<Mutex<Vec<Value>>>,
    }

    impl PlistProgram for Double {
        fn exists(&self, path: &str) -> bool {
            let call = json!({ "call": "exists", "path": path });
            self.calls.lock().unwrap().push(call);
            self.present
        }

        fn convert_to_json(
            &self,
            args: &[&str],
            limits: &PlistLimits,
            cancel: &CancelToken,
        ) -> Result<PlistRun, SharedError> {
            self.calls.lock().unwrap().push(json!({
                "call": "run",
                "args": args,
                "timeout": limits.timeout.as_millis() as u64,
                "maxBuffer": limits.max_output_bytes,
            }));
            (self.run)(cancel)
        }
    }

    fn wrote(text: &str) -> PlistRun {
        PlistRun {
            status: Some(0),
            timed_out: false,
            truncated: false,
            stdout: text.as_bytes().to_vec(),
        }
    }

    type Answer = Result<Option<TerminalDetectedProfile>, SharedError>;

    /// Asks one detector over a double; its answer and every call.
    fn ask(
        detector: &str,
        platform: &str,
        env: &BTreeMap<String, String>,
        present: bool,
        cancel: &CancelToken,
        run: impl Fn(&CancelToken) -> Result<PlistRun, SharedError> + Send + Sync + 'static,
    ) -> (Answer, Vec<Value>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let asked = calls.clone();
        let sources = MacOsTerminalSources {
            platform: platform.to_owned(),
            home: Arc::new(move || {
                asked.lock().unwrap().push(json!({ "call": "homedir" }));
                Some("/fixture/system".to_owned())
            }),
            program: Arc::new(Double {
                present,
                run: Box::new(run),
                calls: calls.clone(),
            }),
        };
        let answer = create_mac_os_terminal_profile_detectors(&sources)
            .into_iter()
            .find(|known| known.id == detector)
            .expect("the detector is known")
            .detect(env, cancel);
        let calls = calls.lock().unwrap().clone();
        (answer, calls)
    }

    fn fixture_home() -> BTreeMap<String, String> {
        BTreeMap::from([("HOME".to_owned(), "/fixture/user".to_owned())])
    }

    /// What a detector finds in a file of this content.
    fn found_in(detector: &str, plist: &Value) -> Answer {
        let text = to_string(plist);
        let never = CancelToken::new();
        let run = move |_: &CancelToken| Ok(wrote(&text));
        ask(detector, "darwin", &fixture_home(), true, &never, run).0
    }

    /// Whether the port answered what the row holds; a row that throws wants nothing found.
    fn equal(row: &Value, answer: &Answer) -> bool {
        let Ok(answer) = answer else {
            return false;
        };
        let wanted = row.get("value").unwrap_or(&Value::Null);
        let Some(profile) = answer else {
            return wanted.is_null();
        };
        let got = serde_json::to_value(profile).expect("a profile is JSON");
        let count = |value: &Value| value.as_object().map(|members| members.len());
        count(&got) == count(wanted)
            && got.get("fontFamily") == wanted.get("fontFamily")
            && got.get("theme") == wanted.get("theme")
            && got.get("fontSize").and_then(Value::as_f64)
                == wanted.get("fontSize").and_then(Value::as_f64)
    }

    /// Plays every row of a short kind; `file` makes the detector and its file.
    fn play(kind: &str, count: usize, file: impl Fn(&Value) -> (&'static str, Value)) {
        let failed: Vec<usize> = rows(kind, count)
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let (detector, plist) = file(row);
                !equal(row, &found_in(detector, &plist))
            })
            .map(|(at, _)| at)
            .collect();
        assert!(failed.is_empty(), "{kind}: {failed:?}");
    }

    fn bookmark(profile: Value) -> (&'static str, Value) {
        ("iterm2", json!({ "New Bookmarks": [profile] }))
    }

    fn settings(value: Value) -> (&'static str, Value) {
        (
            "macos-terminal",
            json!({ "Default Window Settings": "S", "S": value }),
        )
    }

    #[test]
    fn the_detectors_are_the_originals() {
        let detectors: Vec<Value> =
            create_mac_os_terminal_profile_detectors(&MacOsTerminalSources {
                platform: "linux".to_owned(),
                home: Arc::new(|| None),
                program: Arc::new(Double {
                    present: false,
                    run: Box::new(|_| Ok(wrote(""))),
                    calls: Arc::default(),
                }),
            })
            .iter()
            .map(|detector| json!({ "id": detector.id, "platforms": detector.platforms }))
            .collect();
        assert_eq!(Value::Array(detectors), rows("meta", 1)[0]["detectors"]);
    }

    #[test]
    fn every_case_finds_and_asks_as_the_original() {
        let mut failed = Vec::new();
        let mut guarded = 0;
        for (at, row) in rows("detect", 96).iter().enumerate() {
            let env = row["env"]
                .as_object()
                .expect("an environment")
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().expect("a text").to_owned()))
                .collect();
            let text = row["given"]["text"].as_str().map(str::to_owned);
            let (answer, calls) = ask(
                row["detector"].as_str().expect("a detector"),
                row["platform"].as_str().expect("a platform"),
                &env,
                row["given"]["present"] == true,
                &CancelToken::new(),
                move |_| {
                    Ok(text.as_deref().map_or_else(
                        || PlistRun {
                            status: Some(1),
                            ..wrote("")
                        },
                        wrote,
                    ))
                },
            );
            let mut wanted = row["calls"].as_array().expect("the calls").clone();
            for call in wanted.iter_mut().filter(|call| call["call"] == "run") {
                let mut args = call["args"].clone();
                let path = args[4].as_str().expect("a path").to_owned();
                // The one difference: the guard of a path that would be an option.
                if path.starts_with('-') {
                    guarded += 1;
                    args[4] = json!(format!("./{path}"));
                }
                *call = json!({
                    "call": "run",
                    "args": args,
                    "timeout": call["options"]["timeout"],
                    "maxBuffer": call["options"]["maxBuffer"],
                });
            }
            let name = row["name"].as_str().expect("a name");
            if !equal(row, &answer) {
                failed.push(format!("{at} {name}: answer"));
            }
            if calls != wanted {
                failed.push(format!("{at} {name}: calls"));
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(guarded, 4, "rows whose path begins with a dash");
    }

    #[test]
    fn every_font_is_read_as_the_original_reads_it() {
        play("named", 219, |row| {
            bookmark(json!({ "Normal Font": row["font"] }))
        });
    }

    #[test]
    fn every_colour_is_read_as_the_original_reads_it() {
        play("color", 74, |row| {
            bookmark(json!({ "Foreground Color": row["color"] }))
        });
    }

    #[test]
    fn every_size_is_read_as_the_original_reads_it() {
        play("size", 23, |row| {
            settings(json!({ "FontSize": row["size"], "Font": "F 20" }))
        });
    }

    #[test]
    fn every_archived_font_is_found_as_the_original_finds_it() {
        play("archived", 346, |row| {
            settings(json!({ "Font": { "NS": row["data"] } }))
        });
    }

    #[test]
    fn base64_is_decoded_as_node_decodes_it() {
        let failed: Vec<usize> = rows("decode", 35)
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let hex: String = base64_decode_lenient(row["text"].as_str().expect("a text"))
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                row["hex"] != hex
            })
            .map(|(at, _)| at)
            .collect();
        assert!(failed.is_empty(), "decode: {failed:?}");
    }

    #[test]
    fn a_run_that_did_not_end_well_finds_nothing() {
        let never = CancelToken::new();
        let end = |run: fn() -> PlistRun| {
            let run = move |_: &CancelToken| Ok(run());
            let (answer, _) = ask("iterm2", "darwin", &fixture_home(), true, &never, run);
            answer.ok().map(|found| found.is_some())
        };
        assert_eq!(end(|| wrote(FOUND)), Some(true), "a good run");
        let status = || PlistRun {
            status: Some(1),
            ..wrote(FOUND)
        };
        assert_eq!(end(status), Some(false), "a status");
        let signal = || PlistRun {
            status: None,
            ..wrote(FOUND)
        };
        assert_eq!(end(signal), Some(false), "a signal");
        let time = || PlistRun {
            timed_out: true,
            ..wrote(FOUND)
        };
        assert_eq!(end(time), Some(false), "the limit of time");
        let output = || PlistRun {
            truncated: true,
            ..wrote(FOUND)
        };
        assert_eq!(end(output), Some(false), "the limit of output");
    }

    #[test]
    fn a_cancellation_is_no_empty_answer() {
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let good = |_: &CancelToken| Ok(wrote(FOUND));
        let (answer, calls) = ask("iterm2", "darwin", &fixture_home(), true, &fired, good);
        assert!(
            answer.is_err_and(|error| error.is_cancelled()),
            "before the call"
        );
        assert!(calls.is_empty(), "nothing is asked behind the token");

        let token = CancelToken::new();
        let (answer, _) = ask("iterm2", "darwin", &fixture_home(), true, &token, |token| {
            token.cancel(CancelReason::User);
            token.check()?;
            Ok(wrote(FOUND))
        });
        assert!(
            answer.is_err_and(|error| error.is_cancelled()),
            "during the run"
        );
    }
}

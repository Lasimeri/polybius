//! Port of `apps/zcode-cli/packages/adapters/src/exec/outputEncoding.ts`: the UTF-8 locale and
//! Python variables of child environments, and the decoding of child output (UTF-8, with a
//! legacy Windows code page as the fallback for bytes that are not UTF-8).
//!
//! Differences from the TypeScript:
//! - `iconv-lite` is `zc_libs::encoding`; a legacy encoding it does not know decodes as UTF-8.
//! - Windows only, NOT PORTED (Windows is out of scope for the port's child processes, see
//!   `zc_rt::child`): asking `cmd.exe /c chcp` for the active code page
//!   (`readWindowsActiveCodePageEncoding`) and the `Intl` locale in
//!   `resolveWindowsLocaleLegacyEncoding`; on Windows the encoding comes from the override
//!   variable or the locale variables alone.

use zc_libs::encoding::{Encoding, decode_utf8_lossy, encoding_exists};
use zc_regex::JsRegex;
use zc_shared::runtime_env::EnvRecord;

const WINDOWS_OUTPUT_ENCODING_OVERRIDE_ENV: &str = "ZCODE_WINDOWS_OUTPUT_ENCODING";
const PYTHON_UTF8_ENV_PATCH: [(&str, &str); 2] =
    [("PYTHONIOENCODING", "utf-8"), ("PYTHONUTF8", "1")];

/// What a scan of bytes found about UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Utf8BufferAnalysis {
    has_non_ascii: bool,
    incomplete: bool,
    valid: bool,
}

fn get_env_value<'a>(env: &'a EnvRecord, key: &str, platform: &str) -> Option<&'a str> {
    if platform != "win32" {
        return env.get(key).map(String::as_str);
    }
    let lower = key.to_lowercase();
    env.iter()
        .find(|(candidate, _)| candidate.to_lowercase() == lower)
        .map(|(_, value)| value.as_str())
}

fn set_env_key(env: &mut EnvRecord, key: &str, value: &str, platform: &str) {
    if platform == "win32" {
        let lower = key.to_lowercase();
        env.retain(|existing, _| existing.to_lowercase() != lower);
    }
    env.insert(key.to_string(), value.to_string());
}

fn is_utf8_locale(value: Option<&str>) -> bool {
    static RE: std::sync::OnceLock<JsRegex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| JsRegex::new("utf-?8", "i").expect("the locale regex is valid"));
    re.is_match(value.unwrap_or(""))
}

fn is_missing_or_c_locale(value: Option<&str>) -> bool {
    let normalized = value
        .unwrap_or("")
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_uppercase();
    normalized.is_empty() || normalized == "C" || normalized == "POSIX"
}

fn resolve_fallback_utf8_locale(env: &EnvRecord, platform: &str) -> String {
    let inherited = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .map(|key| get_env_value(env, key, platform))
        .find(|value| is_utf8_locale(*value))
        .flatten();
    if let Some(locale) = inherited {
        return locale.to_string();
    }
    if platform == "darwin" {
        "en_US.UTF-8".to_string()
    } else {
        "C.UTF-8".to_string()
    }
}

/// Gives a child a UTF-8 locale where it has none or `C`/`POSIX` (tools would otherwise print
/// non-ASCII paths as `??`), and makes Python write UTF-8.
pub fn apply_execution_text_env(env: &mut EnvRecord, platform: &str) {
    let fallback_locale = resolve_fallback_utf8_locale(env, platform);
    if is_missing_or_c_locale(get_env_value(env, "LANG", platform)) {
        set_env_key(env, "LANG", &fallback_locale, platform);
    }
    if is_missing_or_c_locale(get_env_value(env, "LC_CTYPE", platform)) {
        set_env_key(env, "LC_CTYPE", &fallback_locale, platform);
    }
    let lc_all = get_env_value(env, "LC_ALL", platform).map(str::to_string);
    if lc_all.is_some() && is_missing_or_c_locale(lc_all.as_deref()) {
        set_env_key(env, "LC_ALL", &fallback_locale, platform);
    }
    for (key, value) in PYTHON_UTF8_ENV_PATCH {
        set_env_key(env, key, value, platform);
    }
}

fn analyze_utf8_buffer(buffer: &[u8]) -> Utf8BufferAnalysis {
    let mut has_non_ascii = false;
    let mut index = 0;
    while index < buffer.len() {
        let first = buffer[index];
        if first <= 0x7f {
            index += 1;
            continue;
        }
        has_non_ascii = true;
        let (needed, min_code_point, mut code_point) = match first {
            0xc2..=0xdf => (1, 0x80, u32::from(first & 0x1f)),
            0xe0..=0xef => (2, 0x800, u32::from(first & 0x0f)),
            0xf0..=0xf4 => (3, 0x10000, u32::from(first & 0x07)),
            _ => {
                return Utf8BufferAnalysis {
                    has_non_ascii,
                    incomplete: false,
                    valid: false,
                };
            }
        };
        if index + needed >= buffer.len() {
            return Utf8BufferAnalysis {
                has_non_ascii,
                incomplete: true,
                valid: true,
            };
        }
        for offset in 1..=needed {
            let next = buffer[index + offset];
            if next & 0xc0 != 0x80 {
                return Utf8BufferAnalysis {
                    has_non_ascii,
                    incomplete: false,
                    valid: false,
                };
            }
            code_point = (code_point << 6) | u32::from(next & 0x3f);
        }
        if code_point < min_code_point
            || code_point > 0x10ffff
            || (0xd800..=0xdfff).contains(&code_point)
        {
            return Utf8BufferAnalysis {
                has_non_ascii,
                incomplete: false,
                valid: false,
            };
        }
        index += needed + 1;
    }
    Utf8BufferAnalysis {
        has_non_ascii,
        incomplete: false,
        valid: true,
    }
}

/// Decodes child output: UTF-8 (invalid sequences become U+FFFD), or the legacy encoding when
/// one is given and the bytes are not complete, valid UTF-8.
pub fn decode_execution_output_buffer(
    buffer: &[u8],
    legacy_output_encoding: Option<&str>,
) -> String {
    if buffer.is_empty() {
        return String::new();
    }
    let analysis = analyze_utf8_buffer(buffer);
    match legacy_output_encoding {
        Some(name) if !(analysis.valid && !analysis.incomplete) => {
            match Encoding::from_name(name) {
                Some(encoding) => encoding.decode(buffer),
                None => decode_utf8_lossy(buffer),
            }
        }
        _ => decode_utf8_lossy(buffer),
    }
}

/// Decodes a stream of output chunks; a character split across chunks is kept for the next one.
pub struct ExecutionOutputStreamDecoder {
    utf8: zc_libs::encoding::Decoder,
    legacy: Option<zc_libs::encoding::Decoder>,
    pending: Vec<u8>,
    mode: StreamMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamMode {
    Unknown,
    Utf8,
    Legacy,
}

impl ExecutionOutputStreamDecoder {
    /// The text of the next chunk.
    pub fn write(&mut self, buffer: &[u8]) -> String {
        let Some(legacy) = self.legacy.as_mut() else {
            return self.utf8.write(buffer);
        };
        match self.mode {
            StreamMode::Utf8 => return self.utf8.write(buffer),
            StreamMode::Legacy => return legacy.write(buffer),
            StreamMode::Unknown => {}
        }
        let mut combined = std::mem::take(&mut self.pending);
        combined.extend_from_slice(buffer);
        let analysis = analyze_utf8_buffer(&combined);
        if !analysis.valid {
            self.mode = StreamMode::Legacy;
            return legacy.write(&combined);
        }
        if analysis.incomplete {
            self.pending = combined;
            return String::new();
        }
        if analysis.has_non_ascii {
            self.mode = StreamMode::Utf8;
            return self.utf8.write(&combined);
        }
        decode_utf8_lossy(&combined)
    }
}

/// A stream decoder for the legacy encoding (UTF-8 only when there is none).
pub fn create_execution_output_stream_decoder(
    legacy_output_encoding: Option<&str>,
) -> ExecutionOutputStreamDecoder {
    ExecutionOutputStreamDecoder {
        utf8: Encoding::Utf8.decoder(),
        legacy: legacy_output_encoding
            .and_then(Encoding::from_name)
            .map(Encoding::decoder),
        pending: Vec::new(),
        mode: StreamMode::Unknown,
    }
}

fn resolve_windows_locale_legacy_encoding(env: &EnvRecord) -> &'static str {
    let locale_text = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|key| get_env_value(env, key, "win32"))
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let has = |pattern: &str| {
        JsRegex::new(pattern, "i")
            .expect("the locale patterns are valid")
            .is_match(&locale_text)
    };
    if has("(zh|chinese|cn|hans|hant)") {
        "gb18030"
    } else if has("(ja|japanese|jp)") {
        "cp932"
    } else if has("(ko|korean|kr)") {
        "cp949"
    } else if has("(ru|russian)") {
        "cp866"
    } else {
        "cp437"
    }
}

/// The legacy output encoding of a platform: none off Windows; on Windows the override
/// variable when it names a known encoding, else the locale's code page (see the module text).
pub fn resolve_legacy_execution_output_encoding(
    platform: &str,
    process_env: &EnvRecord,
) -> Option<String> {
    if platform != "win32" {
        return None;
    }
    let override_value = get_env_value(process_env, WINDOWS_OUTPUT_ENCODING_OVERRIDE_ENV, "win32")
        .map(|value| {
            value
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_string()
        })
        .filter(|value| !value.is_empty());
    if let Some(name) = override_value {
        return encoding_exists(&name).then_some(name);
    }
    Some(resolve_windows_locale_legacy_encoding(process_env).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts.

    #[test]
    fn decoding_equals_the_original() {
        let cases: [(&[u8], &str); 8] = [
            (&[], ""),
            (&[104, 105], "hi"),
            (&[0xc3, 0xa9], "\u{e9}"),
            (&[0xff, 0x41], "\u{fffd}A"),
            (&[0xe2, 0x82], "\u{fffd}"),
            (&[0xed, 0xa0, 0x80], "\u{fffd}\u{fffd}\u{fffd}"),
            (&[0xf0, 0x9f, 0x98, 0x80, 0x0a], "\u{1f600}\n"),
            (&[0xc0, 0xaf], "\u{fffd}\u{fffd}"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(
                decode_execution_output_buffer(bytes, None),
                expected,
                "{bytes:?}"
            );
        }
        assert_eq!(
            resolve_legacy_execution_output_encoding("linux", &EnvRecord::new()),
            None
        );
    }

    #[test]
    fn the_text_environment_equals_the_original() {
        let env = |pairs: &[(&str, &str)]| -> EnvRecord {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let mut c_locale = env(&[("LANG", "C"), ("LC_ALL", "POSIX")]);
        apply_execution_text_env(&mut c_locale, "linux");
        assert_eq!(
            c_locale,
            env(&[
                ("LANG", "C.UTF-8"),
                ("LC_ALL", "C.UTF-8"),
                ("LC_CTYPE", "C.UTF-8"),
                ("PYTHONIOENCODING", "utf-8"),
                ("PYTHONUTF8", "1"),
            ])
        );
        let mut inherited = env(&[("LANG", "de_DE.UTF-8"), ("LC_CTYPE", "")]);
        apply_execution_text_env(&mut inherited, "linux");
        assert_eq!(inherited["LC_CTYPE"], "de_DE.UTF-8");
        assert!(!inherited.contains_key("LC_ALL"));
        let mut darwin = EnvRecord::new();
        apply_execution_text_env(&mut darwin, "darwin");
        assert_eq!(darwin["LANG"], "en_US.UTF-8");
    }

    #[test]
    fn a_split_character_waits_for_its_next_chunk() {
        let mut decoder = create_execution_output_stream_decoder(None);
        assert_eq!(decoder.write(&[0xc3]), "");
        assert_eq!(decoder.write(&[0xa9, 0x21]), "\u{e9}!");
    }
}

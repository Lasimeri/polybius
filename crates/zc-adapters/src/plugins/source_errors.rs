//! Port of `apps/zcode-cli/packages/adapters/src/plugins/source-errors.ts`: the errors of plugin
//! sources and the redaction of credentials in them.
//!
//! Difference: the files of this directory throw `Error` and six classes derived from it. Here
//! they are one type, [`PluginError`], whose [`PluginErrorKind`] says which class it is; the
//! classes the other files declare (`PluginZipDownloadError`, `GitHubArchiveRequiresGitError`,
//! the two `Unsupported...SourceError`) are its kinds.

use std::io;
use std::sync::OnceLock;

use zc_contracts::plugins::index::PluginDiagnosticCode;
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;
use zc_regex::JsRegex;

/// The class of a [`PluginError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginErrorKind {
    /// A plain `Error`.
    Error,
    /// The operation was cancelled (`Plugin operation cancelled`).
    Cancelled,
    /// A failed file system call or a program that could not be started: node's `error.code`.
    System {
        /// `ENOENT`, `EACCES`, ...
        code: String,
    },
    /// A program that ended with a failure (`execFile`'s error with its two outputs).
    CommandFailed {
        /// The standard output.
        stdout: String,
        /// The standard error.
        stderr: String,
    },
    /// `PluginSourceMaterializationError`.
    SourceMaterialization {
        /// The code of the diagnostic.
        diagnostic_code: PluginDiagnosticCode,
    },
    /// `PluginZipDownloadError`.
    ZipDownload {
        /// The HTTP status.
        status: Option<u16>,
        /// The address.
        url: String,
    },
    /// `GitHubArchiveRequiresGitError`.
    GitHubArchiveRequiresGit {
        /// Why the archive is not enough.
        reason: String,
    },
    /// `UnsupportedMarketplaceSourceError`.
    UnsupportedMarketplaceSource,
    /// `UnsupportedPluginSourceError`.
    UnsupportedPluginSource,
}

/// An error of the plugin files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginError {
    /// The class.
    pub kind: PluginErrorKind,
    /// `error.message`.
    pub message: String,
    /// `error.cause`.
    pub cause: Option<Box<PluginError>>,
}

impl PluginError {
    /// `new Error(message)`.
    pub fn new(message: impl Into<String>) -> PluginError {
        PluginError::of_kind(PluginErrorKind::Error, message)
    }

    /// An error of `kind`.
    pub fn of_kind(kind: PluginErrorKind, message: impl Into<String>) -> PluginError {
        PluginError {
            kind,
            message: message.into(),
            cause: None,
        }
    }

    /// The same error with a cause.
    pub fn with_cause(mut self, cause: PluginError) -> PluginError {
        self.cause = Some(Box::new(cause));
        self
    }

    /// The error of a cancelled operation.
    pub fn cancelled() -> PluginError {
        PluginError::of_kind(PluginErrorKind::Cancelled, "Plugin operation cancelled")
    }

    /// The error node throws for a failed file system call: `ENOENT: no such file or directory,
    /// open '<path>'`.
    pub fn system(error: &io::Error, syscall: &str, path: &str) -> PluginError {
        let Some(code) = zc_libs::fsx::io_error_code(error) else {
            return PluginError::new(format!("{error}, {syscall} '{path}'"));
        };
        let message = match (code, syscall) {
            // Opening a directory succeeds in node; the read fails, without a path.
            ("EISDIR", "open") => "EISDIR: illegal operation on a directory, read".to_string(),
            _ => format!("{code}: {}, {syscall} '{path}'", description(code)),
        };
        PluginError::of_kind(
            PluginErrorKind::System {
                code: code.to_string(),
            },
            message,
        )
    }

    /// node's `error.code`.
    pub fn code(&self) -> Option<&str> {
        match &self.kind {
            PluginErrorKind::System { code } => Some(code),
            _ => None,
        }
    }

    /// Whether the operation was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.kind == PluginErrorKind::Cancelled
    }
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PluginError {}

/// libuv's text of an error code.
fn description(code: &str) -> &'static str {
    match code {
        "ENOENT" => "no such file or directory",
        "EACCES" => "permission denied",
        "EEXIST" => "file already exists",
        "ENOTDIR" => "not a directory",
        "EISDIR" => "illegal operation on a directory",
        "ENOTEMPTY" => "directory not empty",
        "ENOSPC" => "no space left on device",
        "EPERM" => "operation not permitted",
        "EBUSY" => "resource busy or locked",
        "EXDEV" => "cross-device link not permitted",
        "EROFS" => "read-only file system",
        "EINVAL" => "invalid argument",
        _ => "unknown error",
    }
}

/// The error of a source that needs git on a machine without it.
pub fn create_git_unavailable_error(source: &str, reason: Option<&str>) -> PluginError {
    let safe_source = redact_plugin_source(source);
    let reason_suffix = match reason.filter(|reason| !reason.is_empty()) {
        Some(reason) => format!(" ({})", redact_plugin_diagnostic_text(reason)),
        None => String::new(),
    };
    PluginError::of_kind(
        PluginErrorKind::SourceMaterialization {
            diagnostic_code: PluginDiagnosticCode::PluginGitUnavailable,
        },
        format!(
            "System Git is required for plugin source {safe_source}{reason_suffix}, but git is \
             unavailable on this Agent Host. Install Git on the Agent Host, or use a public GitHub \
             HTTPS or verified ZIP source."
        ),
    )
}

/// The error of a public GitHub archive that could not be fetched.
pub fn create_archive_fetch_error(source: &str, cause: &PluginError) -> PluginError {
    let safe_source = redact_plugin_source(source);
    let detail = redact_plugin_diagnostic_text(&cause.message);
    PluginError::of_kind(
        PluginErrorKind::SourceMaterialization {
            diagnostic_code: PluginDiagnosticCode::PluginArchiveFetchFailed,
        },
        format!(
            "Failed to materialize public GitHub plugin source archive {safe_source}: {detail}"
        ),
    )
    .with_cause(PluginError::new(detail))
}

/// The source without the user part of its address. Errors of the materialization are stored and
/// shown in user interfaces, so credentials are removed where the diagnostic is made and every
/// reader shares one rule.
pub fn redact_plugin_source(source: &str) -> String {
    static SCP_WITH_PASSWORD: OnceLock<JsRegex> = OnceLock::new();
    let trimmed = source.trim_matches(is_js_whitespace);
    if let Ok(mut url) = Url::parse(trimmed) {
        // The setters of an address without a host change nothing.
        if !url.username().is_empty() || !url.password().is_empty() {
            url.set_credentials("", "");
        }
        return url.href();
    }
    let pattern = SCP_WITH_PASSWORD.get_or_init(|| {
        JsRegex::new(r"^[^\s:@]+:[^\s@]+@", "u").expect("the scp source pattern is valid")
    });
    if pattern.is_match(trimmed) {
        return "configured Git source".to_string();
    }
    trimmed.to_string()
}

fn redact_plugin_diagnostic_text(text: &str) -> String {
    static ADDRESS: OnceLock<JsRegex> = OnceLock::new();
    static SCP_WITH_PASSWORD: OnceLock<JsRegex> = OnceLock::new();
    let address = ADDRESS.get_or_init(|| {
        JsRegex::new(r#"\b[a-z][a-z\d+.-]*:\/\/[^\s"'<>()[\]{}]+"#, "giu")
            .expect("the address pattern is valid")
    });
    let scp = SCP_WITH_PASSWORD.get_or_init(|| {
        JsRegex::new(r"\b[^\s:@]+:[^\s@]+@[^\s]+", "gu").expect("the scp text pattern is valid")
    });
    let redacted = replace_matches(address, text, redact_plugin_source);
    replace_matches(scp, &redacted, |_| "configured Git source".to_string())
}

/// `text.replace(regex, replacement)` for a global expression.
fn replace_matches(regex: &JsRegex, text: &str, replacement: impl Fn(&str) -> String) -> String {
    let mut result = String::with_capacity(text.len());
    let mut last = 0;
    for found in regex.find_iter(text) {
        result.push_str(&text[last..found.start()]);
        result.push_str(&replacement(found.as_str()));
        last = found.end();
    }
    result.push_str(&text[last..]);
    result
}

/// The diagnostic code an error of the materialization carries.
pub fn get_plugin_source_diagnostic_code(error: &PluginError) -> Option<PluginDiagnosticCode> {
    match &error.kind {
        PluginErrorKind::SourceMaterialization { diagnostic_code } => Some(*diagnostic_code),
        _ => None,
    }
}

/// Whether a program could not be started because it does not exist.
pub fn is_command_unavailable_error(error: &PluginError) -> bool {
    error.code() == Some("ENOENT")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::rows;

    #[test]
    fn sources_are_redacted_as_the_original_redacts_them() {
        for (input, expected) in rows("redactPluginSource", 13) {
            let source = input.as_str().expect("a source");
            assert_eq!(json!(redact_plugin_source(source)), expected, "{input}");
        }
    }

    #[test]
    fn source_errors_carry_the_original_texts_and_codes() {
        for (input, expected) in rows("createGitUnavailableError", 6) {
            let error = create_git_unavailable_error(
                input[0].as_str().expect("a source"),
                input[1].as_str(),
            );
            assert_eq!(json!(error.message), expected[0], "{input}");
            let code = get_plugin_source_diagnostic_code(&error);
            assert_eq!(json!(code), expected[2]);
        }
        for (input, expected) in rows("createArchiveFetchError", 6) {
            let cause = PluginError::new(input[1].as_str().expect("a message"));
            let error = create_archive_fetch_error(input[0].as_str().expect("a source"), &cause);
            assert_eq!(json!(error.message), expected[0], "{input}");
            let code = get_plugin_source_diagnostic_code(&error);
            assert_eq!(json!(code), expected[2]);
            assert_eq!(json!(error.cause.expect("a cause").message), expected[3]);
        }
        assert_eq!(
            get_plugin_source_diagnostic_code(&PluginError::new("x")),
            None
        );
    }
}

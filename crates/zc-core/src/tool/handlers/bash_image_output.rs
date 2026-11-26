//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-image-output.ts`: a Bash command
//! whose stdout is an image `data:` URL is shown to the model as an image.
//!
//! Difference from the TypeScript: the tool execution context has no image processor port yet
//! (`crate::tool::types` adds context ports with the first tool that needs them), which is the
//! original's own branch `if (!context.imageProcessorPort) return { stdout: parsed.dataUrl }`.
//! The resize branch and its helpers (`fallbackValidImageDataUrl`,
//! `shouldFallbackToOriginalImage`, `createToolTrace`) come with that port; until then the
//! context is not a parameter.

use zc_contracts::model::image_media::{ParseImageDataUrlOptions, parse_image_data_url};

use super::bash_semantics::strip_claude_code_hint_lines;

const MAX_IMAGE_FILE_BYTES: u64 = 20 * 1024 * 1024;

/// Where the stdout of a command is: inline, and in an artifact file when it was persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BashImageSource<'a> {
    /// The artifact file holding the whole stdout.
    pub artifact_path: Option<&'a str>,
    /// Its size, when known.
    pub artifact_size: Option<i64>,
    /// The inline stdout.
    pub inline: &'a str,
}

/// The stdout to show instead: a normalised image `data:` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedBashImageOutput {
    /// The `data:` URL.
    pub stdout: String,
}

/// The image the stdout holds, or `None` when it is not an image `data:` URL.
pub fn prepare_bash_image_output(stdout: &BashImageSource<'_>) -> Option<PreparedBashImageOutput> {
    let source = strip_claude_code_hint_lines(&read_bash_image_source(stdout));
    let parsed = parse_image_data_url(&source, ParseImageDataUrlOptions::default())?;
    Some(PreparedBashImageOutput {
        stdout: parsed.data_url,
    })
}

fn read_bash_image_source(stdout: &BashImageSource<'_>) -> String {
    let Some(path) = stdout.artifact_path else {
        return stdout.inline.to_string();
    };
    let size = match stdout.artifact_size {
        Some(size) => u64::try_from(size).unwrap_or(0),
        None => match std::fs::metadata(path) {
            Ok(metadata) => metadata.len(),
            // Image detection is a provider-visible extra; a missing artifact falls back to the
            // inline output and keeps the Bash result as it is.
            Err(_) => return stdout.inline.to_string(),
        },
    };
    if size > MAX_IMAGE_FILE_BYTES {
        return stdout.inline.to_string();
    }
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => stdout.inline.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_URL: &str = "data:image/png;base64,iVBORw0KGgo=";

    #[test]
    fn an_image_data_url_becomes_the_stdout_and_text_does_not() {
        let inline = |text: &'static str| BashImageSource {
            artifact_path: None,
            artifact_size: None,
            inline: text,
        };
        assert_eq!(
            prepare_bash_image_output(&inline("  data:image/PNG;base64,iVBORw0KGgo=\n")),
            Some(PreparedBashImageOutput {
                stdout: PNG_URL.to_string()
            })
        );
        assert_eq!(prepare_bash_image_output(&inline("not an image")), None);
        let missing = BashImageSource {
            artifact_path: Some("/nonexistent-polybius-dir/out.log"),
            artifact_size: None,
            inline: PNG_URL,
        };
        assert_eq!(
            prepare_bash_image_output(&missing).map(|image| image.stdout),
            Some(PNG_URL.to_string())
        );
        let too_big = BashImageSource {
            artifact_path: Some("/nonexistent-polybius-dir/out.log"),
            artifact_size: Some(30 * 1024 * 1024),
            inline: "text",
        };
        assert_eq!(prepare_bash_image_output(&too_big), None);
    }
}

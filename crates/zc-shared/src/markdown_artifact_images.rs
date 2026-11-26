//! Port of `packages/shared/src/markdown-artifact-images.ts`: `zcode-artifact://` image
//! references in Markdown, outside fenced code.

use std::sync::LazyLock;

use zc_json::number::is_js_whitespace;
use zc_net::url::{decode_uri_component, encode_uri_component};
use zc_regex::JsRegex;

const ARTIFACT_IMAGE_RENDER_PREFIX: &str = "/__zcode_artifact_image__/";

static FENCE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^( {0,3})(`{3,}|~{3,})(.*)$", "u").expect("FENCE_PATTERN is a valid pattern")
});

static ARTIFACT_IMAGE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r#"!\[[^\]\n]*\]\(\s*(?:<)?(zcode-artifact:\/\/[^\s)>]+)(?:>)?(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\s*\)"#,
        "gu",
    )
    .expect("ARTIFACT_IMAGE_PATTERN is a valid pattern")
});

fn map_outside_markdown_fences(
    markdown: &str,
    mut transform: impl FnMut(&str) -> String,
) -> String {
    let mut active_marker: Option<char> = None;
    let mut active_length = 0usize;
    markdown
        .split('\n')
        .map(|line| {
            if let Some(fence) = FENCE_PATTERN.captures(line)
                && let Some(run) = fence.get(2).map(|m| m.as_str())
                && !run.is_empty()
            {
                let marker = run.chars().next().unwrap_or('`');
                let suffix = fence.get(3).map(|m| m.as_str()).unwrap_or("");
                if active_marker == Some(marker)
                    && run.len() >= active_length
                    && suffix.trim_matches(is_js_whitespace).is_empty()
                {
                    active_marker = None;
                    active_length = 0;
                } else if active_marker.is_none() && (marker == '~' || !suffix.contains('`')) {
                    active_marker = Some(marker);
                    active_length = run.len();
                }
                return line.to_owned();
            }
            if active_marker.is_some() {
                line.to_owned()
            } else {
                transform(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The distinct artifact image references of `markdown`, in order of first appearance.
pub fn extract_markdown_artifact_image_refs(markdown: &str) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    map_outside_markdown_fences(markdown, |line| {
        for captures in ARTIFACT_IMAGE_PATTERN.captures_iter(line) {
            if let Some(found) = captures.get(1).map(|m| m.as_str().to_owned())
                && !found.is_empty()
                && !refs.contains(&found)
            {
                refs.push(found);
            }
        }
        line.to_owned()
    });
    refs
}

/// Rewrites artifact image destinations to the relative render source the renderer serves.
pub fn rewrite_markdown_artifact_image_sources(markdown: &str) -> String {
    map_outside_markdown_fences(markdown, |line| {
        ARTIFACT_IMAGE_PATTERN.replace_with(line, |captures| {
            let image = captures.whole().as_str();
            let reference = captures.get(1).map(|m| m.as_str()).unwrap_or("");
            image.replacen(
                reference,
                &format!(
                    "{ARTIFACT_IMAGE_RENDER_PREFIX}{}",
                    encode_uri_component(reference)
                ),
                1,
            )
        })
    })
}

/// The artifact reference behind a rewritten render source, or `None`.
pub fn decode_markdown_artifact_image_source(source: &str) -> Option<String> {
    let encoded = source.strip_prefix(ARTIFACT_IMAGE_RENDER_PREFIX)?;
    let reference = decode_uri_component(encoded)?;
    reference
        .starts_with("zcode-artifact://")
        .then_some(reference)
}

#[cfg(test)]
mod tests {
    use super::*;

    // From test/markdownArtifactImages.test.ts.
    #[test]
    fn extracts_only_image_destinations_without_duplicates() {
        let markdown = [
            "![first](zcode-artifact://session/a)",
            "[download](zcode-artifact://session/not-an-image)",
            "![again](<zcode-artifact://session/a> \"preview\")",
            "![second](zcode-artifact://session/b 'title')",
        ]
        .join("\n");
        assert_eq!(
            extract_markdown_artifact_image_refs(&markdown),
            vec![
                "zcode-artifact://session/a".to_owned(),
                "zcode-artifact://session/b".to_owned()
            ]
        );
    }

    #[test]
    fn ignores_images_inside_fenced_code() {
        assert_eq!(
            extract_markdown_artifact_image_refs(
                "```md\n![secret](zcode-artifact://session/secret)\n```\n![ok](zcode-artifact://session/ok)"
            ),
            vec!["zcode-artifact://session/ok".to_owned()]
        );
    }

    #[test]
    fn rewrites_to_a_relative_source_that_decodes_back() {
        let rewritten = rewrite_markdown_artifact_image_sources(
            "before ![shot](zcode-artifact://session/shot-1) after",
        );
        assert!(!rewritten.contains("zcode-artifact://"));
        assert_eq!(
            rewritten,
            "before ![shot](/__zcode_artifact_image__/zcode-artifact%3A%2F%2Fsession%2Fshot-1) after"
        );
        let source = "/__zcode_artifact_image__/zcode-artifact%3A%2F%2Fsession%2Fshot-1";
        assert_eq!(
            decode_markdown_artifact_image_source(source).as_deref(),
            Some("zcode-artifact://session/shot-1")
        );
        assert_eq!(
            decode_markdown_artifact_image_source("/__zcode_artifact_image__/%E0"),
            None
        );
        assert_eq!(
            decode_markdown_artifact_image_source("/__zcode_artifact_image__/https%3A%2F%2Fx"),
            None
        );
    }

    #[test]
    fn leaves_normal_images_links_and_fences_unchanged() {
        let markdown = [
            "![web](https://example.com/image.png)",
            "[artifact](zcode-artifact://session/file)",
            "```md",
            "![example](zcode-artifact://session/example)",
            "```",
        ]
        .join("\n");
        assert_eq!(rewrite_markdown_artifact_image_sources(&markdown), markdown);
    }
}

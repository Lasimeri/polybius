//! Port of `packages/shared/src/execution-output-preview.ts`: the bounded Bash output shared by
//! both ends.

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{boolean, number, object, string};

const OUTPUT_PREVIEW_MAX_CHARACTERS: usize = 4096;

/// The bounded Bash output both ends share; it holds no replayable transport recovery state.
pub fn execution_output_preview_schema() -> Schema {
    object([
        ("text", string().max(OUTPUT_PREVIEW_MAX_CHARACTERS)),
        ("fullText", string().max(OUTPUT_PREVIEW_MAX_CHARACTERS)),
        ("totalLines", number().int().nonnegative()),
        ("totalBytes", number().int().nonnegative()),
        ("linesEstimated", boolean()),
    ])
    .strict()
}

/// The type of [`execution_output_preview_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionOutputPreview {
    /// The preview text.
    pub text: String,
    /// The full text, bounded as well.
    pub full_text: String,
    /// The number of lines of the whole output.
    pub total_lines: u64,
    /// The number of bytes of the whole output.
    pub total_bytes: u64,
    /// Whether `total_lines` is an estimate.
    pub lines_estimated: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_and_rejects_extra_keys_and_long_text() {
        let value = json!({
            "text": "a", "fullText": "ab", "totalLines": 2, "totalBytes": 3,
            "linesEstimated": false
        });
        let schema = execution_output_preview_schema();
        let parsed = schema.parse(&value).expect("accepted");
        let typed: ExecutionOutputPreview =
            zc_schema::typed::from_value(parsed).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
        let mut extra = value.clone();
        extra["offset"] = json!(0);
        assert!(!schema.safe_parse(&extra).success);
        let mut long = value;
        long["text"] = json!("x".repeat(4097));
        assert!(!schema.safe_parse(&long).success);
    }
}

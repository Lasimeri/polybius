//! Port of `packages/shared/src/bash-output-display.ts`: the bounded display of a Bash result.
//!
//! The TypeScript exports only the schema; [`BashOutputDisplay`] is the type it infers. The
//! literal `kind` is the one-variant enum [`BashOutputDisplayKind`], so serde checks it and the
//! struct can sit inside a union whose tag is `kind`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, boolean, literal, object, string};

/// The raw Bash file never enters the protocol; only a bounded head and the real facts about
/// truncation and file retention are passed.
pub fn bash_output_display_schema() -> Schema {
    object([
        ("kind", literal("bash_output")),
        ("output", string().max(150_000)),
        ("truncated", boolean()),
        ("outputPath", string().min(1).max(32_768).optional()),
    ])
    .strict()
}

/// The literal `kind` of [`BashOutputDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BashOutputDisplayKind {
    /// `"bash_output"`
    #[default]
    #[serde(rename = "bash_output")]
    BashOutput,
}

/// The type inferred from [`bash_output_display_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashOutputDisplay {
    /// Always `"bash_output"`.
    pub kind: BashOutputDisplayKind,
    /// The bounded head of the output.
    pub output: String,
    /// Whether the output was cut.
    pub truncated: bool,
    /// The file that keeps the full output, when one was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // The display value of test/bashOutputDisplay.test.ts.
    #[test]
    fn round_trips_the_display_of_the_protocol_test() {
        let value = json!({
            "kind": "bash_output",
            "output": "head",
            "truncated": true,
            "outputPath": "C:\\中文 空格\\output.log"
        });
        let parsed = bash_output_display_schema().parse(&value).expect("valid");
        let typed: BashOutputDisplay =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            typed.output_path.as_deref(),
            Some("C:\\中文 空格\\output.log")
        );
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }

    #[test]
    fn enforces_bounds_kind_and_strictness() {
        let schema = bash_output_display_schema();
        let long = "x".repeat(150_001);
        let rejected = [
            json!({"kind": "bash_output", "output": long, "truncated": true}),
            json!({"kind": "bash_output", "output": "", "truncated": false, "outputPath": ""}),
            json!({"kind": "bash_output", "output": "", "truncated": false, "extra": 1}),
            json!({"kind": "other", "output": "", "truncated": false}),
        ];
        for value in rejected {
            assert!(!schema.safe_parse(&value).success, "{value}");
        }
        assert!(
            serde_json::from_value::<BashOutputDisplay>(
                json!({"kind": "other", "output": "", "truncated": false})
            )
            .is_err()
        );
    }
}

//! Port of `packages/shared/src/zcode-protocol-v4/submission.ts`: the agent modes a composer
//! submission can carry.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_};

/// The agent modes the composer can submit explicitly; `auto` is an internal runtime state and
/// never enters a user submission.
pub fn submission_mode_schema() -> Schema {
    enum_(&["build", "edit", "plan", "yolo", "guarded"])
}

/// The type inferred from [`submission_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubmissionMode {
    /// `"build"`
    Build,
    /// `"edit"`
    Edit,
    /// `"plan"`
    Plan,
    /// `"yolo"`
    Yolo,
    /// `"guarded"`
    Guarded,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/guardedMode.test.ts: the submission mode contract.
    #[test]
    fn accepts_guarded_and_edit_and_rejects_unknown() {
        assert_eq!(
            submission_mode_schema()
                .parse(&json!("guarded"))
                .expect("valid"),
            json!("guarded")
        );
        assert!(
            !submission_mode_schema()
                .safe_parse(&json!("unknown"))
                .success
        );
        assert_eq!(
            submission_mode_schema()
                .parse(&json!("edit"))
                .expect("valid"),
            json!("edit")
        );
    }

    #[test]
    fn round_trips_every_mode() {
        let cases = [
            ("build", SubmissionMode::Build),
            ("edit", SubmissionMode::Edit),
            ("plan", SubmissionMode::Plan),
            ("yolo", SubmissionMode::Yolo),
            ("guarded", SubmissionMode::Guarded),
        ];
        for (text, mode) in cases {
            let parsed = submission_mode_schema().parse(&json!(text)).expect("valid");
            let typed: SubmissionMode =
                zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
            assert_eq!(typed, mode);
            assert_eq!(serde_json::to_value(typed).expect("serializes"), parsed);
        }
    }
}

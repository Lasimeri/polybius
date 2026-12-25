//! Port of `packages/services/src/skill-sync/skillSyncErrors.ts` (20 lines): the error of a skill's
//! sync that is too large.
//!
//! It carries a stable code and its numbers as data, so that a screen can say in its own words
//! which of the three steps met the limit, without reading the text.
//!
//! Proven by the 4 `size-limit` rows of lanes/t26/group_e_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::fmt;

use zc_shared::skill_sync::{SKILL_SYNC_SIZE_LIMIT_ERROR_CODE, SkillSyncSizeLimitErrorData};

/// A skill's content or archive is larger than allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSyncSizeLimitError {
    /// The two sizes and the step that met the limit.
    pub data: SkillSyncSizeLimitErrorData,
}

impl SkillSyncSizeLimitError {
    /// The error's name.
    pub const NAME: &'static str = "SkillSyncSizeLimitError";
    /// The error's code.
    pub const CODE: &'static str = SKILL_SYNC_SIZE_LIMIT_ERROR_CODE;
}

impl fmt::Display for SkillSyncSizeLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use zc_shared::skill_sync::SkillSyncSizeLimitPhase as Phase;
        let phase = match self.data.phase {
            Phase::SelectedContent => "selected-content",
            Phase::Archive => "archive",
            Phase::ExtractedContent => "extracted-content",
        };
        write!(
            f,
            "skill sync size limit exceeded: {}/{} ({phase})",
            self.data.actual_bytes, self.data.max_bytes
        )
    }
}

impl std::error::Error for SkillSyncSizeLimitError {}

/// The error for `data`.
pub fn create_skill_sync_size_limit_error(
    data: SkillSyncSizeLimitErrorData,
) -> SkillSyncSizeLimitError {
    SkillSyncSizeLimitError { data }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_error_is_that_of_the_rows() {
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == "size-limit")
            .collect();
        assert_eq!(rows.len(), 4);
        for row in &rows {
            let data: SkillSyncSizeLimitErrorData =
                serde_json::from_value(row["data"].clone()).expect("the data of a row");
            let error = create_skill_sync_size_limit_error(data.clone());
            assert_eq!(row["message"], error.to_string(), "{row}");
            assert_eq!(row["name"], SkillSyncSizeLimitError::NAME, "{row}");
            assert_eq!(row["code"], SkillSyncSizeLimitError::CODE, "{row}");
            assert_eq!(data, error.data, "{row}");
        }
    }
}

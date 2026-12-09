//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-analysis.ts`
//! (23 lines): `analyzeScript`, the shared single-slot memoised entry to the workflow script
//! analyzer. The approval gate analyses the script before execution and the handler analyses it
//! again after, so one approved call would compile the TypeScript program twice; a single slot
//! keyed by the script text folds that pair into one compilation. It is deliberately not a
//! general cache.
//!
//! Differences: the module-level `let lastAnalysis` is a process-wide `Mutex` slot.
//! `analyzeWorkflowScript` and `AnalyzeResult` belong to `@zcode/dynamic-workflow`, whose
//! analyzer stays JavaScript (docs/PORTING.md section 7) and has no Rust host surface yet, so
//! the memo is gated until one exists.

// WAITS ON: zc_dwf (`AnalyzeResult` and a host surface for `analyzeWorkflowScript`; see
// lanes/t14/REQUESTS.md).
#[cfg(any())]
mod unverified {
    use std::sync::Mutex;

    use zc_dwf::{AnalyzeResult, analyze_workflow_script};

    static LAST_ANALYSIS: Mutex<Option<(String, AnalyzeResult)>> = Mutex::new(None);

    /// `analyzeScript(script)`: compile and analyse a workflow script; an immediately repeated
    /// call hits the memo slot.
    pub fn analyze_script(script: &str) -> AnalyzeResult {
        let mut slot = LAST_ANALYSIS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((last_script, result)) = slot.as_ref()
            && last_script == script
        {
            return result.clone();
        }
        let result = analyze_workflow_script(script);
        *slot = Some((script.to_string(), result.clone()));
        result
    }
}
#[cfg(any())]
pub use unverified::*;

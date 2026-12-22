//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-analysis.ts`
//! (23 lines): `analyzeScript`, the shared single-slot memoised entry to the workflow script
//! analyzer. The approval gate analyses the script before execution and the handler analyses it
//! again after, so one approved call would compile the TypeScript program twice; a single slot
//! keyed by the script text folds that pair into one compilation. It is deliberately not a
//! general cache.
//!
//! Differences: the module-level `let lastAnalysis` is a process-wide `Mutex` slot. The
//! analyzer stays JavaScript and is reached through `zc_dwf::analyze_workflow_script` (ruling
//! R-T14-1), so `analyze_script` returns its `Result`: `Err(WorkflowHostUnavailable)` when no
//! analyzer is installed (nothing is memoised then). Each caller turns that into the failure its
//! own tool gives when workflow execution is not available in the session.

use std::sync::Mutex;

use zc_dwf::{AnalyzeResult, WorkflowHostUnavailable, analyze_workflow_script};

static LAST_ANALYSIS: Mutex<Option<(String, AnalyzeResult)>> = Mutex::new(None);

/// `analyzeScript(script)`: compile and analyse a workflow script; an immediately repeated call
/// hits the memo slot.
pub fn analyze_script(script: &str) -> Result<AnalyzeResult, WorkflowHostUnavailable> {
    let mut slot = LAST_ANALYSIS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((last_script, result)) = slot.as_ref()
        && last_script == script
    {
        return Ok(result.clone());
    }
    let result = analyze_workflow_script(script)?;
    *slot = Some((script.to_string(), result.clone()));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_dwf::{ANALYZE_PROBE_ANSWERS, install_scripted_workflow_script_analyzer};

    #[test]
    fn analyze_script_answers_the_analyzer_and_memoises_one_slot() {
        let (script, _) = ANALYZE_PROBE_ANSWERS[1];
        {
            let _guard = install_scripted_workflow_script_analyzer(None);
            assert_eq!(
                analyze_script("no analyzer here"),
                Err(WorkflowHostUnavailable)
            );
        }
        let _guard = install_scripted_workflow_script_analyzer(Some(&ANALYZE_PROBE_ANSWERS));
        let first = analyze_script(script).expect("installed");
        assert!(first.ok);
        assert_eq!(analyze_script(script).expect("memo"), first);
    }
}

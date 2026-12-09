//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-analysis-display.ts`
//! (46 lines): the bounded display graph of an analysis and the `create_workflow` display of an
//! analysis (confirmation window, launch-turn metadata).
//!
//! Differences: none in the statements; both functions take the analyzer's `AnalyzeResult`,
//! which has no Rust surface yet, so the file body is gated (lanes/t14/REQUESTS.md R1).

// WAITS ON: zc_dwf (`AnalyzeResult`) and
// crate::tool::handlers::create_workflow_graph_bounds::bound_causality_graph (this lane).
#[cfg(any())]
mod unverified {
    use serde_json::{Map, Value};
    use zc_contracts::tools::create_workflow::{
        CREATE_WORKFLOW_TOOL_NAME, CreateWorkflowCausalityGraph,
    };
    use zc_dwf::AnalyzeResult;

    use crate::tool::executor::create_workflow_display::create_create_workflow_display;
    use crate::tool::handlers::create_workflow_graph_bounds::bound_causality_graph;
    use crate::tool::types::ToolResultDisplayPayload;

    /// `boundGraphOfAnalysis(analysis)`: absent when not even one site was analysed.
    pub fn bound_graph_of_analysis(
        analysis: &AnalyzeResult,
    ) -> Option<CreateWorkflowCausalityGraph> {
        let causality = analysis.causality.as_ref()?;
        Some(bound_causality_graph(
            causality,
            analysis.flow.as_ref(),
            analysis.handoff.as_ref(),
        ))
    }

    /// `displayOfAnalysis(analysis, toolName)`.
    pub fn display_of_analysis(
        analysis: &AnalyzeResult,
        tool_name: Option<&str>,
    ) -> Option<ToolResultDisplayPayload> {
        let tool_name = tool_name.unwrap_or(CREATE_WORKFLOW_TOOL_NAME);
        let causality_graph = bound_graph_of_analysis(analysis);
        let mut output = Map::new();
        output.insert(
            "diagnostics".to_string(),
            serde_json::to_value(&analysis.diagnostics).unwrap_or(Value::Array(Vec::new())),
        );
        output.insert("ok".to_string(), Value::Bool(analysis.ok));
        output.insert("response".to_string(), Value::String(String::new()));
        if let Some(causality_graph) = causality_graph
            && let Ok(graph) = serde_json::to_value(causality_graph)
        {
            output.insert("causalityGraph".to_string(), graph);
        }
        create_create_workflow_display(tool_name, &Value::Object(output))
    }
}
#[cfg(any())]
pub use unverified::*;

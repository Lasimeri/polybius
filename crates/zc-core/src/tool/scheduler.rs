//! Port of `apps/zcode-cli/packages/core/src/tool/scheduler.ts` (245 lines): the scheduler that
//! orders a batch of tool calls by their dependencies and groups the ones that may run in
//! parallel.
//!
//! Mapping: the JavaScript `Map`s whose order is visible (`itemsMap`, `remaining`, `inDegree`)
//! are insertion-ordered vectors with the `Map` semantics (setting an existing key keeps its
//! position and replaces its value); the module's `defaultToolScheduler` instance is created
//! once on first use. `ToolSchedulerOptions` is internal in the original; it is public here
//! because the public constructor takes it. `itemsMap` sits behind a mutex so that one shared
//! scheduler can be used through `&self`, as the original's single instance is. A thrown
//! `CoreError` is `Err(Box<CoreError>)` (boxed because the error is large).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::shared::ToolCallId;
use zc_contracts::model::index::ModelToolSideEffectScope;

/// `ToolSchedule`: the scheduled order of a batch of tool calls.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchedule {
    /// The items, in the order of the input.
    pub items: Vec<ToolScheduleItem>,
    /// The groups, in execution order; the calls of one group may run in parallel.
    pub parallel_groups: Vec<Vec<ToolCallId>>,
    /// The groups flattened.
    pub execution_order: Vec<ToolCallId>,
}

/// `ToolScheduleItem`: one scheduled tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolScheduleItem {
    /// The call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The calls it depends on.
    pub dependencies: Vec<ToolCallId>,
    /// Whether it may run in parallel.
    pub can_run_parallel: bool,
    /// Whether the tool only reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether the tool destroys data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether the tool is safe to run concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_safe: Option<bool>,
    /// What the tool may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
}

/// `ToolDependency`: a tool call with the calls it depends on and its safety metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDependency {
    /// The call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The calls it depends on.
    pub depends_on: Vec<ToolCallId>,
    /// Whether the tool only reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether the tool destroys data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether the tool is safe to run concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_safe: Option<bool>,
    /// What the tool may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
}

/// `ToolSchedulerOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolSchedulerOptions {
    /// The largest parallel group.
    pub max_concurrency: Option<usize>,
    /// The tools that only read when their call carries no metadata.
    pub read_only_tools: Option<HashSet<String>>,
}

const DEFAULT_MAX_CONCURRENCY: usize = 10;

/// `ToolScheduler`.
#[derive(Debug)]
pub struct ToolScheduler {
    items_map: Mutex<Vec<(ToolCallId, ToolScheduleItem)>>,
    max_concurrency: usize,
    read_only_tools: HashSet<String>,
}

/// `map.set(key, value)` of a JavaScript `Map` held as an insertion-ordered vector.
fn map_set<T>(map: &mut Vec<(String, T)>, key: String, value: T) {
    match map.iter_mut().find(|(existing, _)| *existing == key) {
        Some(entry) => entry.1 = value,
        None => map.push((key, value)),
    }
}

/// `new Map(entries)` held as an insertion-ordered vector.
fn map_from<T>(entries: impl IntoIterator<Item = (String, T)>) -> Vec<(String, T)> {
    let mut map = Vec::new();
    for (key, value) in entries {
        map_set(&mut map, key, value);
    }
    map
}

fn core_error(message: &str, context: Map<String, Value>) -> Box<CoreError> {
    Box::new(create_core_error(
        CoreErrorType::InvalidStateTransition,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

impl ToolScheduler {
    /// `new ToolScheduler(options?)`.
    pub fn new(options: Option<ToolSchedulerOptions>) -> ToolScheduler {
        let options = options.unwrap_or_default();
        ToolScheduler {
            items_map: Mutex::new(Vec::new()),
            max_concurrency: options.max_concurrency.unwrap_or(DEFAULT_MAX_CONCURRENCY),
            read_only_tools: options.read_only_tools.unwrap_or_else(|| {
                READ_ONLY_TOOLS
                    .iter()
                    .map(|tool| tool.to_string())
                    .collect()
            }),
        }
    }

    /// `schedule(tools)`: the items in input order, the parallel groups in execution order;
    /// a dependency cycle (or a dependency on an unknown call) is an
    /// `InvalidStateTransition` error.
    pub fn schedule(&self, tools: &[ToolDependency]) -> Result<ToolSchedule, Box<CoreError>> {
        let items: Vec<ToolScheduleItem> = tools
            .iter()
            .map(|tool| ToolScheduleItem {
                tool_call_id: tool.tool_call_id.clone(),
                tool_name: tool.tool_name.clone(),
                dependencies: tool.depends_on.clone(),
                can_run_parallel: self.can_run_in_parallel(tool),
                read_only: tool.read_only.or_else(|| {
                    tool.tool_name
                        .as_ref()
                        .filter(|name| !name.is_empty())
                        .map(|name| self.read_only_tools.contains(name))
                }),
                destructive: tool.destructive,
                concurrent_safe: tool.concurrent_safe,
                side_effect_scope: tool.side_effect_scope,
            })
            .collect();

        *self.items_map.lock().unwrap_or_else(|p| p.into_inner()) = map_from(
            items
                .iter()
                .map(|item| (item.tool_call_id.clone(), item.clone())),
        );

        let sorted = self.topological_sort(&items)?;
        let groups = self.group_by_parallel(&sorted);
        self.validate_no_cycles(&groups)?;

        let execution_order = groups.iter().flatten().cloned().collect();
        Ok(ToolSchedule {
            items,
            parallel_groups: groups,
            execution_order,
        })
    }

    fn can_run_in_parallel(&self, tool: &ToolDependency) -> bool {
        let has_tool_name = tool.tool_name.as_ref().is_some_and(|name| !name.is_empty());
        let has_safety_metadata = tool.read_only.is_some()
            || tool.destructive.is_some()
            || tool.concurrent_safe.is_some()
            || tool.side_effect_scope.is_some();

        if !has_tool_name && !has_safety_metadata {
            return true;
        }

        let read_only = tool.read_only.unwrap_or_else(|| {
            has_tool_name
                && tool
                    .tool_name
                    .as_ref()
                    .is_some_and(|name| self.read_only_tools.contains(name))
        });
        if tool.destructive == Some(true) {
            return false;
        }
        if tool.concurrent_safe == Some(true) {
            return true;
        }
        if tool.concurrent_safe == Some(false) {
            return false;
        }
        if read_only {
            return true;
        }
        tool.side_effect_scope == Some(ModelToolSideEffectScope::None)
    }

    fn topological_sort(
        &self,
        items: &[ToolScheduleItem],
    ) -> Result<Vec<ToolScheduleItem>, Box<CoreError>> {
        let mut result: Vec<ToolScheduleItem> = Vec::new();
        let mut remaining = map_from(
            items
                .iter()
                .map(|item| (item.tool_call_id.clone(), item.clone())),
        );
        let mut in_degree: Vec<(String, i64)> = Vec::new();

        for item in items {
            map_set(
                &mut in_degree,
                item.tool_call_id.clone(),
                item.dependencies.len() as i64,
            );
        }

        let mut queue: VecDeque<ToolCallId> = items
            .iter()
            .filter(|item| item.dependencies.is_empty())
            .map(|item| item.tool_call_id.clone())
            .collect();

        while let Some(current) = queue.pop_front() {
            let Some(index) = remaining.iter().position(|(key, _)| *key == current) else {
                continue;
            };

            let (_, item) = remaining.remove(index);
            result.push(item);

            for (tool_id, dep_item) in &remaining {
                if dep_item.dependencies.contains(&current) {
                    let new_degree = in_degree
                        .iter()
                        .find(|(key, _)| key == tool_id)
                        .map_or(0, |(_, degree)| *degree)
                        - 1;
                    map_set(&mut in_degree, tool_id.clone(), new_degree);
                    if new_degree == 0 {
                        queue.push_back(tool_id.clone());
                    }
                }
            }
        }

        if !remaining.is_empty() {
            let mut context = Map::new();
            context.insert(
                "remaining".to_string(),
                json!(remaining.iter().map(|(key, _)| key).collect::<Vec<_>>()),
            );
            return Err(core_error(
                "Circular dependency detected in tool scheduling",
                context,
            ));
        }

        Ok(result)
    }

    fn group_by_parallel(&self, items: &[ToolScheduleItem]) -> Vec<Vec<ToolCallId>> {
        if items.is_empty() {
            return Vec::new();
        }

        let mut levels: HashMap<&str, i64> = HashMap::new();
        let mut by_level: BTreeMap<i64, Vec<&ToolScheduleItem>> = BTreeMap::new();

        for item in items {
            let dependency_level = if item.dependencies.is_empty() {
                -1
            } else {
                item.dependencies
                    .iter()
                    .map(|dep| levels.get(dep.as_str()).copied().unwrap_or(0))
                    .max()
                    .unwrap_or(0)
            };
            let level = dependency_level + 1;
            levels.insert(item.tool_call_id.as_str(), level);
            by_level.entry(level).or_default().push(item);
        }

        let mut groups: Vec<Vec<ToolCallId>> = Vec::new();

        for level_items in by_level.values() {
            let mut parallel_group: Vec<ToolCallId> = Vec::new();

            for item in level_items {
                if item.can_run_parallel {
                    // Flush if current group is full
                    if parallel_group.len() >= self.max_concurrency && !parallel_group.is_empty() {
                        groups.push(std::mem::take(&mut parallel_group));
                    }
                    parallel_group.push(item.tool_call_id.clone());
                    continue;
                }

                if !parallel_group.is_empty() {
                    groups.push(std::mem::take(&mut parallel_group));
                }
                groups.push(vec![item.tool_call_id.clone()]);
            }

            if !parallel_group.is_empty() {
                groups.push(parallel_group);
            }
        }

        groups
    }

    fn validate_no_cycles(&self, groups: &[Vec<ToolCallId>]) -> Result<(), Box<CoreError>> {
        let items_map = self.items_map.lock().unwrap_or_else(|p| p.into_inner());
        for group in groups {
            let group_set: HashSet<&str> = group.iter().map(String::as_str).collect();

            for tool_id in group {
                let Some((_, item)) = items_map.iter().find(|(key, _)| key == tool_id) else {
                    continue;
                };

                for dep in &item.dependencies {
                    if group_set.contains(dep.as_str()) {
                        let mut context = Map::new();
                        context.insert("toolId".to_string(), json!(tool_id));
                        context.insert("dependency".to_string(), json!(dep));
                        context.insert("group".to_string(), json!(group));
                        return Err(core_error(
                            &format!(
                                "Circular dependency detected: {tool_id} depends on {dep} in same group"
                            ),
                            context,
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// `READ_ONLY_TOOLS`: the tools that only read when their call carries no metadata.
pub const READ_ONLY_TOOLS: [&str; 9] = [
    "Read",
    "Glob",
    "Grep",
    "WebSearch",
    "WebFetch",
    "TodoRead",
    "TodoWrite",
    "AskUserQuestion",
    "Skill",
];

/// `defaultToolScheduler`: the shared scheduler with the default options.
pub fn default_tool_scheduler() -> &'static ToolScheduler {
    static DEFAULT_TOOL_SCHEDULER: OnceLock<ToolScheduler> = OnceLock::new();
    DEFAULT_TOOL_SCHEDULER.get_or_init(|| ToolScheduler::new(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str, depends_on: &[&str]) -> ToolDependency {
        ToolDependency {
            tool_call_id: id.to_string(),
            depends_on: depends_on.iter().map(|dep| dep.to_string()).collect(),
            ..ToolDependency::default()
        }
    }

    fn tools(value: Value) -> Vec<ToolDependency> {
        serde_json::from_value(value).unwrap()
    }

    fn schedule_json(scheduler: &ToolScheduler, input: &[ToolDependency]) -> String {
        serde_json::to_string(&scheduler.schedule(input).unwrap()).unwrap()
    }

    fn error_json(scheduler: &ToolScheduler, input: &[ToolDependency]) -> String {
        let error = scheduler.schedule(input).unwrap_err();
        serde_json::to_string(&json!({
            "type": error.type_,
            "code": error.code,
            "message": error.message,
            "context": error.context,
            "recoverable": error.recoverable,
            "retryable": error.retryable,
        }))
        .unwrap()
    }

    fn group_lengths(schedule: &ToolSchedule) -> Vec<usize> {
        schedule.parallel_groups.iter().map(Vec::len).collect()
    }

    // tests/scheduler.test.ts, "basic scheduling"; values pinned by
    // lanes/t5/substrate_probe.ts ("# empty", "# cycle").
    #[test]
    fn basic_scheduling() {
        let scheduler = ToolScheduler::new(None);
        assert_eq!(
            schedule_json(&scheduler, &[]),
            r#"{"items":[],"parallelGroups":[],"executionOrder":[]}"#
        );
        assert_eq!(
            scheduler
                .schedule(&[tool("tool_1", &[])])
                .unwrap()
                .items
                .len(),
            1
        );
        assert_eq!(
            error_json(
                &scheduler,
                &[tool("tool_1", &["tool_2"]), tool("tool_2", &["tool_1"])]
            ),
            r#"{"type":"invalid_state_transition","code":"INVALID_STATE_TRANSITION","message":"Circular dependency detected in tool scheduling","context":{"remaining":["tool_1","tool_2"]},"recoverable":false,"retryable":false}"#
        );
    }

    // tests/scheduler.test.ts, "parallel execution"; the whole schedule pinned by
    // lanes/t5/substrate_probe.ts ("# mixed").
    #[test]
    fn parallel_execution() {
        let scheduler = ToolScheduler::new(None);
        let independent = [
            tool("tool_1", &[]),
            tool("tool_2", &[]),
            tool("tool_3", &[]),
        ];
        assert_eq!(
            scheduler
                .schedule(&independent)
                .unwrap()
                .parallel_groups
                .len(),
            1
        );

        let mixed = tools(json!([
            {"toolCallId": "tool_read_1", "toolName": "Read", "dependsOn": [], "readOnly": true,
             "concurrentSafe": true, "destructive": false, "sideEffectScope": "none"},
            {"toolCallId": "tool_write", "toolName": "Write", "dependsOn": [], "readOnly": false,
             "concurrentSafe": false, "destructive": false, "sideEffectScope": "workspace"},
            {"toolCallId": "tool_read_2", "toolName": "Grep", "dependsOn": [], "readOnly": true,
             "concurrentSafe": true, "destructive": false, "sideEffectScope": "none"}
        ]));
        assert_eq!(
            schedule_json(&scheduler, &mixed),
            r#"{"items":[{"toolCallId":"tool_read_1","toolName":"Read","dependencies":[],"canRunParallel":true,"readOnly":true,"destructive":false,"concurrentSafe":true,"sideEffectScope":"none"},{"toolCallId":"tool_write","toolName":"Write","dependencies":[],"canRunParallel":false,"readOnly":false,"destructive":false,"concurrentSafe":false,"sideEffectScope":"workspace"},{"toolCallId":"tool_read_2","toolName":"Grep","dependencies":[],"canRunParallel":true,"readOnly":true,"destructive":false,"concurrentSafe":true,"sideEffectScope":"none"}],"parallelGroups":[["tool_read_1"],["tool_write"],["tool_read_2"]],"executionOrder":["tool_read_1","tool_write","tool_read_2"]}"#
        );

        let subagents = |concurrent_safe: bool| {
            tools(json!([
                {"toolCallId": "agent_1", "toolName": "Agent", "dependsOn": [], "readOnly": true,
                 "concurrentSafe": concurrent_safe, "sideEffectScope": "session"},
                {"toolCallId": "task_1", "toolName": "Task", "dependsOn": [], "readOnly": true,
                 "concurrentSafe": concurrent_safe, "sideEffectScope": "session"}
            ]))
        };
        assert_eq!(
            scheduler
                .schedule(&subagents(false))
                .unwrap()
                .parallel_groups,
            [vec!["agent_1"], vec!["task_1"]]
        );
        assert_eq!(
            scheduler
                .schedule(&subagents(true))
                .unwrap()
                .parallel_groups,
            [vec!["agent_1", "task_1"]]
        );
    }

    // tests/scheduler.test.ts, "maxConcurrency"; pinned by lanes/t5/substrate_probe.ts
    // ("# max 2").
    #[test]
    fn max_concurrency() {
        let ids = |n: usize| -> Vec<ToolDependency> {
            (0..n).map(|i| tool(&format!("tool_{i}"), &[])).collect()
        };
        let limited = |max: usize| {
            ToolScheduler::new(Some(ToolSchedulerOptions {
                max_concurrency: Some(max),
                ..ToolSchedulerOptions::default()
            }))
        };
        let five: Vec<ToolDependency> = (1..=5).map(|i| tool(&format!("tool_{i}"), &[])).collect();
        assert_eq!(
            serde_json::to_string(&limited(2).schedule(&five).unwrap().parallel_groups).unwrap(),
            r#"[["tool_1","tool_2"],["tool_3","tool_4"],["tool_5"]]"#
        );
        assert_eq!(
            group_lengths(&limited(1).schedule(&ids(3)).unwrap()),
            [1, 1, 1]
        );
        assert_eq!(group_lengths(&limited(3).schedule(&ids(3)).unwrap()), [3]);
        assert_eq!(
            group_lengths(&ToolScheduler::new(None).schedule(&ids(15)).unwrap()),
            [10, 5]
        );
        assert_eq!(
            group_lengths(&default_tool_scheduler().schedule(&ids(15)).unwrap()),
            [10, 5]
        );
    }

    // Pinned by lanes/t5/substrate_probe.ts ("# names", "# custom readOnly set",
    // "# unknown dependency", "# duplicate dependency", "# duplicate id", "readOnlyTools").
    #[test]
    fn names_levels_and_edge_cases() {
        assert_eq!(
            serde_json::to_string(&READ_ONLY_TOOLS).unwrap(),
            r#"["Read","Glob","Grep","WebSearch","WebFetch","TodoRead","TodoWrite","AskUserQuestion","Skill"]"#
        );
        let scheduler = ToolScheduler::new(None);
        let names = tools(json!([
            {"toolCallId": "a", "toolName": "Read", "dependsOn": []},
            {"toolCallId": "b", "toolName": "Bash", "dependsOn": []},
            {"toolCallId": "c", "toolName": "Glob", "dependsOn": ["a"]},
            {"toolCallId": "d", "toolName": "", "dependsOn": ["a", "c"]},
            {"toolCallId": "e", "dependsOn": ["b"], "sideEffectScope": "none"},
            {"toolCallId": "f", "toolName": "Edit", "dependsOn": [], "destructive": true,
             "concurrentSafe": true}
        ]));
        assert_eq!(
            schedule_json(&scheduler, &names),
            r#"{"items":[{"toolCallId":"a","toolName":"Read","dependencies":[],"canRunParallel":true,"readOnly":true},{"toolCallId":"b","toolName":"Bash","dependencies":[],"canRunParallel":false,"readOnly":false},{"toolCallId":"c","toolName":"Glob","dependencies":["a"],"canRunParallel":true,"readOnly":true},{"toolCallId":"d","toolName":"","dependencies":["a","c"],"canRunParallel":true},{"toolCallId":"e","dependencies":["b"],"canRunParallel":true,"sideEffectScope":"none"},{"toolCallId":"f","toolName":"Edit","dependencies":[],"canRunParallel":false,"readOnly":false,"destructive":true,"concurrentSafe":true}],"parallelGroups":[["a"],["b"],["f"],["c","e"],["d"]],"executionOrder":["a","b","f","c","e","d"]}"#
        );

        let custom = ToolScheduler::new(Some(ToolSchedulerOptions {
            read_only_tools: Some(HashSet::from(["Bash".to_string()])),
            ..ToolSchedulerOptions::default()
        }));
        let pair = tools(json!([
            {"toolCallId": "a", "toolName": "Read", "dependsOn": []},
            {"toolCallId": "b", "toolName": "Bash", "dependsOn": []}
        ]));
        assert_eq!(
            schedule_json(&custom, &pair),
            r#"{"items":[{"toolCallId":"a","toolName":"Read","dependencies":[],"canRunParallel":false,"readOnly":false},{"toolCallId":"b","toolName":"Bash","dependencies":[],"canRunParallel":true,"readOnly":true}],"parallelGroups":[["a"],["b"]],"executionOrder":["a","b"]}"#
        );

        assert_eq!(
            error_json(&scheduler, &[tool("a", &["zz"])]),
            r#"{"type":"invalid_state_transition","code":"INVALID_STATE_TRANSITION","message":"Circular dependency detected in tool scheduling","context":{"remaining":["a"]},"recoverable":false,"retryable":false}"#
        );
        assert_eq!(
            error_json(&scheduler, &[tool("a", &[]), tool("b", &["a", "a"])]),
            r#"{"type":"invalid_state_transition","code":"INVALID_STATE_TRANSITION","message":"Circular dependency detected in tool scheduling","context":{"remaining":["b"]},"recoverable":false,"retryable":false}"#
        );

        let duplicate = tools(json!([
            {"toolCallId": "a", "toolName": "Read", "dependsOn": []},
            {"toolCallId": "b", "dependsOn": ["a"]},
            {"toolCallId": "a", "toolName": "Bash", "dependsOn": []}
        ]));
        assert_eq!(
            schedule_json(&scheduler, &duplicate),
            r#"{"items":[{"toolCallId":"a","toolName":"Read","dependencies":[],"canRunParallel":true,"readOnly":true},{"toolCallId":"b","dependencies":["a"],"canRunParallel":true},{"toolCallId":"a","toolName":"Bash","dependencies":[],"canRunParallel":false,"readOnly":false}],"parallelGroups":[["a"],["b"]],"executionOrder":["a","b"]}"#
        );
    }
}

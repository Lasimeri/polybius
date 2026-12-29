//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts` (55 lines):
//! the default concurrency of the workflows, the only place that derives it from the processors.
//!
//! By docs/dynamic-workflow/concurrency.md ("Two bounds on a run") the value
//! `max(4, min(16, parallelism - 2))` is the DEFAULT concurrency D: the bound of a run that sets no
//! `max_concurrency`, the start of each provider's bucket in the governor of the process and the
//! point an idle bucket goes back to, and the concurrency of the legacy `Workflow` tool and of the
//! snippets. It is a start and NOT a ceiling: a `max_concurrency` of the user is taken as it is,
//! above D or below it, and a bucket grows by itself up to 2D (beyond that only with the bounds of
//! the runs in flight).
//!
//! The value was once called a ceiling and held the bound of a run below itself. On small machines
//! that left two subagents, although a subagent waits for a remote provider and not for a local
//! core; so the ceiling went and the floor rose from 1 to 4. Copies of the formula in several places
//! would drift apart, hence this one function.
//!
//! Differences from the TypeScript:
//! - The original asks the machine itself, by a default argument (`availableParallelism` of
//!   `node:os`). Here the count is HANDED IN; the callers ask the machine.
//! - The answers are `i64`, as the journal records them. A finite request above the range of an
//!   `i64` ends at `i64::MAX`, where the original keeps the float.
//!
//! Every caller is still a skeleton: `workflow_concurrency_governor`, `script_workflow_runtime`,
//! `dynamic_workflow_snippet_service`, `dynamic_workflow_run_service`, `dynamic_workflow_run_launch`
//! and `dynamic_workflow_run_retune`.

/// The top of the default concurrency (from the legacy formula). It bounds the default only, never
/// the bound that a user gives.
pub const WORKFLOW_DEFAULT_CONCURRENCY_MAX: i64 = 16;

/// The floor: with few processors `parallelism - 2` leaves one or two, and the bottleneck of a
/// subagent is not the local core.
const WORKFLOW_DEFAULT_CONCURRENCY_FLOOR: i64 = 4;

/// The processors left to the main agent and to the process of the host.
const RESERVED_PARALLELISM: i64 = 2;

/// How far a bucket of the governor grows by itself: while no run in flight asks for more, probing
/// takes the cap up to `2 * D` at most (docs/dynamic-workflow/concurrency.md, "The governor").
pub const WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR: i64 = 2;

/// The default concurrency for a machine that runs `available_parallelism` threads at once.
pub fn resolve_workflow_default_concurrency(available_parallelism: i64) -> i64 {
    available_parallelism
        .saturating_sub(RESERVED_PARALLELISM)
        .clamp(
            WORKFLOW_DEFAULT_CONCURRENCY_FLOOR,
            WORKFLOW_DEFAULT_CONCURRENCY_MAX,
        )
}

/// The bound a run asks for becomes the bound it gets (docs/dynamic-workflow/concurrency.md, "Two
/// bounds on a run").
///
/// There is NO ceiling: a request above the default is taken like one below it, and what a provider
/// can bear is the governor's matter. No request, or one that is not finite, means "no bound of its
/// own", the default. A fraction is rounded down (rounding up would pass the number the user gave in
/// silence). The floor is 1.
///
/// The submit of a run and its retune MUST follow the same rule, or one `max_concurrency` would
/// become two numbers by two ways. The two live in different modules, so the rule lives here.
pub fn normalize_run_concurrency(requested: Option<f64>, default_concurrency: i64) -> i64 {
    match requested {
        // The conversion of a float to an integer saturates (header, second difference).
        Some(requested) if requested.is_finite() => (requested.floor() as i64).max(1),
        _ => default_concurrency,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The rows of one kind in the record of the original (lanes/t23,
    /// workflow_default_concurrency_probe.ts).
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t23/workflow_default_concurrency_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// Plays `count` rows of a kind and names how many differ, with the first five.
    fn play(kind: &str, count: usize, answer: impl Fn(&Value) -> i64, member: &str) {
        let rows = rows(kind);
        assert_eq!(rows.len(), count, "rows of the kind {kind}");
        let failures: Vec<String> = rows
            .iter()
            .filter(|row| row[member] != answer(row))
            .map(|row| format!("{row}: {}", answer(row)))
            .collect();
        let first: Vec<&String> = failures.iter().take(5).collect();
        assert!(
            failures.is_empty(),
            "{} of {count} differ: {first:#?}",
            failures.len()
        );
    }

    #[test]
    fn the_constants_are_those_of_the_original() {
        let constant = |row: &Value| match row["name"].as_str() {
            Some("WORKFLOW_DEFAULT_CONCURRENCY_MAX") => WORKFLOW_DEFAULT_CONCURRENCY_MAX,
            Some("WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR") => {
                WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR
            }
            name => panic!("a constant the port does not know: {name:?}"),
        };
        play("constant", 2, constant, "value");
    }

    #[test]
    fn the_default_follows_the_processors_as_the_original() {
        let default = |row: &Value| {
            let parallelism = row["parallelism"].as_i64().expect("a count");
            resolve_workflow_default_concurrency(parallelism)
        };
        play("default", 11, default, "answer");
    }

    /// NOT PLAYED: a finite request above the range of an `i64`, where the two part (header).
    #[test]
    fn a_run_gets_the_bound_it_asks_for_as_the_original() {
        let bound = |row: &Value| {
            let requested = match &row["requested"] {
                Value::Null => None,
                Value::String(text) => Some(text.parse().expect("NaN or an infinity")),
                number => Some(number.as_f64().expect("a number")),
            };
            normalize_run_concurrency(requested, row["default"].as_i64().expect("a default"))
        };
        play("run", 15, bound, "answer");
    }
}

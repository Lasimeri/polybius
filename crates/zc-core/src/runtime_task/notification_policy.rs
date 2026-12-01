//! Port of `apps/zcode-cli/packages/core/src/runtime-task/notification-policy.ts`: which type a
//! registry task has, and whether a sealed subagent's Bash notification is suppressed.
//!
//! Difference: the original takes `Pick<RuntimeTaskSnapshot, "taskType" | "type">`; here the
//! whole snapshot (whose `type_` is always present).

use super::registry::{RuntimeTaskSnapshot, RuntimeTaskType};

/// `runtimeTaskTypeOf`: `taskType`, else `type`.
pub fn runtime_task_type_of(task: Option<&RuntimeTaskSnapshot>) -> Option<RuntimeTaskType> {
    task.map(|task| task.task_type.unwrap_or(task.type_))
}

/// The input of [`should_suppress_sealed_subagent_bash_notification`].
#[derive(Debug, Clone, Copy)]
pub struct SealedSubagentBashNotificationInput<'a> {
    /// The runtime is a subagent's child runtime.
    pub is_subagent_child_runtime: bool,
    /// The subagent's notifications are sealed.
    pub notification_sealed: bool,
    /// The registry's task.
    pub registry_task: Option<&'a RuntimeTaskSnapshot>,
    /// The tool that started the task.
    pub tool_name: Option<&'a str>,
}

/// `shouldSuppressSealedSubagentBashNotification`: a sealed subagent's child runtime sends no
/// Bash notification.
pub fn should_suppress_sealed_subagent_bash_notification(
    input: SealedSubagentBashNotificationInput<'_>,
) -> bool {
    if !input.is_subagent_child_runtime || !input.notification_sealed {
        return false;
    }
    input.tool_name == Some("Bash")
        || runtime_task_type_of(input.registry_task) == Some(RuntimeTaskType::LocalBash)
}

#[cfg(test)]
mod tests {
    //! Expected values printed by the original (`./x js lanes/t2/runtime_task_probe.ts`, lines
    //! `typeOf` and `suppress`).
    use super::*;

    fn snapshot(type_: RuntimeTaskType, task_type: Option<RuntimeTaskType>) -> RuntimeTaskSnapshot {
        RuntimeTaskSnapshot {
            task_type,
            ..RuntimeTaskSnapshot::new("t", type_, 0)
        }
    }

    #[test]
    fn task_types_and_the_suppression_table_equal_the_original() {
        use RuntimeTaskType::{LocalAgent, LocalBash};
        // typeOf [null,"local_bash","local_agent"]
        assert_eq!(runtime_task_type_of(None), None);
        assert_eq!(
            runtime_task_type_of(Some(&snapshot(LocalBash, None))),
            Some(LocalBash)
        );
        assert_eq!(
            runtime_task_type_of(Some(&snapshot(LocalBash, Some(LocalAgent)))),
            Some(LocalAgent)
        );
        let tasks = [
            None,
            Some(snapshot(LocalBash, None)),
            Some(snapshot(LocalAgent, Some(LocalBash))),
            Some(snapshot(LocalBash, Some(LocalAgent))),
        ];
        let mut rows = String::new();
        for is_subagent_child_runtime in [false, true] {
            for notification_sealed in [false, true] {
                for tool_name in [None, Some("Bash"), Some("Agent")] {
                    for task in &tasks {
                        let suppressed = should_suppress_sealed_subagent_bash_notification(
                            SealedSubagentBashNotificationInput {
                                is_subagent_child_runtime,
                                notification_sealed,
                                registry_task: task.as_ref(),
                                tool_name,
                            },
                        );
                        rows.push(if suppressed { '1' } else { '0' });
                    }
                }
            }
        }
        assert_eq!(rows, "000000000000000000000000000000000000011011110110");
    }
}

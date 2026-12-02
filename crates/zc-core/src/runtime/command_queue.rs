//! Port of `apps/zcode-cli/packages/core/src/runtime/command-queue.ts` (249 lines): the
//! runtime's priority queue of commands (prompts, target continuations, background
//! notifications, subagent messages, control-only turns).
//!
//! Differences from the TypeScript:
//! - `RuntimeCommand` is a tagged enum; the `mode` discriminator of `RuntimeCommandBase` is
//!   the variant ([`RuntimeCommand::mode`]), the other base fields are [`RuntimeCommandBase`].
//! - A command's `resolve` / `reject` pair is one promise: both fields hold clones of the same
//!   `zc_rt::Resolver<Result<T, RuntimeError>>` (lanes/t5/STATUS.md section 2, rule 6).
//! - `Object.freeze` of the returned arrays is ownership: the queue hands out owned `Vec`s.
//! - `createdAt` is milliseconds since the epoch.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

use zc_contracts::interfaces::session_port::TurnInputIntentMetadata;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelToken, Resolver};
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, WorkflowLaunchMeta,
};

use super::types::{
    ActiveTurnStartReservation, ContinueActiveTargetLoopOptions, ExecuteTurnOptions, RuntimeError,
    TurnResult,
};
use crate::agent::turn_state::TurnAttachment;

/// `RuntimeCommandPriority`. The discriminants are the ranks of
/// `RUNTIME_COMMAND_PRIORITY_ORDER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeCommandPriority {
    /// `"now"`.
    Now = 0,
    /// `"next"`.
    Next = 1,
    /// `"later"`.
    Later = 2,
}

/// `RuntimeCommandMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeCommandMode {
    /// `"prompt"`.
    Prompt,
    /// `"target-continuation"`.
    TargetContinuation,
    /// `"target-continuation-loop"`.
    TargetContinuationLoop,
    /// `"task-notification"`.
    TaskNotification,
    /// `"subagent-message"`.
    SubagentMessage,
    /// `"control-only-turn"`.
    ControlOnlyTurn,
}

/// `RuntimeCommandId` (a branded string).
pub type RuntimeCommandId = String;

/// `RuntimeCommandBase` without `mode` (the variant of [`RuntimeCommand`] is the mode).
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeCommandBase {
    /// `offPeakExecutionId`.
    pub off_peak_execution_id: Option<String>,
    /// `createdAt`.
    pub created_at: i64,
    /// `id`.
    pub id: RuntimeCommandId,
    /// `priority`.
    pub priority: RuntimeCommandPriority,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `PromptRuntimeCommand`.
#[derive(Clone)]
pub struct PromptRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `attachments` (`TurnState["attachments"]`).
    pub attachments: Option<Vec<TurnAttachment>>,
    /// `input`.
    pub input: String,
    /// `options`.
    pub options: Option<ExecuteTurnOptions>,
    /// The reservation admission already made; execution must not create or race for a turn
    /// again.
    pub start_reservation: Option<ActiveTurnStartReservation>,
    /// `reject`.
    pub reject: Resolver<Result<TurnResult, RuntimeError>>,
    /// `resolve`.
    pub resolve: Resolver<Result<TurnResult, RuntimeError>>,
}

/// `TargetContinuationRuntimeCommandOptions`.
#[derive(Clone)]
pub struct TargetContinuationRuntimeCommandOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `inputId`.
    pub input_id: Option<String>,
    /// `intent` (`ExecuteTurnOptions["intent"]`).
    pub intent: Option<TurnInputIntentMetadata>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `verifyBeforeContinue`.
    pub verify_before_continue: Option<bool>,
}

/// `TargetContinuationRuntimeCommand`.
#[derive(Clone)]
pub struct TargetContinuationRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `options`.
    pub options: TargetContinuationRuntimeCommandOptions,
    /// `reject`.
    pub reject: Resolver<Result<Option<TurnResult>, RuntimeError>>,
    /// `resolve`.
    pub resolve: Resolver<Result<Option<TurnResult>, RuntimeError>>,
}

/// `TargetContinuationLoopRuntimeCommand.options`:
/// `ContinueActiveTargetLoopOptions & { traceContext: TraceContext }`.
#[derive(Clone)]
pub struct TargetContinuationLoopRuntimeCommandOptions {
    /// The `ContinueActiveTargetLoopOptions` part.
    pub base: ContinueActiveTargetLoopOptions,
    /// `traceContext` (required here).
    pub trace_context: TraceContext,
}

/// `TargetContinuationLoopRuntimeCommand`.
#[derive(Clone)]
pub struct TargetContinuationLoopRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `options`.
    pub options: TargetContinuationLoopRuntimeCommandOptions,
    /// `reject`.
    pub reject: Resolver<Result<Option<TurnResult>, RuntimeError>>,
    /// `resolve`.
    pub resolve: Resolver<Result<Option<TurnResult>, RuntimeError>>,
}

/// `TaskNotificationRuntimeCommand.source`: `"background_task"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskNotificationSource {
    /// `"background_task"`.
    BackgroundTask,
}

/// `TaskNotificationRuntimeCommand`.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskNotificationRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `branchGeneration`.
    pub branch_generation: u64,
    /// `source`.
    pub source: TaskNotificationSource,
    /// `originMeta`.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// `taskId`.
    pub task_id: Option<String>,
    /// `text`.
    pub text: String,
    /// `toolName`.
    pub tool_name: Option<String>,
}

/// `SubagentMessageRuntimeCommand.source`: `"subagent_message"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentMessageSource {
    /// `"subagent_message"`.
    SubagentMessage,
}

/// `SubagentMessageRuntimeCommand`.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentMessageRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `branchGeneration`.
    pub branch_generation: u64,
    /// `source`.
    pub source: SubagentMessageSource,
    /// `responseId`.
    pub response_id: String,
    /// `agentId`.
    pub agent_id: String,
    /// `agentType`.
    pub agent_type: String,
    /// `childSessionId`.
    pub child_session_id: String,
    /// `childToolCallId`.
    pub child_tool_call_id: String,
    /// `parentToolCallId`.
    pub parent_tool_call_id: Option<String>,
    /// `summary`.
    pub summary: String,
    /// `messageLength`.
    pub message_length: u64,
    /// `text`.
    pub text: String,
}

/// One queued controlOnly user turn: the GUI "configure" already amended the run; this
/// command only records that in the session. It does not enter a model turn but writes a user
/// message, and a user message cannot be inserted into a running turn (provider grammar: no
/// user between an assistant's tool_use and its tool_result), so it waits in the queue until
/// the current turn ends. It has the notifications' priority, so it lands before any
/// notification of the new run; it carries branchGeneration and is dropped after a rewind.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlOnlyTurnRuntimeCommand {
    /// The base fields.
    pub base: RuntimeCommandBase,
    /// `branchGeneration`.
    pub branch_generation: u64,
    /// The canonical sentence that enters the runtime history and the persisted message (the
    /// model reads it next turn).
    pub text: String,
    /// The first-input title seed of `ensureSessionPersisted`.
    pub title_input: String,
    /// `inputId`.
    pub input_id: Option<String>,
    /// The same metadata on the turn and the message (cold and hot have one shape).
    pub workflow_launch: WorkflowLaunchMeta,
}

/// `RuntimeCommand`. Every payload is boxed: the commands differ in size by kilobytes (the
/// prompt's options), and the queue moves them by value.
#[derive(Clone)]
pub enum RuntimeCommand {
    /// `mode: "prompt"`.
    Prompt(Box<PromptRuntimeCommand>),
    /// `mode: "target-continuation"`.
    TargetContinuation(Box<TargetContinuationRuntimeCommand>),
    /// `mode: "target-continuation-loop"`.
    TargetContinuationLoop(Box<TargetContinuationLoopRuntimeCommand>),
    /// `mode: "task-notification"`.
    TaskNotification(Box<TaskNotificationRuntimeCommand>),
    /// `mode: "subagent-message"`.
    SubagentMessage(Box<SubagentMessageRuntimeCommand>),
    /// `mode: "control-only-turn"`.
    ControlOnlyTurn(Box<ControlOnlyTurnRuntimeCommand>),
}

impl RuntimeCommand {
    /// The base fields of any command.
    pub fn base(&self) -> &RuntimeCommandBase {
        match self {
            RuntimeCommand::Prompt(command) => &command.base,
            RuntimeCommand::TargetContinuation(command) => &command.base,
            RuntimeCommand::TargetContinuationLoop(command) => &command.base,
            RuntimeCommand::TaskNotification(command) => &command.base,
            RuntimeCommand::SubagentMessage(command) => &command.base,
            RuntimeCommand::ControlOnlyTurn(command) => &command.base,
        }
    }

    /// `command.mode`.
    pub fn mode(&self) -> RuntimeCommandMode {
        match self {
            RuntimeCommand::Prompt(_) => RuntimeCommandMode::Prompt,
            RuntimeCommand::TargetContinuation(_) => RuntimeCommandMode::TargetContinuation,
            RuntimeCommand::TargetContinuationLoop(_) => RuntimeCommandMode::TargetContinuationLoop,
            RuntimeCommand::TaskNotification(_) => RuntimeCommandMode::TaskNotification,
            RuntimeCommand::SubagentMessage(_) => RuntimeCommandMode::SubagentMessage,
            RuntimeCommand::ControlOnlyTurn(_) => RuntimeCommandMode::ControlOnlyTurn,
        }
    }

    /// `command.id`.
    pub fn id(&self) -> &RuntimeCommandId {
        &self.base().id
    }

    /// `command.priority`.
    pub fn priority(&self) -> RuntimeCommandPriority {
        self.base().priority
    }

    /// `command.offPeakExecutionId`.
    pub fn off_peak_execution_id(&self) -> Option<&str> {
        self.base().off_peak_execution_id.as_deref()
    }
}

/// `RUNTIME_COMMAND_PRIORITY_ORDER`, indexed by `priority as usize`.
const RUNTIME_COMMAND_PRIORITY_ORDER: [u32; 3] = [0, 1, 2];

/// The rank of `priority` in `RUNTIME_COMMAND_PRIORITY_ORDER`.
fn priority_rank(priority: RuntimeCommandPriority) -> u32 {
    RUNTIME_COMMAND_PRIORITY_ORDER[priority as usize]
}

/// `runtimeCommandIdSequence` (module state of the original).
static RUNTIME_COMMAND_ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// `createRuntimeCommandId()`: `runtime_command_<n>` with a process-wide sequence.
pub fn create_runtime_command_id() -> RuntimeCommandId {
    let next = RUNTIME_COMMAND_ID_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    format!("runtime_command_{next}")
}

/// `RuntimeCommandQueue` (the object `createRuntimeCommandQueue` returns).
#[derive(Clone, Default)]
pub struct RuntimeCommandQueue {
    commands: Vec<RuntimeCommand>,
    cancel_pending_command_ids: HashSet<RuntimeCommandId>,
}

/// `createRuntimeCommandQueue()`.
pub fn create_runtime_command_queue() -> RuntimeCommandQueue {
    RuntimeCommandQueue::default()
}

impl RuntimeCommandQueue {
    /// `selectNextIndex(maxPriority?)`: the first command of the best rank not above
    /// `max_priority`.
    fn select_next_index(&self, max_priority: Option<RuntimeCommandPriority>) -> Option<usize> {
        let mut selected_index = None;
        let mut selected_priority = u32::MAX;
        let max_priority_rank = max_priority.map_or(u32::MAX, priority_rank);
        for (index, command) in self.commands.iter().enumerate() {
            let priority = priority_rank(command.priority());
            if priority > max_priority_rank {
                continue;
            }
            if priority < selected_priority {
                selected_index = Some(index);
                selected_priority = priority;
            }
        }
        selected_index
    }

    /// `clearCancelPending(id)`.
    pub fn clear_cancel_pending(&mut self, id: &str) {
        self.cancel_pending_command_ids.remove(id);
    }

    /// `consumeCancelPending(id)`: whether `id` was marked; the mark is gone afterwards.
    pub fn consume_cancel_pending(&mut self, id: &str) -> bool {
        self.cancel_pending_command_ids.remove(id)
    }

    /// `dequeue()`.
    pub fn dequeue(&mut self) -> Option<RuntimeCommand> {
        let index = self.select_next_index(None)?;
        Some(self.commands.remove(index))
    }

    /// `dequeueNextBatch()`: the next command, or, when it is a task notification, every task
    /// notification of the same priority and off-peak execution id, in queue order.
    pub fn dequeue_next_batch(&mut self) -> Vec<RuntimeCommand> {
        let Some(index) = self.select_next_index(None) else {
            return Vec::new();
        };
        let selected = &self.commands[index];
        if selected.mode() != RuntimeCommandMode::TaskNotification {
            return vec![self.commands.remove(index)];
        }
        let priority = selected.priority();
        let off_peak_execution_id = selected.off_peak_execution_id().map(str::to_owned);
        let same_batch = |command: &RuntimeCommand| {
            command.mode() == RuntimeCommandMode::TaskNotification
                && command.priority() == priority
                && command.off_peak_execution_id() == off_peak_execution_id.as_deref()
        };
        let (batch, rest): (Vec<RuntimeCommand>, Vec<RuntimeCommand>) =
            std::mem::take(&mut self.commands)
                .into_iter()
                .partition(same_batch);
        self.commands = rest;
        batch
    }

    /// `enqueue(command)`.
    pub fn enqueue(&mut self, command: RuntimeCommand) {
        self.commands.push(command);
    }

    /// `getByMaxPriority(maxPriority)`: the commands at or above the rank, in queue order.
    pub fn get_by_max_priority(&self, max_priority: RuntimeCommandPriority) -> Vec<RuntimeCommand> {
        let max_priority_rank = priority_rank(max_priority);
        self.commands
            .iter()
            .filter(|command| priority_rank(command.priority()) <= max_priority_rank)
            .cloned()
            .collect()
    }

    /// `hasPending()`.
    pub fn has_pending(&self) -> bool {
        !self.commands.is_empty()
    }

    /// `markCancelPending(id)`.
    pub fn mark_cancel_pending(&mut self, id: &str) {
        self.cancel_pending_command_ids.insert(id.to_owned());
    }

    /// `removeById(id)`.
    pub fn remove_by_id(&mut self, id: &str) -> Option<RuntimeCommand> {
        let index = self
            .commands
            .iter()
            .position(|command| command.id() == id)?;
        Some(self.commands.remove(index))
    }

    /// `size()`.
    pub fn size(&self) -> usize {
        self.commands.len()
    }

    /// `snapshot()`: a copy of the queue in order.
    pub fn snapshot(&self) -> Vec<RuntimeCommand> {
        self.commands.clone()
    }
}

#[cfg(test)]
mod tests {
    //! The pure cases of `packages/core/tests/runtime-command-queue.test.ts` (8 of 10; the
    //! two lease cases need `drainRuntimeCommandQueue`, methods/runtime-command-queue.ts,
    //! part 5). Every expected order was printed by the original
    //! (`lanes/t5/foundation_probe.ts`, section `queue`).
    use super::*;

    fn trace(id: &str) -> TraceContext {
        TraceContext {
            session_id: Some("sess_runtime_command_queue".into()),
            span_id: Some(format!("span_{id}")),
            ..TraceContext::new("trace_runtime_command_queue")
        }
    }

    fn base(id: &str, priority: RuntimeCommandPriority) -> RuntimeCommandBase {
        RuntimeCommandBase {
            off_peak_execution_id: None,
            created_at: 0,
            id: id.into(),
            priority,
            trace_context: trace(id),
        }
    }

    fn command(id: &str, priority: RuntimeCommandPriority) -> RuntimeCommand {
        RuntimeCommand::TaskNotification(Box::new(TaskNotificationRuntimeCommand {
            base: base(id, priority),
            branch_generation: 0,
            source: TaskNotificationSource::BackgroundTask,
            origin_meta: None,
            task_id: None,
            text: format!("<task-notification><task-id>{id}</task-id></task-notification>"),
            tool_name: None,
        }))
    }

    fn prompt_command(id: &str, priority: RuntimeCommandPriority) -> RuntimeCommand {
        let (resolver, _deferred) = zc_rt::deferred();
        RuntimeCommand::Prompt(Box::new(PromptRuntimeCommand {
            base: base(id, priority),
            attachments: None,
            input: id.into(),
            options: None,
            start_reservation: None,
            reject: resolver.clone(),
            resolve: resolver,
        }))
    }

    fn ids(commands: &[RuntimeCommand]) -> Vec<&str> {
        commands
            .iter()
            .map(|command| command.id().as_str())
            .collect()
    }

    fn dequeued_id(queue: &mut RuntimeCommandQueue) -> Option<String> {
        queue.dequeue().map(|command| command.id().clone())
    }

    use RuntimeCommandPriority::{Later, Next, Now};

    #[test]
    fn dequeues_commands_by_priority_before_fifo_order() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("later-1", Later));
        queue.enqueue(command("next-1", Next));
        queue.enqueue(command("now-1", Now));
        queue.enqueue(command("next-2", Next));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("now-1"));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("next-1"));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("next-2"));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("later-1"));
        assert!(queue.dequeue().is_none());
    }

    #[test]
    fn dequeues_all_same_priority_task_notifications_as_one_batch() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("next-1", Next));
        queue.enqueue(command("next-2", Next));
        queue.enqueue(command("later-1", Later));
        assert_eq!(ids(&queue.dequeue_next_batch()), ["next-1", "next-2"]);
        assert_eq!(ids(&queue.dequeue_next_batch()), ["later-1"]);
        assert!(queue.dequeue_next_batch().is_empty());
    }

    #[test]
    fn collects_task_notifications_across_later_same_priority_modes() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("next-1", Next));
        queue.enqueue(prompt_command("prompt-1", Next));
        queue.enqueue(command("next-2", Next));
        assert_eq!(ids(&queue.dequeue_next_batch()), ["next-1", "next-2"]);
        assert_eq!(ids(&queue.dequeue_next_batch()), ["prompt-1"]);
    }

    #[test]
    fn does_not_batch_past_a_higher_priority_or_earlier_same_priority_command() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(prompt_command("prompt-next", Next));
        queue.enqueue(command("notification-next-1", Next));
        queue.enqueue(prompt_command("prompt-now", Now));
        queue.enqueue(command("notification-next-2", Next));
        queue.enqueue(command("notification-later", Later));
        assert_eq!(ids(&queue.dequeue_next_batch()), ["prompt-now"]);
        assert_eq!(ids(&queue.dequeue_next_batch()), ["prompt-next"]);
        assert_eq!(
            ids(&queue.dequeue_next_batch()),
            ["notification-next-1", "notification-next-2"]
        );
        assert_eq!(ids(&queue.dequeue_next_batch()), ["notification-later"]);
    }

    #[test]
    fn a_batch_keeps_off_peak_executions_apart() {
        let mut queue = create_runtime_command_queue();
        let mut tagged = command("next-op", Next);
        if let RuntimeCommand::TaskNotification(notification) = &mut tagged {
            notification.base.off_peak_execution_id = Some("op_1".into());
        }
        queue.enqueue(command("next-1", Next));
        queue.enqueue(tagged);
        queue.enqueue(command("next-2", Next));
        assert_eq!(ids(&queue.dequeue_next_batch()), ["next-1", "next-2"]);
        assert_eq!(ids(&queue.dequeue_next_batch()), ["next-op"]);
    }

    #[test]
    fn returns_a_snapshot_that_cannot_mutate_the_queue() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("next-1", Next));
        let mut snapshot = queue.snapshot();
        snapshot.push(command("now-1", Now));
        assert_eq!(snapshot.len(), 2);
        assert_eq!(queue.size(), 1);
    }

    #[test]
    fn removes_queued_commands_by_id_without_touching_other_priorities() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("later-1", Later));
        queue.enqueue(command("next-1", Next));
        queue.enqueue(command("now-1", Now));
        let removed = queue.remove_by_id("next-1");
        assert_eq!(
            removed.map(|command| command.id().clone()).as_deref(),
            Some("next-1")
        );
        assert_eq!(queue.size(), 2);
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("now-1"));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("later-1"));
    }

    #[test]
    fn returns_all_commands_at_or_above_the_requested_priority_rank_in_enqueue_order() {
        let mut queue = create_runtime_command_queue();
        queue.enqueue(command("later-1", Later));
        queue.enqueue(command("next-1", Next));
        queue.enqueue(command("now-1", Now));
        queue.enqueue(command("next-2", Next));
        queue.enqueue(command("later-2", Later));
        let selected = queue.get_by_max_priority(Next);
        assert_eq!(ids(&selected), ["next-1", "now-1", "next-2"]);
        assert_eq!(queue.size(), 5);
        for item in &selected {
            queue.remove_by_id(item.id());
        }
        assert_eq!(queue.size(), 2);
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("later-1"));
        assert_eq!(dequeued_id(&mut queue).as_deref(), Some("later-2"));
        assert!(queue.dequeue().is_none());
        assert!(!queue.has_pending());
    }

    #[test]
    fn tracks_cancel_pending_ids_when_removal_races_with_dequeue() {
        let mut queue = create_runtime_command_queue();
        let id = "next-1";
        assert!(!queue.consume_cancel_pending(id));
        queue.mark_cancel_pending(id);
        assert!(queue.consume_cancel_pending(id));
        assert!(!queue.consume_cancel_pending(id));
        queue.mark_cancel_pending(id);
        queue.clear_cancel_pending(id);
        assert!(!queue.consume_cancel_pending(id));
    }

    #[test]
    fn command_ids_count_up_with_the_original_prefix() {
        let first = create_runtime_command_id();
        let second = create_runtime_command_id();
        let number = |id: &str| -> u64 {
            id.strip_prefix("runtime_command_")
                .and_then(|n| n.parse().ok())
                .expect("the id has the original prefix and a number")
        };
        assert!(number(&second) > number(&first));
    }
}

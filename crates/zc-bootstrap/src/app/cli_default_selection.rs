//! Port of `apps/zcode-cli/packages/bootstrap/src/app/cli-default-selection.ts` (58 lines): the
//! session default model selection of the CLI configuration commands.
//!
//! Differences from the TypeScript:
//! - `prepareInput<T>` is generic over the trait [`CliPreparableInput`], which exposes the five
//!   fields the TypeScript's type bound names (`inputId`, `intent`, `modelExecution`,
//!   `offPeakTaskId`, `automationId`); `options?` absent is `T::default()`.
//! - `Date.now()` is the wall clock given to [`CliDefaultSelection::new`].
//! - `structuredClone` is `Clone`.
//! - A missing selection returns the error text instead of throwing it.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use zc_contracts::interfaces::session_port::{
    AdmittedDelivery, RequestedDelivery, TurnInputIntentMetadata, TurnSteerCommandKind,
};
use zc_contracts::interfaces::shared::create_query_id;
use zc_contracts::model::model::ModelSelection;
use zc_rt::Clock;

/// The fields of an input that [`CliDefaultSelection::prepare_input`] reads and fills.
pub trait CliPreparableInput: Clone {
    /// `inputId`.
    fn input_id(&self) -> Option<&str>;
    /// Sets `inputId`.
    fn set_input_id(&mut self, input_id: String);
    /// `intent`.
    fn intent(&self) -> Option<&TurnInputIntentMetadata>;
    /// Sets `intent`.
    fn set_intent(&mut self, intent: TurnInputIntentMetadata);
    /// Whether `modelExecution` is set (truthy).
    fn has_model_execution(&self) -> bool;
    /// `offPeakTaskId`.
    fn off_peak_task_id(&self) -> Option<&str>;
    /// `automationId`.
    fn automation_id(&self) -> Option<&str>;
}

/// The CLI configuration commands' session default; the core session still owns background
/// work and goal continuation on its own.
pub struct CliDefaultSelection {
    selection: Mutex<Option<ModelSelection>>,
    input_sequence: AtomicI64,
    clock: Arc<dyn Clock>,
}

impl CliDefaultSelection {
    /// `new CliDefaultSelection(selection?)`.
    pub fn new(selection: Option<ModelSelection>, clock: Arc<dyn Clock>) -> Self {
        CliDefaultSelection {
            selection: Mutex::new(selection),
            input_sequence: AtomicI64::new(0),
            clock,
        }
    }

    /// `get()`: a copy of the selection.
    pub fn get(&self) -> Option<ModelSelection> {
        self.selection
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// `set(selection)`.
    pub fn set(&self, selection: Option<ModelSelection>) {
        *self.selection.lock().unwrap_or_else(|p| p.into_inner()) = selection;
    }

    /// `prepareInput(options?)`.
    pub fn prepare_input<T: CliPreparableInput>(&self, options: &T) -> Result<T, String> {
        // Only plain CLI user input is filled; temporary executions and automatic
        // continuations carry their own selection and authentication.
        if options.has_model_execution()
            || options.off_peak_task_id().is_some_and(|id| !id.is_empty())
            || options.automation_id().is_some_and(|id| !id.is_empty())
        {
            return Ok(options.clone());
        }
        let selection = options
            .intent()
            .and_then(|intent| intent.model_selection.clone())
            .or_else(|| self.get());
        let Some(selection) = selection else {
            return Err("Select a model before sending a message".to_string());
        };
        let mut prepared = options.clone();
        if let Some(intent) = options.intent() {
            let mut intent = intent.clone();
            intent.model_selection = Some(selection);
            prepared.set_intent(intent);
            return Ok(prepared);
        }
        let command_id = match options.input_id() {
            Some(input_id) => input_id.to_string(),
            None => create_query_id(None),
        };
        let admission_seq = self.input_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        prepared.set_input_id(command_id.clone());
        prepared.set_intent(TurnInputIntentMetadata {
            plan_enabled: None,
            conversation_quotes: None,
            input_origin: None,
            bot_group_source: None,
            source_command_id: command_id.clone(),
            queue_item_id: command_id,
            client_id: "cli".to_string(),
            kind: TurnSteerCommandKind::SendText,
            text: None,
            model_selection: Some(selection),
            mode: None,
            admission_seq,
            admitted_at: self.clock.wall_ms(),
            requested_delivery: RequestedDelivery::Auto,
            admitted_delivery: AdmittedDelivery::StartNow,
            queue_position: None,
            fallback_reason_code: None,
            attachment_refs: None,
            highspeed: None,
            provenance: None,
            shared_context_refs: None,
            source: None,
        });
        Ok(prepared)
    }
}

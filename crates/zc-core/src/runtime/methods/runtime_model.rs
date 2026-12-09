//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-model.ts` (107 lines):
//! creating a runtime's model handle and binding the runtime's layer of the call context to it.
//!
//! Mapping: the original keeps the call context in an `AsyncLocalStorage`
//! (`getCurrentModelInvocationContext` / `runWithModelInvocationContext`); the contracts' `Model`
//! takes it as the `invocation` parameter of `generate_text` / `stream_text`, so the wrapper of
//! [`with_model_invocation_context`] passes on `invocation.merged(&create_context(request))` (the
//! original's `{ ...getCurrentModelInvocationContext(), ...createContext(request) }`).
//! `Object.freeze` is ownership: the wrapper is immutable. `createContext` is a shared closure.
//!
//! Off-peak keeps its types and no behaviour (PORTING section 7), so
//! `get_off_peak_model_binding` always answers no binding.

use std::sync::Arc;

use zc_contracts::model::index::{
    ModelEventStream, ModelId, ModelOptionSpecs, ModelOptions, ModelProperties, ModelProtocolError,
    ModelProviderId, ModelRequest, ModelResult,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelRequestCapabilities};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::model_request_session_type::{
    resolve_model_request_session_type_from_task_type, resolve_model_retry_budget_from_task_type,
};
use crate::runtime::off_peak::model_binding::get_off_peak_model_binding;
use crate::runtime::types::{RuntimeError, RuntimeModelFactoryInput};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::model::index::{ModelRequestSessionType, ModelRetryBudget};
use zc_contracts::model::invocation_context::ModelRequestDependencies;
use zc_shared::model_selection::ModelSelection;

/// `(request: ModelRequest) => ModelInvocationContext`.
pub type CreateModelInvocationContext =
    Arc<dyn Fn(&ModelRequest) -> ModelInvocationContext + Send + Sync>;

/// The scope of a runtime model handle (`"session" | "workspace"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RuntimeModelScope {
    /// `"session"` (the default).
    #[default]
    Session,
    /// `"workspace"`.
    Workspace,
}

/// The input of `createRuntimeModel`: the factory input with an optional selection, the scope
/// and an optional retry budget.
#[derive(Clone)]
pub struct CreateRuntimeModelInput {
    /// `selection` (absent: the call is refused).
    pub selection: Option<ModelSelection>,
    /// `requestDependencies`.
    pub request_dependencies: Option<ModelRequestDependencies>,
    /// `scope` (default `session`).
    pub scope: Option<RuntimeModelScope>,
    /// Overrides the retry budget resolved from the task type; bound only to the handle created
    /// here, never part of the factory's input. Today only an execution-scope selection that
    /// declares `selectionFallback` uses single-attempt.
    pub retry_budget: Option<ModelRetryBudget>,
}

/// `createRuntimeModel(runtime, input)`.
pub fn create_runtime_model(
    runtime: &AgentRuntime,
    input: CreateRuntimeModelInput,
) -> Result<Arc<dyn Model>, RuntimeError> {
    let CreateRuntimeModelInput {
        selection,
        request_dependencies,
        scope,
        retry_budget,
    } = input;
    let scope = scope.unwrap_or_default();
    // An unbound session may restore its history; only the execution entry refuses a missing
    // selection, and the factory's contract stays strict.
    let Some(selection) = selection else {
        let mut error = create_core_error(
            CoreErrorType::ConfigurationError,
            "Select a model before continuing",
            None,
        );
        error.recoverable = true;
        return Err(error.into());
    };
    let (model_factory, task_type) = {
        let internal = runtime.lock();
        (internal.model_factory.clone(), internal.config.task_type)
    };
    let model = with_runtime_invocation_layer(
        runtime,
        model_factory(RuntimeModelFactoryInput {
            selection,
            request_dependencies: request_dependencies.clone(),
        })?,
        if scope == RuntimeModelScope::Workspace {
            ModelRequestSessionType::Other
        } else {
            resolve_model_request_session_type_from_task_type(task_type)
        },
        retry_budget,
    );
    Ok(
        match get_off_peak_model_binding(request_dependencies.as_ref()) {
            Some(binding) => binding.wrap(model),
            None => model,
        },
    )
}

/// The runtime layer of the call context.
///
/// The admission port and the retry budget answer "who calls" (which governor this runtime
/// belongs to, how many retries it may make), not "why" (agent step / web_search / compact /
/// title). The design gap: injected only in the turn step's call context, the nine call sites
/// that set only the "why" (WebSearch / WebFetch handling / compaction / the title sidecar, ...)
/// all bypassed the gate, and in the measured case the governor saw none of two thirds of the
/// 429s. Both fields are now bound once in the handle factory; the merge order of
/// `withModelInvocationContext` lets this layer win over the call layer, with no per-call
/// escape: a runtime that should not be gated simply carries no admission port.
fn with_runtime_invocation_layer(
    runtime: &AgentRuntime,
    model: Arc<dyn Model>,
    session_type: ModelRequestSessionType,
    retry_budget: Option<ModelRetryBudget>,
) -> Arc<dyn Model> {
    let (task_type, model_request_admission) = {
        let internal = runtime.lock();
        (
            internal.config.task_type,
            internal.model_request_admission.clone(),
        )
    };
    let layer = ModelInvocationContext {
        // Why: the title, memory and tool calls used to overwrite `other` by purpose and lost
        // the host's class. The session type is bound once on the handle; a workspace request
        // keeps `other` even when it borrows a session runtime.
        model_request_session_type: Some(session_type),
        // An execution handle with a fallback declaration passes single-attempt explicitly;
        // the others keep the task type's default budget.
        model_retry_budget: Some(
            retry_budget.unwrap_or_else(|| resolve_model_retry_budget_from_task_type(task_type)),
        ),
        model_request_admission,
        ..ModelInvocationContext::default()
    };
    with_model_invocation_context(
        model,
        Arc::new(move |_request: &ModelRequest| layer.clone()),
    )
}

/// A model handle whose calls run with `createContext(request)` merged over the context they
/// receive.
struct InvocationContextModel {
    model: Arc<dyn Model>,
    create_context: CreateModelInvocationContext,
}

impl Model for InvocationContextModel {
    fn request_capabilities(&self) -> Option<ModelRequestCapabilities> {
        self.model.request_capabilities()
    }

    fn provider_id(&self) -> &ModelProviderId {
        self.model.provider_id()
    }

    fn model_id(&self) -> &ModelId {
        self.model.model_id()
    }

    fn display_name(&self) -> Option<&str> {
        self.model.display_name()
    }

    fn properties(&self) -> &ModelProperties {
        self.model.properties()
    }

    fn option_specs(&self) -> &ModelOptionSpecs {
        self.model.option_specs()
    }

    fn options(&self) -> &ModelOptions {
        self.model.options()
    }

    fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
        Box::new(InvocationContextModel {
            model: Arc::from(self.model.bind(options)),
            create_context: Arc::clone(&self.create_context),
        })
    }

    fn generate_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError> {
        self.model
            .generate_text(request, &invocation.merged(&(self.create_context)(request)))
    }

    fn stream_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
        self.model
            .stream_text(request, &invocation.merged(&(self.create_context)(request)))
    }
}

/// `withModelInvocationContext(model, createContext)`: the same model whose calls (and those of
/// every handle `bind` makes from it) run with `createContext(request)` over the call's context.
pub fn with_model_invocation_context(
    model: Arc<dyn Model>,
    create_context: CreateModelInvocationContext,
) -> Arc<dyn Model> {
    Arc::new(InvocationContextModel {
        model,
        create_context,
    })
}

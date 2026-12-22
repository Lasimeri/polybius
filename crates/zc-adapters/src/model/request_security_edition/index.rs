//! Port of `apps/zcode-cli/packages/adapters/src/model/request-security-edition/index.ts`
//! (10 lines): the edition without request protection (the transport passes through, no
//! observation is recorded).

use std::sync::Arc;

use zc_aisdk::fetch::SharedFetch;
use zc_contracts::model::index::ModelRequestObservation;

use super::super::request_security::{
    CreateExecutionOptions, ModelRequestObservationSource, ModelRequestSecurityPort,
    ModelRequestSecurityState, ProtectTransportInput,
};

struct PassThroughState;
struct PassThroughExecution;

impl ModelRequestObservationSource for PassThroughExecution {
    fn take(&self, _request_id: &str) -> Vec<ModelRequestObservation> {
        Vec::new()
    }
}

impl ModelRequestSecurityPort for PassThroughExecution {
    fn protect_transport(&self, input: ProtectTransportInput) -> SharedFetch {
        input.transport
    }
}

impl ModelRequestSecurityState for PassThroughState {
    fn create_execution(
        &self,
        _options: CreateExecutionOptions,
    ) -> Arc<dyn ModelRequestSecurityPort> {
        Arc::new(PassThroughExecution)
    }
}

/// `createModelRequestSecurityState`.
pub fn create_model_request_security_state() -> Arc<dyn ModelRequestSecurityState> {
    Arc::new(PassThroughState)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_execution_records_nothing() {
        let port = create_model_request_security_state().create_execution(Default::default());
        assert!(port.take("any").is_empty());
    }
}

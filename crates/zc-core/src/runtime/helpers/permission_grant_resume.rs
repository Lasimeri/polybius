//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/permission-grant-resume.ts`: the
//! last full-access grant of a resumed session restored as the runtime's grant marker.
//!
//! WAITS ON (lane t5): `AgentRuntimeInternal` (`runtime/internal.rs`, still wrapped) with its
//! fields `last_permission_grant_id`, `session_store`, `session_id`, `logger`.
//!
//! `runtime.sessionStore?.sessionEntries?.(...)` is the store's
//! `implements(SessionStoreOptionalMethod::SessionEntries)`; a failure of the call is returned,
//! as the original's rejection propagates.

#[cfg(any())]
mod unverified {
    use serde_json::json;
    use zc_contracts::interfaces::permission_full_access::{
        PERMISSION_FULL_ACCESS_ENTRY, PermissionFullAccessReceipt,
        permission_full_access_receipt_schema,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::session_store_port::SessionStoreOptionalMethod;
    use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

    use crate::runtime::internal::AgentRuntimeInternal;

    /// A grant receipt only gives an auxiliary marker on restore; a damaged format must not block
    /// restoring the history and the execution state.
    pub fn restore_permission_grant_marker(
        runtime: &mut AgentRuntimeInternal,
        trace_context: &TraceContext,
    ) -> Result<(), PortError> {
        runtime.last_permission_grant_id = None;
        let entries = match &runtime.session_store {
            Some(store) if store.implements(SessionStoreOptionalMethod::SessionEntries) => Some(
                store.session_entries(&runtime.session_id, Some(PERMISSION_FULL_ACCESS_ENTRY))?,
            ),
            _ => None,
        };
        let Some(last_grant) = entries.as_ref().and_then(|entries| entries.last()) else {
            return Ok(());
        };
        let receipt = permission_full_access_receipt_schema().safe_parse(&last_grant.data);
        let parsed = if receipt.success {
            receipt.data.and_then(|data| {
                zc_schema::typed::from_value::<PermissionFullAccessReceipt>(data).ok()
            })
        } else {
            None
        };
        match parsed {
            Some(receipt) if receipt.event.session_id == runtime.session_id => {
                runtime.last_permission_grant_id = Some(receipt.interaction_id);
            }
            _ => {
                if let Some(logger) = &runtime.logger {
                    let mut context = trace_context_to_log_context(trace_context);
                    context.event = Some("session.resume.permission_grant_invalid".to_string());
                    context.module = Some("core.runtime".to_string());
                    context
                        .extra
                        .insert("entryId".to_string(), json!(last_grant.id));
                    context.extra.insert(
                        "reason".to_string(),
                        json!(if receipt.success {
                            "session_mismatch"
                        } else {
                            "invalid_receipt"
                        }),
                    );
                    logger.warn(
                        "Ignoring invalid permission grant marker during session resume",
                        Some(&context),
                    );
                }
            }
        }
        Ok(())
    }
} // mod unverified

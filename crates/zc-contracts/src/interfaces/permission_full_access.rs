//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/permission-full-access.ts`: the
//! persisted receipt of a full-access permission grant.
//!
//! Differences from the TypeScript:
//! - The TypeScript exports no type for the receipt; [`PermissionFullAccessReceipt`] and its
//!   parts are the types its parsed value has (what `permissionFullAccessReceiptSchema.parse`
//!   returns), so that callers read fields instead of JSON.
//! - `timestamp: z.coerce.date()` is epoch milliseconds in Rust and an ISO string in JSON;
//!   the schema yields the ISO string.
//! - The literal fields (`type`, `mode`, `source`) are one-variant enums.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, coerce_date, enum_, literal, number, object, string};

use crate::events::session_events::iso_date;
use crate::interfaces::session_port::CollaborationMode;

/// The session entry type the receipt is stored under.
pub const PERMISSION_FULL_ACCESS_ENTRY: &str = "runtime/permission_full_access";

/// Declares a one-value string enum: the literal type of a discriminator field.
macro_rules! string_literal {
    ($(#[$doc:meta])* $name:ident = $value:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            #[doc = concat!("`\"", $value, "\"`.")]
            #[default]
            #[serde(rename = $value)]
            Value,
        }

        impl $name {
            /// The literal.
            pub const fn as_str(self) -> &'static str {
                $value
            }
        }
    };
}

string_literal!(
    /// The only event type a receipt carries.
    PermissionFullAccessEventType = "session_mode_changed"
);
string_literal!(
    /// The only mode a grant switches to.
    PermissionFullAccessMode = "yolo"
);
string_literal!(
    /// The only source of a grant.
    PermissionFullAccessSource = "command"
);

/// The persisted receipt is the source of truth for retrying an authorisation; when it is
/// corrupt the retry is refused, it must not widen the authorised scope from the current queue.
pub fn permission_full_access_receipt_schema() -> Schema {
    object([
        ("interactionId", string().min(1)),
        (
            "event",
            object([
                ("id", string().min(1)),
                ("sessionId", string().min(1)),
                ("traceId", string().min(1)),
                ("turnId", string().optional()),
                ("type", literal("session_mode_changed")),
                ("timestamp", coerce_date()),
                ("sequenceNumber", number().int().nonnegative()),
                (
                    "payload",
                    object([
                        ("mode", literal("yolo")),
                        ("planEnabled", boolean()),
                        (
                            "previousMode",
                            enum_(&["build", "edit", "yolo", "guarded", "auto", "plan"]),
                        ),
                        ("previousPlanEnabled", boolean()),
                        ("source", literal("command")),
                        (
                            "permissionGrant",
                            object([
                                ("interactionId", string().min(1)),
                                ("queueItemIds", array(string().min(1))),
                            ])
                            .strict(),
                        ),
                    ])
                    .strict(),
                ),
            ])
            .strict(),
        ),
    ])
    .strict()
    .refine(
        |receipt| {
            receipt.get("interactionId")
                == receipt.pointer("/event/payload/permissionGrant/interactionId")
        },
        "Permission grant identity mismatch",
    )
}

/// The type inferred from [`permission_full_access_receipt_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionFullAccessReceipt {
    /// The interaction the grant answers.
    pub interaction_id: String,
    /// The `session_mode_changed` event the grant produced.
    pub event: PermissionFullAccessReceiptEvent,
}

/// The `event` of a [`PermissionFullAccessReceipt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionFullAccessReceiptEvent {
    /// The event id.
    pub id: String,
    /// The session.
    pub session_id: String,
    /// The trace.
    pub trace_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Always `session_mode_changed`.
    #[serde(rename = "type")]
    pub type_: PermissionFullAccessEventType,
    /// When the event happened (epoch milliseconds; an ISO string in JSON).
    #[serde(with = "iso_date")]
    pub timestamp: i64,
    /// The position in the session's event log.
    pub sequence_number: i64,
    /// The mode change.
    pub payload: PermissionFullAccessReceiptPayload,
}

/// The `event.payload` of a [`PermissionFullAccessReceipt`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionFullAccessReceiptPayload {
    /// Always `yolo`.
    pub mode: PermissionFullAccessMode,
    /// Whether plan mode is on after the change.
    pub plan_enabled: bool,
    /// The mode before the change.
    pub previous_mode: CollaborationMode,
    /// Whether plan mode was on before the change.
    pub previous_plan_enabled: bool,
    /// Always `command`.
    pub source: PermissionFullAccessSource,
    /// What the grant covers.
    pub permission_grant: PermissionFullAccessGrant,
}

/// The `permissionGrant` of a receipt payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionFullAccessGrant {
    /// The interaction the grant answers.
    pub interaction_id: String,
    /// The queued inputs the grant covers.
    pub queue_item_ids: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_schema::zod3;

    use super::*;

    fn receipt() -> Value {
        json!({
            "interactionId": "i1",
            "event": {
                "id": "e1",
                "sessionId": "sess_1",
                "traceId": "t1",
                "type": "session_mode_changed",
                "timestamp": "2026-05-11T00:00:00.000Z",
                "sequenceNumber": 4,
                "payload": {
                    "mode": "yolo",
                    "planEnabled": false,
                    "previousMode": "guarded",
                    "previousPlanEnabled": false,
                    "source": "command",
                    "permissionGrant": { "interactionId": "i1", "queueItemIds": ["q1", "q2"] }
                }
            }
        })
    }

    #[test]
    fn a_valid_receipt_parses_and_round_trips() {
        let schema = permission_full_access_receipt_schema();
        let parsed = zod3::parse(&schema, &receipt()).unwrap();
        assert_eq!(parsed, receipt());
        let typed: PermissionFullAccessReceipt = serde_json::from_value(parsed).unwrap();
        assert_eq!(typed.event.timestamp, 1_778_457_600_000);
        assert_eq!(
            typed.event.payload.previous_mode,
            CollaborationMode::Guarded
        );
        assert_eq!(serde_json::to_value(&typed).unwrap(), receipt());
    }

    #[test]
    fn a_numeric_timestamp_is_coerced_to_an_iso_string() {
        let mut value = receipt();
        value["event"]["timestamp"] = json!(1_778_457_600_000_i64);
        let parsed = zod3::parse(&permission_full_access_receipt_schema(), &value).unwrap();
        assert_eq!(parsed, receipt());
    }

    #[test]
    fn a_grant_for_another_interaction_is_refused() {
        let mut value = receipt();
        value["event"]["payload"]["permissionGrant"]["interactionId"] = json!("i2");
        let failure = zod3::safe_parse(&permission_full_access_receipt_schema(), &value);
        assert!(!failure.success);
        let error = failure.error.unwrap();
        assert_eq!(error.issues.len(), 1);
        assert_eq!(
            error.issues[0].message,
            "Permission grant identity mismatch"
        );
        assert!(error.issues[0].path.is_empty());
        // Pinned by lanes/s01/probe_permission_full_access.ts (zod 3.25.76).
        assert_eq!(
            error.issues_json().to_string(),
            r#"[{"code":"custom","message":"Permission grant identity mismatch","path":[]}]"#
        );
    }

    #[test]
    fn unknown_keys_and_wrong_literals_are_refused_with_the_zod3_issues() {
        let schema = permission_full_access_receipt_schema();
        let issues = |value: &Value| {
            zod3::safe_parse(&schema, value)
                .error
                .expect("the value is refused")
                .issues_json()
                .to_string()
        };
        // Pinned by lanes/s01/probe_permission_full_access.ts (zod 3.25.76).
        let mut value = receipt();
        value["event"]["payload"]["extra"] = json!(1);
        assert_eq!(
            issues(&value),
            r#"[{"code":"unrecognized_keys","keys":["extra"],"path":["event","payload"],"message":"Unrecognized key(s) in object: 'extra'"}]"#
        );
        let mut value = receipt();
        value["event"]["payload"]["mode"] = json!("build");
        assert_eq!(
            issues(&value),
            r#"[{"received":"build","code":"invalid_literal","expected":"yolo","path":["event","payload","mode"],"message":"Invalid literal value, expected \"yolo\""}]"#
        );
        let mut value = receipt();
        value["event"]["payload"]["permissionGrant"]["queueItemIds"] = json!([""]);
        assert_eq!(
            issues(&value),
            r#"[{"code":"too_small","minimum":1,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 1 character(s)","path":["event","payload","permissionGrant","queueItemIds",0]}]"#
        );
        let mut value = receipt();
        value["event"]["timestamp"] = json!("nope");
        assert_eq!(
            issues(&value),
            r#"[{"code":"invalid_date","path":["event","timestamp"],"message":"Invalid date"}]"#
        );
    }
}

//! Port of `packages/services/src/zcode-agent/zcodeV4HostCommand.ts` (164 lines): how a host's
//! services write a command of the v4 protocol and read its answer.
//!
//! The screen has a factory of its own beside this one, with a client id that it stores. A host
//! keeps its id in the process: a restarted host is another sender, which does no harm, for the
//! table of done commands is keyed by the command's id.
//!
//! NO DEBUG: [`CreateHostCommandEnvelopeInput`] and [`SendHostCasCommandV4Input`], for a payload
//! holds a user's text. [`ZCodeV4CommandRejectedError`] writes its own: the type, the status and
//! the reason's code, for an answer can carry a result. Its text is the original's and holds the
//! answer's message.
//!
//! Differences:
//! - The time comes from a clock that the caller hands in.
//! - The host's id is made when it is first asked for; the original makes it when the module loads.
//! - [`send_host_cas_command_v4`] takes a cancel token, which the original has not, hands it to
//!   the sender and asks it before every attempt; its firing is `SharedError::Cancelled`, never a
//!   rejected command.
//!
//! Proven by the 1 `host-client`, 6 `uuid`, 1 `types`, 182 `envelope`, 30 `ack` and 14 `cas` rows
//! of lanes/t26/group_f_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::fmt;

use serde_json::Value;
use zc_rt::{CancelToken, Clock};
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol_v4::command::{CommandAck, CommandEnvelope, CommandType};

/// What stands between the answer and the caller's words in the text of a refusal: U+2014 between
/// two spaces (the original's line 96).
const JOINT: &str = "\u{2014}";

/// A UUID of version 7 (RFC 9562): 48 bits of `now` in milliseconds and 74 random ones.
pub fn uuidv7(now: i64) -> String {
    let mut bytes = zc_libs::ids::random_bytes(16);
    bytes[..6].copy_from_slice(&now.to_be_bytes()[2..]);
    bytes[6] = 0x70 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The id of this process as a sender of commands; it stays the same until the process ends.
pub fn get_host_v4_client_id() -> &'static str {
    static HOST_V4_CLIENT_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HOST_V4_CLIENT_ID.get_or_init(|| {
        let now = zc_rt::SystemClock::new().wall_ms();
        format!("host-services-{}", uuidv7(now))
    })
}

/// What a command is made of.
#[derive(Clone, PartialEq)]
pub struct CreateHostCommandEnvelopeInput {
    /// The command.
    pub type_: CommandType,
    /// Its payload.
    pub payload: Value,
    /// The session; `None` for `createSession`.
    pub session_id: Option<String>,
    /// The key under which the command is done once. A prompt that a phone may send again hands in
    /// the id of its input, so that the turn's last event can be matched with the host's queue;
    /// every other command gets a new one.
    pub command_id: Option<String>,
    /// The sender; a phone that sends again keeps its own, else it is this host.
    pub client_id: Option<String>,
    /// The revision that a command of the compare-and-set kind rests on.
    pub base_revision: Option<f64>,
    /// The epoch of the log that a command on a row rests on.
    pub base_log_epoch: Option<String>,
}

/// The envelope of a command; an error where a revision or an epoch is missing that its type needs.
pub fn create_host_command_envelope(
    input: CreateHostCommandEnvelopeInput,
    clock: &dyn Clock,
) -> Result<CommandEnvelope, SharedError> {
    use zc_shared::zcode_protocol_v4::command::{
        COMMANDS_REQUIRING_BASE_REVISION, ROW_TARGETING_COMMANDS,
    };
    let name = input.type_.as_str();
    let base_log_epoch = input.base_log_epoch.filter(|epoch| !epoch.is_empty());
    if COMMANDS_REQUIRING_BASE_REVISION.contains(&input.type_) && input.base_revision.is_none() {
        // Line 66: "is a CAS command and must carry baseRevision (10-protocol-spec, section 6.4)".
        return Err(SharedError::message(format!(
            "command {name} \u{662f} CAS \u{547d}\u{4ee4}\u{ff0c}\u{5fc5}\u{987b}\u{643a}\u{5e26} \
             baseRevision\u{ff08}10-protocol-spec \u{a7}6.4\u{ff09}"
        )));
    }
    if ROW_TARGETING_COMMANDS.contains(&input.type_) && base_log_epoch.is_none() {
        // Line 70: "is a row target command and must carry baseLogEpoch".
        return Err(SharedError::message(format!(
            "command {name} \u{662f} row target \u{547d}\u{4ee4}\u{ff0c}\u{5fc5}\u{987b}\
             \u{643a}\u{5e26} baseLogEpoch"
        )));
    }
    let now = clock.wall_ms();
    Ok(CommandEnvelope {
        ttft: None,
        command_id: input.command_id.unwrap_or_else(|| uuidv7(now)),
        client_id: input
            .client_id
            .unwrap_or_else(|| get_host_v4_client_id().to_owned()),
        session_id: input.session_id,
        base_revision: input.base_revision,
        base_log_epoch,
        type_: input.type_,
        payload: input.payload,
        issued_at: Value::from(now),
    })
}

/// The other side has refused a command (`rejected`, `stale` or `failed`). A caller decides by the
/// answer's reason code, never by the text.
#[derive(Clone, PartialEq)]
pub struct ZCodeV4CommandRejectedError {
    /// The command.
    pub command_type: CommandType,
    /// The answer.
    pub ack: CommandAck,
    /// What the caller was doing.
    pub context_message: String,
}

impl ZCodeV4CommandRejectedError {
    /// The error's name.
    pub const NAME: &'static str = "ZCodeV4CommandRejectedError";
    /// The error's code.
    pub const CODE: &'static str = "ZCODE_V4_COMMAND_REJECTED";
}

impl fmt::Debug for ZCodeV4CommandRejectedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeV4CommandRejectedError")
            .field("command_type", &self.command_type)
            .field("status", &self.ack.status)
            .field("reason_code", &self.ack.reason_code)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for ZCodeV4CommandRejectedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let (command, status) = (self.command_type.as_str(), self.ack.status.as_str());
        write!(f, "v4 command {command} {status}")?;
        if let Some(code) = filled(&self.ack.reason_code) {
            write!(f, " ({code})")?;
        }
        if let Some(message) = filled(&self.ack.message) {
            write!(f, ": {message}")?;
        }
        write!(f, " {JOINT} {}", self.context_message)
    }
}

impl std::error::Error for ZCodeV4CommandRejectedError {}

/// The answer itself when the command is done: `accepted`; `duplicate`, the same command sent
/// again; `noop`, an answer that came after another one had settled the matter. Every other status
/// is the error.
pub fn assert_v4_command_ack_ok(
    command_type: CommandType,
    ack: CommandAck,
    context_message: &str,
) -> Result<CommandAck, Box<ZCodeV4CommandRejectedError>> {
    use zc_shared::zcode_protocol_v4::command::CommandAckStatus as Status;
    if matches!(
        ack.status,
        Status::Accepted | Status::Duplicate | Status::Noop
    ) {
        return Ok(ack);
    }
    Err(Box::new(ZCodeV4CommandRejectedError {
        command_type,
        ack,
        context_message: context_message.to_owned(),
    }))
}

/// Sends a command and answers what came back.
pub type HostCommandSender<'a> =
    &'a dyn Fn(CommandEnvelope, &CancelToken) -> Result<CommandAck, SharedError>;

/// What [`send_host_cas_command_v4`] sends.
pub struct SendHostCasCommandV4Input<'a> {
    /// The sender.
    pub send: HostCommandSender<'a>,
    /// The command.
    pub type_: CommandType,
    /// Its payload.
    pub payload: Value,
    /// The session.
    pub session_id: String,
    /// What the caller is doing, for the error's text.
    pub context_message: String,
    /// How often it is sent at most; 4 when absent.
    pub max_attempts: Option<u32>,
}

/// Why a compare-and-set command was not done.
#[derive(Debug, Clone, PartialEq)]
pub enum HostCasCommandError {
    /// The other side refused it, or it was stale at every attempt.
    Rejected(Box<ZCodeV4CommandRejectedError>),
    /// The sender failed, the envelope could not be made, or the call was cancelled.
    Other(SharedError),
}

impl fmt::Display for HostCasCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostCasCommandError::Rejected(error) => error.fmt(f),
            HostCasCommandError::Other(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for HostCasCommandError {}

/// Sends a command of the compare-and-set kind for a host, which knows no revision: a stale answer
/// always names the revision at its decision, and the next attempt rests on that one. The first
/// attempt asks with revision 0, so that one stale answer is the usual path. Every attempt has a
/// new command id: a stale decision does not enter the table of done commands. A stale answer
/// means here only that something else went on meanwhile, never a conflict; attempts run out only
/// under constant traffic, and then the command counts as refused.
pub fn send_host_cas_command_v4(
    input: &SendHostCasCommandV4Input,
    clock: &dyn Clock,
    cancel: &CancelToken,
) -> Result<CommandAck, HostCasCommandError> {
    use zc_shared::zcode_protocol_v4::command::CommandAckStatus;
    let mut last = CommandAck {
        memory_enabled: None,
        ttft_excluded: None,
        command_id: String::new(),
        status: CommandAckStatus::Stale,
        reason_code: None,
        message: None,
        revision_at_decision: 0.0,
        result: None,
    };
    for _ in 0..input.max_attempts.unwrap_or(4) {
        cancel
            .check()
            .map_err(|error| HostCasCommandError::Other(error.into()))?;
        let envelope = create_host_command_envelope(
            CreateHostCommandEnvelopeInput {
                type_: input.type_,
                payload: input.payload.clone(),
                session_id: Some(input.session_id.clone()),
                command_id: None,
                client_id: None,
                base_revision: Some(last.revision_at_decision),
                base_log_epoch: None,
            },
            clock,
        )
        .map_err(HostCasCommandError::Other)?;
        let ack = (input.send)(envelope, cancel).map_err(HostCasCommandError::Other)?;
        if ack.status != CommandAckStatus::Stale {
            return assert_v4_command_ack_ok(input.type_, ack, &input.context_message)
                .map_err(HostCasCommandError::Rejected);
        }
        last = ack;
    }
    // Line 162: "(stale time after time, no further attempt)".
    let context_message = format!(
        "{}\u{ff08}\u{8fde}\u{7eed} stale\u{ff0c}\u{653e}\u{5f03}\u{91cd}\u{8bd5}\u{ff09}",
        input.context_message
    );
    Err(HostCasCommandError::Rejected(Box::new(
        ZCodeV4CommandRejectedError {
            command_type: input.type_,
            ack: last,
            context_message,
        },
    )))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use serde_json::json;
    use zc_rt::{CancelReason, FakeClock};

    use super::*;

    const NOW: i64 = 1_700_000_000_123;
    /// The character that the rows write as a token, taken from the text of the code.
    const DASH_TOKEN: &str = "@EM@";

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_f_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn is_v7(id: &str) -> bool {
        id.len() == 36
            && id.char_indices().all(|(at, ch)| match at {
                8 | 13 | 18 | 23 => ch == '-',
                14 => ch == '7',
                19 => matches!(ch, '8' | '9' | 'a' | 'b'),
                _ => matches!(ch, '0'..='9' | 'a'..='f'),
            })
    }

    fn form(id: &str) -> &str {
        match id {
            id if id == get_host_v4_client_id() => "HOST",
            id if is_v7(id) => "V7",
            id => id,
        }
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    fn told(message: &str) -> String {
        message.replace(JOINT, DASH_TOKEN)
    }

    #[test]
    fn an_id_has_the_form_of_the_rows() {
        let rows = rows("uuid");
        assert_eq!(rows.len(), 6);
        for row in &rows {
            let now = row["now"].as_i64().expect("a time");
            let id = uuidv7(now);
            assert!(is_v7(&id), "{row}");
            assert_eq!(row["time"], id[..13], "{row}");
            assert_ne!(id, uuidv7(now), "{row}");
        }
        let host = get_host_v4_client_id();
        assert!(host.strip_prefix("host-services-").is_some_and(is_v7));
        assert_eq!(host, get_host_v4_client_id());
    }

    #[test]
    fn an_envelope_is_that_of_the_rows() {
        let types = rows("types");
        let types: Vec<CommandType> =
            serde_json::from_value(types[0]["types"].clone()).expect("every type of the original");
        assert_eq!(types.len(), 35);
        let rows = rows("envelope");
        assert_eq!(rows.len(), 182);
        for (index, row) in rows.iter().enumerate() {
            let input = &row["input"];
            let answer = create_host_command_envelope(
                CreateHostCommandEnvelopeInput {
                    type_: serde_json::from_value(input["type"].clone()).expect("a type"),
                    payload: input["payload"].clone(),
                    session_id: text(&input["sessionId"]),
                    command_id: text(&input["commandId"]),
                    client_id: text(&input["clientId"]),
                    base_revision: input["baseRevision"].as_f64(),
                    base_log_epoch: text(&input["baseLogEpoch"]),
                },
                &FakeClock::new(NOW),
            );
            match answer {
                Ok(envelope) => {
                    assert_eq!(envelope.issued_at, json!(NOW), "row {index}");
                    let mut shown = serde_json::to_value(&envelope).expect("an envelope");
                    let keys: Vec<&String> = shown.as_object().expect("an object").keys().collect();
                    assert_eq!(row["keys"], json!(keys), "row {index}");
                    shown["commandId"] = json!(form(&envelope.command_id));
                    shown["clientId"] = json!(form(&envelope.client_id));
                    shown["issuedAt"] = json!("NOW");
                    assert!(row["answer"] == shown, "row {index}");
                }
                Err(SharedError::Error { name, message }) => {
                    assert_eq!(row["error"]["name"], name, "row {index}");
                    assert_eq!(row["error"]["message"], message, "row {index}");
                }
                Err(_) => panic!("row {index}: another error"),
            }
        }
    }

    #[test]
    fn an_answer_is_judged_as_the_rows_say() {
        let rows = rows("ack");
        assert_eq!(rows.len(), 30);
        for (index, row) in rows.iter().enumerate() {
            let ack: CommandAck = serde_json::from_value(row["ack"].clone()).expect("an answer");
            match assert_v4_command_ack_ok(CommandType::Stop, ack.clone(), "context") {
                Ok(answer) => {
                    assert!(row.get("error").is_none(), "row {index}");
                    assert!(answer == ack, "row {index}");
                }
                Err(error) => {
                    let told = told(&error.to_string());
                    assert_eq!(row["error"]["message"], told, "row {index}");
                    assert_eq!(row["error"]["name"], ZCodeV4CommandRejectedError::NAME);
                    assert_eq!(row["error"]["code"], ZCodeV4CommandRejectedError::CODE);
                    assert_eq!(row["type"], error.command_type.as_str(), "row {index}");
                    assert!(error.ack == ack, "row {index}");
                    assert!(!format!("{error:?}").contains("why"), "row {index}");
                }
            }
        }
    }

    #[test]
    fn a_command_is_sent_again_as_the_rows_say() {
        let rows = rows("cas");
        assert_eq!(rows.len(), 14);
        for (index, row) in rows.iter().enumerate() {
            let sent: RefCell<Vec<CommandEnvelope>> = RefCell::default();
            let send = |envelope: CommandEnvelope, _: &CancelToken| {
                let step = &row["script"][sent.borrow().len()];
                let command_id = envelope.command_id.clone();
                sent.borrow_mut().push(envelope);
                if *step == "throw" {
                    return Err(SharedError::message("the sender's own"));
                }
                let ack = json!({
                    "commandId": command_id, "status": step[0], "revisionAtDecision": step[1],
                });
                Ok(serde_json::from_value(ack).expect("an answer"))
            };
            let input = SendHostCasCommandV4Input {
                send: &send,
                type_: serde_json::from_value(row["type"].clone()).expect("a type"),
                payload: json!({ "a": 1 }),
                session_id: "s".to_owned(),
                context_message: "context".to_owned(),
                max_attempts: row["maxAttempts"]
                    .as_u64()
                    .map(|count| u32::try_from(count).expect("a small count")),
            };
            let answer =
                send_host_cas_command_v4(&input, &FakeClock::new(NOW), &CancelToken::new());

            let sent = sent.borrow();
            let revisions: Vec<Option<f64>> = sent.iter().map(|it| it.base_revision).collect();
            let wanted: Vec<Option<f64>> = row["revisions"]
                .as_array()
                .expect("revisions")
                .iter()
                .map(Value::as_f64)
                .collect();
            assert_eq!(wanted, revisions, "row {index}");
            assert!(sent.iter().all(|it| it.session_id.as_deref() == Some("s")));
            let ids: HashSet<&str> = sent.iter().map(|it| it.command_id.as_str()).collect();
            assert_eq!(row["ids"], ids.len(), "row {index}");
            let shown = |ack: &CommandAck| {
                let mut value = serde_json::to_value(ack).expect("an answer");
                if sent
                    .last()
                    .is_some_and(|it| it.command_id == ack.command_id)
                {
                    value["commandId"] = json!("LAST");
                }
                value
            };
            match answer {
                Ok(ack) => assert_eq!(row["answer"], shown(&ack), "row {index}"),
                Err(HostCasCommandError::Rejected(error)) => {
                    let told = told(&error.to_string());
                    assert_eq!(row["error"]["message"], told, "row {index}");
                    assert_eq!(row["error"]["ack"], shown(&error.ack), "row {index}");
                }
                Err(HostCasCommandError::Other(error)) => {
                    assert!(row["error"].get("ack").is_none(), "row {index}");
                    assert_eq!(row["error"]["message"], error.to_string(), "row {index}");
                }
            }
        }

        let input = SendHostCasCommandV4Input {
            send: &|_, _| panic!("a cancelled call sends nothing"),
            type_: CommandType::Stop,
            payload: json!({}),
            session_id: "s".to_owned(),
            context_message: "context".to_owned(),
            max_attempts: None,
        };
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        assert!(matches!(
            send_host_cas_command_v4(&input, &FakeClock::new(NOW), &cancel),
            Err(HostCasCommandError::Other(SharedError::Cancelled(_)))
        ));
    }
}

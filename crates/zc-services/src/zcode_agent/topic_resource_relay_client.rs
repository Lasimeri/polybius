//! Port of `packages/services/src/zcode-agent/topicResourceRelayClient.ts` (88 lines).
//!
//! The remote side of the way that carries an attachment of a bot's topic: it asks the relay of
//! the host (`topic_resource_relay.rs`) for what the attachment is, fetches it chunk by chunk,
//! checks the count, the sizes and the hash, and answers it whole or not at all. One call carries
//! one chunk, for the connection has a limit for a frame.
//!
//! [`TopicResourceRelayChannel`] STANDS IN FOR `IChannel` of `packages/rpc` until crates/zc-rpc
//! carries a channel. It has the one method that this file calls. No implementation of it is
//! built here.
//!
//! What a caller has to know, all shown by the rows:
//! - A failure behind the beginning, a cancellation too, sends the relay a `cancel` for the
//!   transfer. A request that the schema refuses, or a token that has fired before, sends nothing.
//! - An answer that its schema refuses is the error, also when the token fired during that call.
//! - `valid` and `completed` count only as the JSON value true.
//!
//! Differences:
//! - The calls block. The `cancel` after a failure runs on a thread of its own, named
//!   `topic-resource-cancel`, so that a channel which hangs in it does not hold the caller's
//!   answer. Its token never fires, as the original gives it none; a channel that never returns
//!   from it holds that thread. Where the thread cannot be started the call is left out: the relay
//!   closes the transfer by its own limit of time, or when the connection ends.
//! - The channel gets the caller's own token, where the original makes one that follows the signal.
//! - An error of the channel that reports the cancellation, behind a token that has fired, is the
//!   cancellation with the token's reason. Any other error of the channel is the answer, also
//!   behind a fired token.
//!
//! No Debug: [`TopicResourceRelayClientError`], for it can hold a channel's own text. The texts of
//! this file name no file and quote no byte; what a schema refuses is named by its member. The
//! attachment that a read answers is a type of zc-shared with a debug text: do not print it.
//!
//! Proven by the 39 `read` and 11 `validate` rows of lanes/t26/topic_resource_client_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fmt;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use zc_libs::codec::{base64_decode_lenient, base64_encode};
use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken};
use zc_schema::SchemaError;
use zc_schema::typed::parse_as;
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::{
    TOPIC_RESOURCE_RELAY_CHUNK_BYTES, zcode_topic_resource_relay_chunk_schema,
    zcode_topic_resource_relay_metadata_schema, zcode_topic_resource_relay_request_schema,
};
use zc_shared::zcode_task_types_core::{
    ZCodePromptAttachment, ZCodePromptFileAttachment, ZCodePromptFileKind,
};

/// What the relay says of the resource. The schema has checked that both numbers are whole, not
/// negative and small; they are read as JavaScript's numbers, so that `5.0` is 5 here too.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    file_name: String,
    mime: String,
    bytes: f64,
    total_chunks: f64,
    checksum: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    data_base64: String,
}

fn go_on(cancel: &CancelToken) -> Result<(), TopicResourceRelayClientError> {
    match cancel.reason() {
        Some(reason) => Err(TopicResourceRelayClientError::Cancelled(reason)),
        None => Ok(()),
    }
}

fn ask(
    channel: &dyn TopicResourceRelayChannel,
    command: &str,
    argument: &Value,
    cancel: &CancelToken,
) -> Result<Value, TopicResourceRelayClientError> {
    channel
        .call(command, argument, cancel)
        .map_err(|error| match (error, cancel.reason()) {
            (SharedError::Cancelled(_), Some(reason)) => {
                TopicResourceRelayClientError::Cancelled(reason)
            }
            (error, _) => TopicResourceRelayClientError::Channel(error),
        })
}

/// Asks the relay whether the request may still have its resource.
pub fn validate_topic_resource_from_relay(
    channel: &dyn TopicResourceRelayChannel,
    value: &Value,
    cancel: &CancelToken,
) -> Result<(), TopicResourceRelayClientError> {
    let request = zcode_topic_resource_relay_request_schema()
        .parse(value)
        .map_err(TopicResourceRelayClientError::InvalidRequest)?;
    go_on(cancel)?;
    let answer = ask(channel, "validate", &request, cancel)?;
    go_on(cancel)?;
    if answer["valid"] != true {
        return Err(TopicResourceRelayClientError::AuthorizationUnavailable);
    }
    Ok(())
}

/// Fetches the resource of the request through the relay and answers it as a file.
pub fn read_topic_resource_from_relay(
    channel: &Arc<dyn TopicResourceRelayChannel>,
    value: &Value,
    cancel: &CancelToken,
) -> Result<ZCodePromptAttachment, TopicResourceRelayClientError> {
    let request = zcode_topic_resource_relay_request_schema()
        .parse(value)
        .map_err(TopicResourceRelayClientError::InvalidRequest)?;
    let key = json!({ "requestId": request["requestId"], "taskId": request["taskId"] });
    go_on(cancel)?;
    let result = transfer(&**channel, &request, &key, cancel);
    if result.is_err() {
        clean_up(Arc::clone(channel), key);
    }
    result
}

fn transfer(
    channel: &dyn TopicResourceRelayChannel,
    request: &Value,
    key: &Value,
    cancel: &CancelToken,
) -> Result<ZCodePromptAttachment, TopicResourceRelayClientError> {
    let answer = ask(channel, "begin", request, cancel)?;
    let metadata: Metadata = parse_as(&zcode_topic_resource_relay_metadata_schema(), &answer)
        .map_err(TopicResourceRelayClientError::InvalidMetadata)?;
    go_on(cancel)?;
    let size = metadata.bytes as u64;
    let count = size.div_ceil(TOPIC_RESOURCE_RELAY_CHUNK_BYTES);
    if metadata.total_chunks as u64 != count {
        return Err(TopicResourceRelayClientError::InvalidChunkCount);
    }
    let mut data = Vec::new();
    for index in 0..count {
        go_on(cancel)?;
        let mut argument = key.clone();
        argument["index"] = index.into();
        let answer = ask(channel, "chunk", &argument, cancel)?;
        let chunk: Chunk = parse_as(&zcode_topic_resource_relay_chunk_schema(), &answer)
            .map_err(TopicResourceRelayClientError::InvalidChunk)?;
        go_on(cancel)?;
        let bytes = base64_decode_lenient(&chunk.data_base64);
        let left = size - index * TOPIC_RESOURCE_RELAY_CHUNK_BYTES;
        if bytes.len() as u64 != left.min(TOPIC_RESOURCE_RELAY_CHUNK_BYTES)
            || base64_encode(&bytes) != chunk.data_base64
        {
            return Err(TopicResourceRelayClientError::InvalidChunkData);
        }
        data.extend_from_slice(&bytes);
    }
    let hash = ring::digest::digest(&ring::digest::SHA256, &data);
    let hash: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if metadata.checksum != format!("sha256:{hash}") {
        return Err(TopicResourceRelayClientError::ChecksumMismatch);
    }
    let answer = ask(channel, "finish", key, cancel)?;
    go_on(cancel)?;
    if answer["completed"] != true {
        return Err(TopicResourceRelayClientError::CompletionUnavailable);
    }
    Ok(ZCodePromptAttachment::File(ZCodePromptFileAttachment {
        kind: ZCodePromptFileKind::Value,
        filename: metadata.file_name,
        mime_type: metadata.mime,
        size_bytes: size,
        source_kind: None,
        message_count: None,
        data_base64: Some(base64_encode(&data)),
        text_content: None,
        local_path: None,
    }))
}

/// Tells the relay that nobody waits for this transfer any more. The relay has its own limit of
/// time and closes the transfer with its connection: a cleanup that is lost gives out no half
/// file.
fn clean_up(channel: Arc<dyn TopicResourceRelayChannel>, key: Value) {
    let _cleanup = Registry::global().try_spawn("topic-resource-cancel", move || {
        let _lost = channel.call("cancel", &key, &CancelToken::new());
    });
}

/// The channel to the relay of the host.
pub trait TopicResourceRelayChannel: Send + Sync {
    /// Sends a command with its argument and waits for the answer. It should return soon after
    /// `cancel` fires: a channel that does not heed it holds its caller longer.
    fn call(
        &self,
        command: &str,
        argument: &Value,
        cancel: &CancelToken,
    ) -> Result<Value, SharedError>;
}

/// Why a resource did not come.
pub enum TopicResourceRelayClientError {
    /// The caller's token has fired.
    Cancelled(CancelReason),
    /// The schema refused the request.
    InvalidRequest(SchemaError),
    /// The schema refused what the relay says of the resource.
    InvalidMetadata(SchemaError),
    /// The number of chunks does not fit the size.
    InvalidChunkCount,
    /// The schema refused a chunk.
    InvalidChunk(SchemaError),
    /// A chunk has another size, or its base64 is not what its bytes give.
    InvalidChunkData,
    /// The bytes have another hash.
    ChecksumMismatch,
    /// The relay did not say that the transfer is complete.
    CompletionUnavailable,
    /// The relay did not say that the request is valid.
    AuthorizationUnavailable,
    /// The channel failed.
    Channel(SharedError),
}

impl fmt::Display for TopicResourceRelayClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            TopicResourceRelayClientError::Cancelled(reason) => return reason.fmt(f),
            TopicResourceRelayClientError::InvalidRequest(error)
            | TopicResourceRelayClientError::InvalidMetadata(error)
            | TopicResourceRelayClientError::InvalidChunk(error) => return error.fmt(f),
            TopicResourceRelayClientError::Channel(error) => return error.fmt(f),
            TopicResourceRelayClientError::InvalidChunkCount => {
                "Invalid topic resource chunk count"
            }
            TopicResourceRelayClientError::InvalidChunkData => {
                "Invalid topic resource chunk encoding or size"
            }
            TopicResourceRelayClientError::ChecksumMismatch => "Topic resource checksum mismatch",
            TopicResourceRelayClientError::CompletionUnavailable => {
                "Topic resource completion unavailable"
            }
            TopicResourceRelayClientError::AuthorizationUnavailable => {
                "Topic resource authorization unavailable"
            }
        };
        f.write_str(text)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use serde_json::json;
    use zc_libs::codec::base64_encode;
    use zc_rt::cancel::CancelGuard;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/topic_resource_client_probe.out");
    const LIMIT: Duration = Duration::from_secs(5);

    struct Call {
        command: String,
        argument: Value,
        heard: Arc<AtomicBool>,
        _listener: CancelGuard,
    }

    /// The channel of a row: it gives the row's replies one after the other, then null.
    struct Replies {
        replies: Vec<Value>,
        caller: CancelToken,
        calls: Mutex<Vec<Call>>,
        called: Condvar,
    }

    impl TopicResourceRelayChannel for Replies {
        fn call(
            &self,
            command: &str,
            argument: &Value,
            cancel: &CancelToken,
        ) -> Result<Value, SharedError> {
            let heard = Arc::new(AtomicBool::new(false));
            let hears = Arc::clone(&heard);
            let listener = cancel.on_cancel(move |_| hears.store(true, Ordering::SeqCst));
            let number = {
                let mut calls = self.calls.lock().expect("no call panics with the list");
                calls.push(Call {
                    command: command.to_string(),
                    argument: argument.clone(),
                    heard,
                    _listener: listener,
                });
                calls.len() - 1
            };
            self.called.notify_all();
            let reply = self.replies.get(number).cloned().unwrap_or_default();
            if reply["abort"] == true {
                self.caller.cancel(CancelReason::Other("stopped".into()));
            }
            if let Some(message) = reply["fail"].as_str() {
                return Err(SharedError::message(message));
            }
            Ok(match reply["filled"].as_u64() {
                Some(bytes) => json!({ "dataBase64": base64_encode(&vec![0x61; bytes as usize]) }),
                None => reply["answer"].clone(),
            })
        }
    }

    /// A long text of base64 as the record writes it.
    fn short(mut file: Value) -> Value {
        if let Some(data) = file["dataBase64"].as_str().filter(|data| data.len() > 64) {
            let hash = ring::digest::digest(&ring::digest::SHA256, data.as_bytes());
            let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            file["dataBase64"] = json!({ "length": data.len(), "sha256": hash });
        }
        file
    }

    /// What of a row does not come out as the original's, without a value of it.
    fn faults(row: &Value) -> Vec<&'static str> {
        let caller = CancelToken::new();
        if row["aborted"] == true {
            caller.cancel(CancelReason::Other("stopped".into()));
        }
        let replies = Arc::new(Replies {
            replies: row["replies"].as_array().expect("a list").clone(),
            caller: caller.clone(),
            calls: Mutex::default(),
            called: Condvar::new(),
        });
        let channel: Arc<dyn TopicResourceRelayChannel> = replies.clone();
        let ended = if row["kind"] == "read" {
            read_topic_resource_from_relay(&channel, &row["value"], &caller)
                .map(|file| short(serde_json::to_value(file).expect("a file is JSON")))
        } else {
            validate_topic_resource_from_relay(&*channel, &row["value"], &caller)
                .map(|()| Value::Null)
        };
        let wanted = row["calls"].as_array().expect("a list");
        let cleans = wanted.iter().any(|call| call["command"] == "cancel");
        // A thread that still holds the channel is a cleanup that has not called yet; one that has
        // let go of it has called. So a cleanup that no row wants is seen in either case.
        let idle = Arc::strong_count(&replies) == 2;
        let calls = replies
            .called
            .wait_timeout_while(
                replies.calls.lock().expect("no call panics with the list"),
                LIMIT,
                |calls| cleans && calls.len() < wanted.len(),
            )
            .expect("no call panics with the list")
            .0;
        let mut faults = Vec::new();
        match ended {
            Ok(result) if row.get("result") != Some(&result) => faults.push("the result"),
            Err(error) if row["error"] != error.to_string() => faults.push("the error"),
            _ => {}
        }
        if !cleans && !idle {
            faults.push("a cleanup");
        }
        if calls.len() != wanted.len() {
            faults.push("the number of calls");
        }
        // The record's `token` says whether a call came with one. Here every call has one, and the
        // cleanup's is known by `heard`: it stays silent behind a caller's token that has fired.
        for (call, wanted) in calls.iter().zip(wanted) {
            if wanted["command"] != call.command {
                faults.push("a command");
            }
            if wanted["argument"] != call.argument {
                faults.push("an argument");
            }
            if wanted["heard"] != call.heard.load(Ordering::SeqCst) {
                faults.push("a token");
            }
        }
        faults
    }

    #[test]
    fn the_rows_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] != "meta")
            .collect();
        assert_eq!(rows.len(), 50);
        let wrong: Vec<String> = rows
            .iter()
            .map(|row| (row, faults(row)))
            .filter(|(_, faults)| !faults.is_empty())
            .map(|(row, faults)| format!("{} {}: {faults:?}", row["kind"], row["name"]))
            .collect();
        assert!(wrong.is_empty(), "{} of 50 failed: {wrong:#?}", wrong.len());
    }

    #[derive(Default)]
    struct Latch {
        entered: bool,
        released: bool,
        /// Whether the cleanup saw the release, or came to its limit of time.
        ended: Option<bool>,
    }

    /// A channel that refuses the beginning and hangs in the cleanup until the latch opens.
    #[derive(Default)]
    struct Hanging {
        latch: Mutex<Latch>,
        moved: Condvar,
    }

    impl Hanging {
        fn change(&self, change: impl FnOnce(&mut Latch)) {
            change(&mut self.latch.lock().expect("nothing panics with the latch"));
            self.moved.notify_all();
        }

        /// Waits until the latch stands so, and says whether it does.
        fn wait_until(&self, reached: impl Fn(&Latch) -> bool) -> bool {
            let latch = self.latch.lock().expect("nothing panics with the latch");
            let (latch, _) = self
                .moved
                .wait_timeout_while(latch, LIMIT, |latch| !reached(latch))
                .expect("nothing panics with the latch");
            reached(&latch)
        }
    }

    impl TopicResourceRelayChannel for Hanging {
        fn call(&self, command: &str, _: &Value, _: &CancelToken) -> Result<Value, SharedError> {
            if command == "cancel" {
                self.change(|latch| latch.entered = true);
                let released = self.wait_until(|latch| latch.released);
                self.change(|latch| latch.ended = Some(released));
            }
            Err(SharedError::message("refused"))
        }
    }

    fn request() -> Value {
        json!({
            "requestId": "r",
            "taskId": "t",
            "inputId": "i",
            "authorizationId": "a",
            "messageId": "m",
            "resourceIndex": 0,
            "workspacePath": "/work",
            "workspaceIdentity": "ssh://host/work",
            "remoteSessionId": "remote",
        })
    }

    /// A channel whose every call reports a stop, with a reason that is not the caller's.
    struct Stopped {
        caller: Option<CancelToken>,
    }

    impl TopicResourceRelayChannel for Stopped {
        fn call(&self, _: &str, _: &Value, _: &CancelToken) -> Result<Value, SharedError> {
            if let Some(caller) = &self.caller {
                caller.cancel(CancelReason::User);
            }
            Err(SharedError::Cancelled(CancelReason::Shutdown))
        }
    }

    #[test]
    fn a_channel_that_reports_the_stop() {
        let caller = CancelToken::new();
        let stopped = Stopped {
            caller: Some(caller.clone()),
        };
        let error = validate_topic_resource_from_relay(&stopped, &request(), &caller).err();
        assert!(
            matches!(
                error,
                Some(TopicResourceRelayClientError::Cancelled(CancelReason::User))
            ),
            "behind a fired token the reason is the token's"
        );
        let stopped = Stopped { caller: None };
        let error =
            validate_topic_resource_from_relay(&stopped, &request(), &CancelToken::new()).err();
        assert!(
            matches!(error, Some(TopicResourceRelayClientError::Channel(_))),
            "a stop that the caller did not ask for is the channel's error"
        );
    }

    #[test]
    fn a_whole_number_may_be_written_with_a_point() {
        let hash = ring::digest::digest(&ring::digest::SHA256, b"");
        let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let channel: Arc<dyn TopicResourceRelayChannel> = Arc::new(Replies {
            replies: vec![
                json!({ "answer": {
                    "fileName": "a.txt",
                    "mime": "text/plain",
                    "bytes": 0.0,
                    "totalChunks": 0.0,
                    "checksum": format!("sha256:{hash}"),
                } }),
                json!({ "answer": { "completed": true } }),
            ],
            caller: CancelToken::new(),
            calls: Mutex::default(),
            called: Condvar::new(),
        });
        let file = read_topic_resource_from_relay(&channel, &request(), &CancelToken::new());
        assert!(file.is_ok(), "an empty file with 0.0 bytes comes");
    }

    #[test]
    fn a_cleanup_that_hangs_does_not_hold_the_answer() {
        let hanging = Arc::new(Hanging::default());
        let channel: Arc<dyn TopicResourceRelayChannel> = hanging.clone();
        let error = read_topic_resource_from_relay(&channel, &request(), &CancelToken::new()).err();
        assert!(
            error.is_some_and(|error| error.to_string() == "refused"),
            "the answer is the channel's error"
        );
        assert!(
            hanging.wait_until(|latch| latch.entered),
            "the cleanup is called"
        );
        hanging.change(|latch| latch.released = true);
        assert!(
            hanging.wait_until(|latch| latch.ended == Some(true)),
            "the caller had its answer while the cleanup hung"
        );
    }
}

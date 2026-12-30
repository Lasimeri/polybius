//! Port of `packages/services/src/zcode-agent/topicResourceRelay.ts` (138 lines).
//!
//! The host's half of the way that carries an attachment of a bot's topic to a remote connection:
//! `begin` fetches it and answers what it is, `chunk` hands out its bytes piece by piece, `finish`
//! ends the transfer. The relay keeps the bytes of at most two transfers in memory and refuses a
//! third, so it is no second queue. Each remote connection has a relay of its own. It opens
//! nothing and asks no provider itself. NO IMPLEMENTATION OF THE PORT `read` IS BUILT: the way to
//! a bot provider's attachment waits on the owner of this program.
//!
//! What a caller has to know, all shown by the rows:
//! - The port `validate` is asked again before every answer that gives something away.
//! - A failure closes the whole transfer. So does a `chunk` that comes before the bytes are there
//!   or asks for one that does not exist, and so does a `finish` that comes too early.
//! - One limit of 120 s covers a transfer from its beginning, the time between the calls too.
//! - A closed id is free at once, while the port call of the old transfer may still run. What that
//!   call brings later does not touch the new transfer.
//!
//! A PORT THAT DOES NOT HEED ITS TOKEN HOLDS ITS CALLER LONGER: the call to the relay ends when
//! the port returns.
//!
//! Differences:
//! - The calls block, as the original takes no signal: [`TopicResourceRelay::cancel`],
//!   [`TopicResourceRelay::dispose`] and the limit stop them. The clock is handed in.
//! - The token that [`TopicResourceRelay::begin`] takes is the port's own: a caller that cancels
//!   the key when its token fires finds nothing where the token fires before the transfer is
//!   entered, a moment that the original's one thread does not have. So `begin` looks at the token
//!   once, directly behind the entry, and hands it to no port.
//! - A port that ends with the cancellation of its own token gets the relay's "Topic resource
//!   transfer closed", which the original's ports pass on as the reason of their signal. Any other
//!   error of a port is the answer.
//! - The last look whether a transfer is open and the step it guards are one step under one lock
//!   (read, not probed: no test stands between the two). A chunk is encoded behind that lock: THE
//!   BYTES OF A CLOSED TRANSFER LIVE until the chunk calls that took them have ended.
//! - The port `reply` has a default body that answers None, where the original's member is
//!   optional.
//!
//! No Debug: the relay, its transfers, the metadata, the chunk and [`TopicResourceRelayError`],
//! for they hold a file's name or bytes, or a port's own text. The texts of this file name no file
//! and quote no byte; what a schema refuses is named by its member.
//!
//! Proven by the 55 `script` rows of lanes/t26/topic_resource_relay_probe.out, the 5 cases of the
//! original's own test among them (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_libs::codec::{base64_decode_lenient, base64_encode};
use zc_rt::clock::Scheduled;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::SchemaError;
use zc_schema::typed::parse_as;
use zc_shared::channel_mention::{ChannelReplyHostRequest, ChannelReplyResult};
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::{
    TOPIC_RESOURCE_RELAY_CHUNK_BYTES, ZCodeTopicResourceRelayRequest,
    zcode_topic_resource_relay_chunk_request_schema, zcode_topic_resource_relay_key_schema,
    zcode_topic_resource_relay_metadata_schema, zcode_topic_resource_relay_request_schema,
};
use zc_shared::zcode_protocol_v4::PROTOCOL_V4_LIMITS;
use zc_shared::zcode_task_types_core::ZCodePromptAttachment;

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
const TRANSFERS_AT_ONCE: usize = 2;
const CHUNK_BYTES: usize = TOPIC_RESOURCE_RELAY_CHUNK_BYTES as usize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    request_id: String,
    task_id: String,
}

#[derive(Deserialize)]
struct ChunkRequest {
    #[serde(flatten)]
    key: Key,
    index: usize,
}

struct Transfer {
    request: ZCodeTopicResourceRelayRequest,
    token: CancelToken,
}

/// What the relay keeps of an open transfer. A transfer is open as long as its entry is there.
struct Entry {
    transfer: Arc<Transfer>,
    timer: Option<Scheduled>,
    data: Option<Arc<Vec<u8>>>,
}

impl Entry {
    /// Fires the token of a transfer whose entry was taken out. Called without the lock, for the
    /// token calls its listeners.
    fn close(self) {
        self.transfer.token.cancel(CancelReason::Shutdown);
    }
}

#[derive(Default)]
struct State {
    disposed: bool,
    transfers: HashMap<String, Entry>,
}

impl State {
    /// The entry of this very transfer, and not that of a later one with the same id.
    fn open(&mut self, transfer: &Arc<Transfer>) -> Result<&mut Entry, TopicResourceRelayError> {
        self.transfers
            .get_mut(&transfer.request.request_id)
            .filter(|entry| Arc::ptr_eq(&entry.transfer, transfer))
            .ok_or(TopicResourceRelayError::TransferClosed)
    }

    fn take(&mut self, transfer: &Arc<Transfer>) -> Result<Entry, TopicResourceRelayError> {
        self.open(transfer)?;
        self.transfers
            .remove(&transfer.request.request_id)
            .ok_or(TopicResourceRelayError::TransferClosed)
    }

    fn lookup(&self, key: &Key) -> Result<&Entry, TopicResourceRelayError> {
        self.transfers
            .get(&key.request_id)
            .filter(|entry| !self.disposed && entry.transfer.request.task_id == key.task_id)
            .ok_or(TopicResourceRelayError::Unavailable)
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Closes a transfer unless it is closed already.
fn release(state: &Mutex<State>, transfer: &Arc<Transfer>) {
    let entry = lock(state).take(transfer);
    if let Ok(entry) = entry {
        entry.close();
    }
}

/// The name, the type and the base64 of an attachment.
fn parts(attachment: ZCodePromptAttachment) -> (String, String, Option<String>) {
    match attachment {
        ZCodePromptAttachment::Image(it) => (it.filename, it.mime_type, it.data_base64),
        ZCodePromptAttachment::Audio(it) => (it.filename, it.mime_type, it.data_base64),
        ZCodePromptAttachment::Video(it) => (it.filename, it.mime_type, it.data_base64),
        ZCodePromptAttachment::Pdf(it) => (it.filename, it.mime_type, it.data_base64),
        ZCodePromptAttachment::File(it) => (it.filename, it.mime_type, it.data_base64),
    }
}

/// Decodes an attachment that is not too large and says what it is.
fn unpack(
    attachment: ZCodePromptAttachment,
) -> Result<(Vec<u8>, TopicResourceRelayMetadata), TopicResourceRelayError> {
    let longest = PROTOCOL_V4_LIMITS.attachment_max_bytes.div_ceil(3) as usize * 4;
    let (file_name, mime, encoded) = parts(attachment);
    let encoded = encoded
        // The original counts UTF-16 units, which only a text that is no base64 has fewer of.
        .filter(|text| text.len() <= longest || text.encode_utf16().count() <= longest)
        .ok_or(TopicResourceRelayError::TooLarge)?;
    let data = base64_decode_lenient(&encoded);
    if base64_encode(&data) != encoded {
        return Err(TopicResourceRelayError::InvalidEncoding);
    }
    let hash = ring::digest::digest(&ring::digest::SHA256, &data);
    let hash: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let metadata = TopicResourceRelayMetadata {
        file_name,
        mime,
        bytes: data.len() as u64,
        total_chunks: data.len().div_ceil(CHUNK_BYTES) as u64,
        checksum: format!("sha256:{hash}"),
    };
    serde_json::to_value(&metadata)
        .map_err(|error| SchemaError::custom(error.to_string()))
        .and_then(|value| zcode_topic_resource_relay_metadata_schema().parse(&value))
        .map_err(TopicResourceRelayError::InvalidMetadata)?;
    Ok((data, metadata))
}

/// The relay of one remote connection.
pub struct TopicResourceRelay {
    ports: Arc<dyn TopicResourceRelayDependencies>,
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<State>>,
}

impl TopicResourceRelay {
    /// A relay over `ports`, with its limit of time by `clock`.
    pub fn new(ports: Arc<dyn TopicResourceRelayDependencies>, clock: Arc<dyn Clock>) -> Self {
        TopicResourceRelay {
            ports,
            clock,
            state: Arc::default(),
        }
    }

    /// A port's failure. One that only reports the end of this transfer is that end's own error.
    fn failed(transfer: &Transfer, error: SharedError) -> TopicResourceRelayError {
        if error.is_cancelled() && transfer.token.is_cancelled() {
            TopicResourceRelayError::TransferClosed
        } else {
            TopicResourceRelayError::Port(error)
        }
    }

    fn validate(&self, transfer: &Transfer) -> Result<(), TopicResourceRelayError> {
        self.ports
            .validate(&transfer.request, &transfer.token)
            .map_err(|error| Self::failed(transfer, error))
    }

    fn fetch(
        &self,
        transfer: &Arc<Transfer>,
    ) -> Result<TopicResourceRelayMetadata, TopicResourceRelayError> {
        self.validate(transfer)?;
        lock(&self.state).open(transfer)?;
        let attachment = self
            .ports
            .read(&transfer.request, &transfer.token)
            .map_err(|error| Self::failed(transfer, error))?;
        lock(&self.state).open(transfer)?;
        let (data, metadata) = unpack(attachment)?;
        self.validate(transfer)?;
        lock(&self.state).open(transfer)?.data = Some(Arc::new(data));
        Ok(metadata)
    }

    /// Opens a transfer, fetches its attachment and answers what it is. Where `cancel` has fired
    /// when the transfer is entered, it is closed again and no port is called; later the caller
    /// closes it by [`TopicResourceRelay::cancel`].
    pub fn begin(
        &self,
        value: &Value,
        cancel: &CancelToken,
    ) -> Result<TopicResourceRelayMetadata, TopicResourceRelayError> {
        let request: ZCodeTopicResourceRelayRequest =
            parse_as(&zcode_topic_resource_relay_request_schema(), value)
                .map_err(TopicResourceRelayError::InvalidRequest)?;
        let id = request.request_id.clone();
        let transfer = Arc::new(Transfer {
            request,
            token: CancelToken::new(),
        });
        {
            let mut state = lock(&self.state);
            if state.disposed {
                return Err(TopicResourceRelayError::ConnectionClosed);
            }
            if state.transfers.contains_key(&id) {
                return Err(TopicResourceRelayError::AlreadyActive);
            }
            if state.transfers.len() >= TRANSFERS_AT_ONCE {
                return Err(TopicResourceRelayError::Busy);
            }
            let entry = Entry {
                transfer: Arc::clone(&transfer),
                timer: None,
                data: None,
            };
            state.transfers.insert(id, entry);
        }
        // Behind the entry: a token that fires from here on finds the transfer.
        if cancel.is_cancelled() {
            release(&self.state, &transfer);
            return Err(TopicResourceRelayError::TransferClosed);
        }
        let (state, timed) = (Arc::downgrade(&self.state), Arc::clone(&transfer));
        let mut timer = Some(self.clock.schedule(
            TRANSFER_TIMEOUT,
            Box::new(move || {
                if let Some(state) = state.upgrade() {
                    release(&state, &timed);
                }
            }),
        ));
        if let Ok(entry) = lock(&self.state).open(&transfer) {
            entry.timer = timer.take();
        }
        // A transfer that was closed meanwhile needs no limit any more.
        drop(timer);
        let result = self.fetch(&transfer);
        if result.is_err() {
            release(&self.state, &transfer);
        }
        result
    }

    /// Answers one chunk of a transfer whose bytes are there.
    pub fn chunk(&self, value: &Value) -> Result<TopicResourceRelayChunk, TopicResourceRelayError> {
        let ChunkRequest { key, index } =
            parse_as(&zcode_topic_resource_relay_chunk_request_schema(), value)
                .map_err(TopicResourceRelayError::InvalidRequest)?;
        let transfer = Arc::clone(&lock(&self.state).lookup(&key)?.transfer);
        let data = self.validate(&transfer).and_then(|()| {
            lock(&self.state)
                .open(&transfer)?
                .data
                .clone()
                .filter(|data| index < data.len().div_ceil(CHUNK_BYTES))
                .ok_or(TopicResourceRelayError::ChunkUnavailable)
        });
        match data {
            Ok(data) => {
                let from = index * CHUNK_BYTES;
                let to = data.len().min(from + CHUNK_BYTES);
                Ok(TopicResourceRelayChunk {
                    data_base64: base64_encode(&data[from..to]),
                })
            }
            Err(error) => {
                release(&self.state, &transfer);
                Err(error)
            }
        }
    }

    /// Ends a transfer, whether it answers an error or not. Without one the other side has all.
    pub fn finish(
        &self,
        value: &Value,
    ) -> Result<TopicResourceRelayCompletion, TopicResourceRelayError> {
        let key: Key = parse_as(&zcode_topic_resource_relay_key_schema(), value)
            .map_err(TopicResourceRelayError::InvalidRequest)?;
        let (transfer, ready) = {
            let state = lock(&self.state);
            let entry = state.lookup(&key)?;
            (Arc::clone(&entry.transfer), entry.data.is_some())
        };
        let answer = if ready {
            self.validate(&transfer)
        } else {
            Err(TopicResourceRelayError::NotReady)
        };
        let entry = lock(&self.state).take(&transfer);
        // An error of the port goes before the news that the transfer was closed meanwhile.
        answer
            .and(entry.map(Entry::close))
            .map(|()| TopicResourceRelayCompletion { completed: true })
    }

    /// Closes a transfer of this task. The answer is whether there was one; the error is that of a
    /// key which the schema refuses.
    pub fn cancel(&self, value: &Value) -> Result<bool, TopicResourceRelayError> {
        let key: Key = parse_as(&zcode_topic_resource_relay_key_schema(), value)
            .map_err(TopicResourceRelayError::InvalidRequest)?;
        let entry = {
            let mut state = lock(&self.state);
            if state.lookup(&key).is_err() {
                return Ok(false);
            }
            state.transfers.remove(&key.request_id)
        };
        if let Some(entry) = entry {
            entry.close();
        }
        Ok(true)
    }

    /// The connection is closed: every transfer is closed and no other begins.
    pub fn dispose(&self) {
        let transfers = {
            let mut state = lock(&self.state);
            state.disposed = true;
            std::mem::take(&mut state.transfers)
        };
        for entry in transfers.into_values() {
            entry.close();
        }
    }
}

/// The answer to a `finish`: `{ "completed": true }`. Only [`TopicResourceRelay::finish`] makes
/// one, so it never says anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TopicResourceRelayCompletion {
    completed: bool,
}

/// The ports of a relay. Each gets the token of its transfer and should return soon after it
/// fires: a port that does not heed it holds its caller longer.
pub trait TopicResourceRelayDependencies: Send + Sync {
    /// Sends a reply into a bot's channel. None says that this host has no such port, which is
    /// what a host without one answers. The relay itself never calls it.
    fn reply(
        &self,
        request: &ChannelReplyHostRequest,
        cancel: &CancelToken,
    ) -> Option<Result<ChannelReplyResult, SharedError>> {
        let _ = (request, cancel);
        None
    }

    /// Whether the request may still have the resource.
    fn validate(
        &self,
        request: &ZCodeTopicResourceRelayRequest,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// Fetches the attachment.
    fn read(
        &self,
        request: &ZCodeTopicResourceRelayRequest,
        cancel: &CancelToken,
    ) -> Result<ZCodePromptAttachment, SharedError>;
}

/// What the other side learns of a resource before its chunks.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicResourceRelayMetadata {
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The size in bytes.
    pub bytes: u64,
    /// How many chunks there are; an empty file has none.
    pub total_chunks: u64,
    /// `sha256:` and the hash of all bytes.
    pub checksum: String,
}

/// One chunk of a resource.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicResourceRelayChunk {
    /// Its bytes in base64.
    pub data_base64: String,
}

/// Why a call to the relay failed.
pub enum TopicResourceRelayError {
    /// The schema refused what was sent.
    InvalidRequest(SchemaError),
    /// The relay was disposed before the transfer.
    ConnectionClosed,
    /// A transfer with this id is open.
    AlreadyActive,
    /// Two transfers are open.
    Busy,
    /// There is no such transfer for this task.
    Unavailable,
    /// The transfer was closed during the call.
    TransferClosed,
    /// The attachment brings no bytes, or too many.
    TooLarge,
    /// The attachment's base64 is not what its bytes give.
    InvalidEncoding,
    /// The schema refused the attachment's name, type or size.
    InvalidMetadata(SchemaError),
    /// There is no such chunk, or no bytes yet.
    ChunkUnavailable,
    /// The bytes are not there yet.
    NotReady,
    /// A port failed.
    Port(SharedError),
}

impl fmt::Display for TopicResourceRelayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            TopicResourceRelayError::InvalidRequest(error)
            | TopicResourceRelayError::InvalidMetadata(error) => return error.fmt(f),
            TopicResourceRelayError::Port(error) => return error.fmt(f),
            TopicResourceRelayError::ConnectionClosed => "Topic resource connection closed",
            TopicResourceRelayError::AlreadyActive => "Topic resource request already active",
            TopicResourceRelayError::Busy => "Topic resource transfer busy",
            TopicResourceRelayError::Unavailable => "Topic resource transfer unavailable",
            TopicResourceRelayError::TransferClosed => "Topic resource transfer closed",
            TopicResourceRelayError::TooLarge => "Topic resource exceeds transfer limit",
            TopicResourceRelayError::InvalidEncoding => "Invalid topic resource encoding",
            TopicResourceRelayError::ChunkUnavailable => "Topic resource chunk unavailable",
            TopicResourceRelayError::NotReady => "Topic resource is not ready",
        };
        f.write_str(text)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex, MutexGuard};
    use std::thread;
    use std::time::Duration;

    use serde_json::json;
    use zc_libs::codec::base64_encode;
    use zc_rt::CancelReason;
    use zc_rt::clock::FakeClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/topic_resource_relay_probe.out");
    const LIMIT: Duration = Duration::from_secs(20);

    #[derive(Default)]
    struct Progress {
        calls: Vec<Value>,
        /// What each port call is settled with, by its number.
        open: Vec<Option<Result<Value, String>>>,
        aborted: Vec<Value>,
        ended: Vec<Value>,
        over: bool,
    }

    #[derive(Default)]
    struct Stage {
        progress: Mutex<Progress>,
        moved: Condvar,
    }

    impl Stage {
        fn lock(&self) -> MutexGuard<'_, Progress> {
            self.progress.lock().expect("no step panics with the stage")
        }

        fn change(&self, change: impl FnOnce(&mut Progress)) {
            change(&mut self.lock());
            self.moved.notify_all();
        }

        fn wait_until(&self, reached: impl Fn(&Progress) -> bool) -> MutexGuard<'_, Progress> {
            self.moved
                .wait_timeout_while(self.lock(), LIMIT, |progress| !reached(progress))
                .expect("no step panics with the stage")
                .0
        }
    }

    /// Ports that wait until a step of the script settles them.
    struct Double(Arc<Stage>);

    impl Double {
        fn call(
            &self,
            port: &str,
            request: &ZCodeTopicResourceRelayRequest,
            cancel: &CancelToken,
        ) -> Result<Value, SharedError> {
            let mut number = 0;
            self.0.change(|progress| {
                number = progress.open.len();
                progress.open.push(None);
                progress
                    .calls
                    .push(json!({ "number": number, "port": port, "request": request }));
            });
            let stage = Arc::clone(&self.0);
            let _fired = cancel.on_cancel(move |reason| {
                let text = match reason {
                    CancelReason::Shutdown => "Topic resource transfer closed",
                    _ => "another reason",
                };
                stage.change(|progress| {
                    if progress.open[number].is_none() {
                        progress.aborted.push(json!([number, text]));
                    }
                });
            });
            let progress = self
                .0
                .wait_until(|progress| progress.over || progress.open[number].is_some());
            match &progress.open[number] {
                Some(Ok(value)) => Ok(value.clone()),
                Some(Err(message)) => Err(SharedError::message(message.clone())),
                None => Err(SharedError::message("no step settled this call")),
            }
        }
    }

    impl TopicResourceRelayDependencies for Double {
        fn validate(
            &self,
            request: &ZCodeTopicResourceRelayRequest,
            cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            self.call("validate", request, cancel).map(|_| ())
        }

        fn read(
            &self,
            request: &ZCodeTopicResourceRelayRequest,
            cancel: &CancelToken,
        ) -> Result<ZCodePromptAttachment, SharedError> {
            let mut file = self.call("read", request, cancel)?;
            // The type asks for a size, which the relay does not read and the rows leave out.
            file["sizeBytes"] = json!(0);
            Ok(serde_json::from_value(file)
                .unwrap_or_else(|_| panic!("a file of the record has the type")))
        }
    }

    fn number(value: &Value) -> usize {
        value.as_u64().expect("a number") as usize
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    fn list(value: &Value) -> &Vec<Value> {
        value.as_array().expect("a list")
    }

    fn written<T: Serialize>(result: Result<T, TopicResourceRelayError>) -> Result<Value, String> {
        result
            .map(|value| serde_json::to_value(value).expect("an answer is JSON"))
            .map_err(|error| error.to_string())
    }

    /// A long chunk as the record writes it.
    fn short(result: Value) -> Value {
        match result["dataBase64"].as_str() {
            Some(data) if data.len() > 64 => {
                let hash = ring::digest::digest(&ring::digest::SHA256, data.as_bytes());
                let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
                json!({ "length": data.len(), "sha256": hash })
            }
            _ => result,
        }
    }

    fn play(row: &Value) -> Result<(), String> {
        let stage = Arc::new(Stage::default());
        let clock = FakeClock::new(1_000_000);
        let relay = TopicResourceRelay::new(
            Arc::new(Double(Arc::clone(&stage))),
            Arc::new(clock.clone()),
        );
        thread::scope(|scope| {
            let mut outcome = Ok(());
            for (at, wanted) in list(&row["answers"]).iter().enumerate() {
                let step = &wanted["step"];
                let mut answer = Value::Null;
                match text(&step[0]) {
                    kind @ ("begin" | "chunk" | "finish") => {
                        let (relay, stage) = (&relay, &stage);
                        scope.spawn(move || {
                            let value = &step[2];
                            let result = match kind {
                                "begin" => written(relay.begin(value, &CancelToken::new())),
                                "chunk" => written(relay.chunk(value)),
                                _ => written(relay.finish(value)),
                            };
                            let ended = match result {
                                Ok(result) => json!({ "name": step[1], "result": short(result) }),
                                Err(error) => json!({ "name": step[1], "error": error }),
                            };
                            stage.change(|progress| progress.ended.push(ended));
                        });
                    }
                    kind @ ("answer" | "answer-filled" | "fail") => {
                        let settled = match kind {
                            "answer" => Ok(step[2].clone()),
                            "fail" => Err(text(&step[2]).to_string()),
                            _ => Ok(json!({
                                "kind": "file",
                                "filename": "a.txt",
                                "mimeType": "text/plain",
                                "dataBase64": base64_encode(&vec![0x61; number(&step[2])]),
                            })),
                        };
                        stage.change(|progress| {
                            if let Some(slot) = progress.open.get_mut(number(&step[1])) {
                                *slot = Some(settled);
                            }
                        });
                    }
                    "cancel" => {
                        answer = match relay.cancel(&step[1]) {
                            Ok(found) => found.into(),
                            Err(error) => error.to_string().into(),
                        }
                    }
                    "tick" => clock.advance(Duration::from_millis(number(&step[1]) as u64)),
                    "dispose" => relay.dispose(),
                    other => panic!("no such step: {other}"),
                }
                let calls = list(&wanted["calls"]);
                let aborted = list(&wanted["aborted"]);
                let ended = list(&wanted["ended"]);
                let mut progress = stage.wait_until(|progress| {
                    progress.calls.len() >= calls.len()
                        && progress.aborted.len() >= aborted.len()
                        && progress.ended.len() >= ended.len()
                });
                let its_calls = std::mem::take(&mut progress.calls);
                let mut its_aborted = std::mem::take(&mut progress.aborted);
                let mut its_ended = std::mem::take(&mut progress.ended);
                drop(progress);
                its_aborted.sort_by_key(|entry| number(&entry[0]));
                its_ended.sort_by(|a, b| text(&a["name"]).cmp(text(&b["name"])));
                let what = if answer != wanted["answer"] {
                    "answer"
                } else if its_calls != *calls {
                    "port calls"
                } else if its_aborted != *aborted {
                    "fired signals"
                } else if its_ended != *ended {
                    "ended calls"
                } else {
                    continue;
                };
                outcome = Err(format!("step {at}: {what}"));
                break;
            }
            stage.change(|progress| progress.over = true);
            outcome
        })
    }

    #[test]
    fn a_token_that_fired_before_the_entry_closes_the_transfer_and_asks_no_port() {
        let stage = Arc::new(Stage::default());
        // A port that is asked all the same fails at once and holds nobody.
        stage.change(|progress| progress.over = true);
        let relay = TopicResourceRelay::new(
            Arc::new(Double(Arc::clone(&stage))),
            Arc::new(FakeClock::new(1_000_000)),
        );
        let request = json!({
            "requestId": "read-a",
            "taskId": "task-a",
            "inputId": "input-a",
            "authorizationId": "auth-a",
            "messageId": "message-a",
            "resourceIndex": 0,
            "workspacePath": "/work",
            "workspaceIdentity": "ssh://host/work",
            "remoteSessionId": "remote-a",
        });
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let result = relay.begin(&request, &fired);
        assert_eq!(stage.lock().calls.len(), 0, "the calls of the ports");
        assert!(
            matches!(result, Err(TopicResourceRelayError::TransferClosed)),
            "the closed answer"
        );
        let key = json!({ "requestId": "read-a", "taskId": "task-a" });
        assert!(
            relay.cancel(&key).is_ok_and(|found| !found),
            "the transfer is taken out"
        );
    }

    #[test]
    fn the_scripts_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "script")
            .collect();
        assert_eq!(rows.len(), 55);
        // Side by side, for a script that fails can take the whole limit.
        let faults: Vec<String> = thread::scope(|scope| {
            let running: Vec<_> = rows
                .iter()
                .map(|row| (row, scope.spawn(|| play(row))))
                .collect();
            running
                .into_iter()
                .filter_map(|(row, script)| {
                    let fault = script.join().expect("a script does not panic").err()?;
                    Some(format!("{}: {fault}", row["name"]))
                })
                .collect()
        });
        assert!(
            faults.is_empty(),
            "{} of 55 failed: {faults:#?}",
            faults.len()
        );
    }
}

//! Port of `packages/services/src/zcode-agent/topicResourceRelayChannel.ts` (79 lines).
//!
//! The host's end of the channel over which one authenticated remote connection asks for the
//! attachments of a bot's topic, for a validation of such a request, and for a reply into a bot's
//! channel. Its other end is `topic_resource_relay_client.rs`; the transfers themselves are the
//! relay's (`topic_resource_relay.rs`). It is made for each remote connection and belongs into no
//! collection of services that a window or a phone can reach. It opens nothing and starts nothing.
//!
//! THE TEXT OF A REPLY IS A USER'S CONTENT. This file hands the request on unchanged, logs nothing
//! of it and puts nothing of it into an error. An error of this file can quote the NAME of a
//! member that a schema does not know, and never a value.
//!
//! A CALLER OF `reply` IS HELD AS LONG AS THE PORT RUNS: the port gets a token that never fires,
//! as the original gives it none, and `dispose` does not end it either, for a reply that is cut
//! while it goes out leaves nobody knowing whether the chat got it. WHOEVER IMPLEMENTS THE PORT
//! `reply` BOUNDS IT BY A LIMIT OF ITS OWN.
//!
//! What a caller has to know, all shown by the rows:
//! - At most two validations run at once, counted apart from the transfers. Each has 120 s. One
//!   that was aborted keeps its place until its port returns, and is an error also when the port
//!   says yes. A port that fails is the answer, also behind an abort.
//! - The caller's token closes the transfer of the key that the call names, also when another call
//!   began that transfer.
//!
//! Differences:
//! - `_context` is left out, for the original does not read it either. An argument that is absent
//!   is JSON null; a refusal says "received null" where the original's says "received undefined".
//! - `reply` parses its request first and then learns whether the host has the port. On a host
//!   without it a bad request gets the schema's error, where the original answers "Channel reply
//!   unavailable" (row `a-bad-reply-on-a-host-without-one`).
//! - A token that fired before the call gets "Topic resource connection closed", which is what line
//!   24 of the original is written to do. The original's own token source leaves its flag false
//!   when it is fired, so there such a call runs (row `a-source-that-fired-before-the-call`).
//! - An aborted validation is `SharedError::Cancelled` with its reason: the caller's, `Timeout` or
//!   `Shutdown`. The original throws its AbortError.
//! - Whether the connection is closed is asked once more under the lock where a validation takes
//!   its place.
//! - A callback of the caller's token that is running when its call returns is not waited for: it
//!   can still close the transfer. That is no wrong answer, for the token did fire. NOT TESTED: a
//!   later `begin` with the same key, which such a late callback would close.
//!
//! Locks: one, over the mark of the end and the open validations. No port, no token and no relay
//! is called under it.
//!
//! No Debug: [`TopicResourceRelayServerChannel`].
//!
//! Proven by the 52 `script` and 3 `difference` rows of
//! lanes/t26/topic_resource_relay_channel_probe.out (node 26.15.0; 24.14.0, which the original
//! pins, is not measured), and by the case of the original's own test.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value, json};
use zc_rpc::foundation::Event;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::typed::parse_as;
use zc_shared::channel_mention::{ChannelReplyHostRequest, channel_reply_host_request_schema};
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::{
    ZCodeTopicResourceRelayRequest, zcode_topic_resource_relay_key_schema,
    zcode_topic_resource_relay_request_schema,
};

use super::topic_resource_relay::{
    TopicResourceRelay, TopicResourceRelayDependencies, TopicResourceRelayError,
};
use super::topic_resource_relay_client::TopicResourceRelayChannel;

const VALIDATION_TIMEOUT: Duration = Duration::from_secs(120);
const VALIDATIONS_AT_ONCE: usize = 2;

#[derive(Default)]
struct State {
    disposed: bool,
    /// The tokens of the validations whose port has not returned, each by its number.
    validations: HashMap<u64, CancelToken>,
    next: u64,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The place of one validation, given back when it is dropped, a port that panics included.
struct Place<'a> {
    state: &'a Mutex<State>,
    number: u64,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let token = lock(self.state).validations.remove(&self.number);
        drop(token);
    }
}

fn connection_closed() -> SharedError {
    SharedError::message("Topic resource connection closed")
}

fn answer(value: impl Serialize) -> Result<Value, SharedError> {
    serde_json::to_value(value)
        .map_err(|_| SharedError::message("Topic resource answer has no JSON form"))
}

fn relay_error(error: TopicResourceRelayError) -> SharedError {
    match error {
        TopicResourceRelayError::InvalidRequest(error)
        | TopicResourceRelayError::InvalidMetadata(error) => error.into(),
        TopicResourceRelayError::Port(error) => error,
        other => SharedError::message(other.to_string()),
    }
}

/// The channel of one remote connection.
pub struct TopicResourceRelayServerChannel {
    relay: Arc<TopicResourceRelay>,
    ports: Arc<dyn TopicResourceRelayDependencies>,
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

/// The channel of a remote connection over the host's ports, with its limits of time by `clock`.
pub fn create_topic_resource_relay_channel(
    ports: Arc<dyn TopicResourceRelayDependencies>,
    clock: Arc<dyn Clock>,
) -> TopicResourceRelayServerChannel {
    TopicResourceRelayServerChannel {
        relay: Arc::new(TopicResourceRelay::new(
            Arc::clone(&ports),
            Arc::clone(&clock),
        )),
        ports,
        clock,
        state: Mutex::default(),
    }
}

impl TopicResourceRelayServerChannel {
    /// This channel has no events: always the error that says so.
    pub fn listen(&self) -> Result<Event<Value>, SharedError> {
        Err(SharedError::message(
            "Topic resource events are unavailable",
        ))
    }

    /// The connection is closed: every transfer and every validation is aborted, and each later
    /// call is refused. A reply that is under way runs on.
    pub fn dispose(&self) {
        let validations = {
            let mut state = lock(&self.state);
            state.disposed = true;
            std::mem::take(&mut state.validations)
        };
        self.relay.dispose();
        for token in validations.into_values() {
            token.cancel(CancelReason::Shutdown);
        }
    }

    fn reply(&self, argument: &Value) -> Result<Value, SharedError> {
        let request: ChannelReplyHostRequest =
            parse_as(&channel_reply_host_request_schema(), argument)?;
        match self.ports.reply(&request, &CancelToken::new()) {
            Some(result) => answer(result?),
            None => Err(SharedError::message("Channel reply unavailable")),
        }
    }

    fn take_place(&self, token: &CancelToken) -> Result<Place<'_>, SharedError> {
        let mut state = lock(&self.state);
        if state.disposed {
            return Err(connection_closed());
        }
        if state.validations.len() >= VALIDATIONS_AT_ONCE {
            return Err(SharedError::message("Topic resource validation busy"));
        }
        let number = state.next;
        state.next += 1;
        state.validations.insert(number, token.clone());
        Ok(Place {
            state: &self.state,
            number,
        })
    }

    fn validate(&self, argument: &Value, cancel: &CancelToken) -> Result<Value, SharedError> {
        let request: ZCodeTopicResourceRelayRequest =
            parse_as(&zcode_topic_resource_relay_request_schema(), argument)?;
        let token = CancelToken::new();
        let _place = self.take_place(&token)?;
        let follower = token.clone();
        let _subscription = cancel.on_cancel(move |reason| {
            follower.cancel(reason.clone());
        });
        let limited = token.clone();
        let _timer = self.clock.schedule(
            VALIDATION_TIMEOUT,
            Box::new(move || {
                limited.cancel(CancelReason::Timeout);
            }),
        );
        self.ports.validate(&request, &token)?;
        match token.reason() {
            Some(reason) => Err(SharedError::Cancelled(reason)),
            None => Ok(json!({ "valid": true })),
        }
    }

    /// A call that the relay answers, with the caller's token tied to the transfer it names.
    fn transfer(
        &self,
        command: &str,
        argument: &Value,
        cancel: &CancelToken,
    ) -> Result<Value, SharedError> {
        let named: Map<String, Value> = ["requestId", "taskId"]
            .into_iter()
            .filter_map(|name| Some((name.to_string(), argument.get(name)?.clone())))
            .collect();
        let key = zcode_topic_resource_relay_key_schema().parse(&Value::Object(named))?;
        let relay = Arc::clone(&self.relay);
        let _subscription = cancel.on_cancel(move |_| {
            // The schema has taken the key, so there is no error to report.
            let _ = relay.cancel(&key);
        });
        match command {
            "begin" => answer(self.relay.begin(argument, cancel).map_err(relay_error)?),
            "chunk" => answer(self.relay.chunk(argument).map_err(relay_error)?),
            "finish" => answer(self.relay.finish(argument).map_err(relay_error)?),
            _ => {
                let cancelled = self.relay.cancel(argument).map_err(relay_error)?;
                Ok(json!({ "cancelled": cancelled }))
            }
        }
    }
}

impl TopicResourceRelayChannel for TopicResourceRelayServerChannel {
    fn call(
        &self,
        command: &str,
        argument: &Value,
        cancel: &CancelToken,
    ) -> Result<Value, SharedError> {
        let disposed = lock(&self.state).disposed;
        if disposed || cancel.is_cancelled() {
            return Err(connection_closed());
        }
        match command {
            "reply" => self.reply(argument),
            "validate" => self.validate(argument, cancel),
            "begin" | "chunk" | "finish" | "cancel" => self.transfer(command, argument, cancel),
            _ => Err(SharedError::message("Unsupported topic resource operation")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Condvar, Mutex, MutexGuard};
    use std::thread;
    use std::time::Duration;

    use serde_json::json;
    use zc_rt::CancelReason;
    use zc_rt::clock::FakeClock;
    use zc_shared::channel_mention::{ChannelReplyHostRequest, ChannelReplyResult};
    use zc_shared::zcode_protocol::ZCodeTopicResourceRelayRequest;
    use zc_shared::zcode_task_types_core::ZCodePromptAttachment;

    use super::super::topic_resource_relay_client::read_topic_resource_from_relay;
    use super::*;

    const RECORD: &str =
        include_str!("../../../../lanes/t26/topic_resource_relay_channel_probe.out");
    const LIMIT: Duration = Duration::from_secs(20);

    #[derive(Default)]
    struct Progress {
        calls: Vec<Value>,
        /// What each port call is settled with, by its number.
        open: Vec<Option<Result<Value, String>>>,
        /// The numbers of the open port calls whose token fired.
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

        fn settle(&self, number: usize, result: Result<Value, String>) {
            self.change(|progress| {
                if let Some(slot) = progress.open.get_mut(number) {
                    *slot = Some(result);
                }
            });
        }
    }

    /// Ports that wait until a step of the script settles them.
    struct Double {
        stage: Arc<Stage>,
        reply: bool,
    }

    impl Double {
        /// `args` is how many arguments the original gives the port: its `reply` gets no signal.
        fn call(
            &self,
            port: &str,
            args: usize,
            request: Value,
            cancel: &CancelToken,
        ) -> Result<Value, SharedError> {
            let mut number = 0;
            self.stage.change(|progress| {
                number = progress.open.len();
                progress.open.push(None);
                progress.calls.push(
                    json!({ "number": number, "port": port, "args": args, "request": request }),
                );
            });
            let stage = Arc::clone(&self.stage);
            let _fired = cancel.on_cancel(move |_| {
                stage.change(|progress| {
                    if progress.open[number].is_none() {
                        progress.aborted.push(number.into());
                    }
                });
            });
            let progress = self
                .stage
                .wait_until(|progress| progress.over || progress.open[number].is_some());
            match &progress.open[number] {
                Some(Ok(value)) => Ok(value.clone()),
                Some(Err(message)) => Err(SharedError::message(message.clone())),
                None => Err(SharedError::message("no step settled this call")),
            }
        }
    }

    impl TopicResourceRelayDependencies for Double {
        fn reply(
            &self,
            request: &ChannelReplyHostRequest,
            cancel: &CancelToken,
        ) -> Option<Result<ChannelReplyResult, SharedError>> {
            if !self.reply {
                return None;
            }
            let request = serde_json::to_value(request).expect("a request is JSON");
            let answer = self.call("reply", 1, request, cancel);
            Some(answer.map(|value| {
                serde_json::from_value(value)
                    .unwrap_or_else(|_| panic!("a reply's answer of the record has the type"))
            }))
        }

        fn validate(
            &self,
            request: &ZCodeTopicResourceRelayRequest,
            cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            let request = serde_json::to_value(request).expect("a request is JSON");
            self.call("validate", 2, request, cancel).map(|_| ())
        }

        fn read(
            &self,
            request: &ZCodeTopicResourceRelayRequest,
            cancel: &CancelToken,
        ) -> Result<ZCodePromptAttachment, SharedError> {
            let request = serde_json::to_value(request).expect("a request is JSON");
            let mut file = self.call("read", 2, request, cancel)?;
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

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn channel(
        stage: &Arc<Stage>,
        reply: bool,
        clock: &FakeClock,
    ) -> TopicResourceRelayServerChannel {
        let double = Double {
            stage: Arc::clone(stage),
            reply,
        };
        create_topic_resource_relay_channel(Arc::new(double), Arc::new(clock.clone()))
    }

    fn request() -> Value {
        json!({
            "requestId": "read-a",
            "taskId": "task-a",
            "inputId": "input-a",
            "authorizationId": "auth-a",
            "messageId": "message-a",
            "resourceIndex": 0,
            "workspacePath": "/work",
            "workspaceIdentity": "ssh://host/work",
            "remoteSessionId": "remote-a",
        })
    }

    /// The end of a call as the record writes it.
    fn ended(name: &Value, result: Result<Value, SharedError>) -> Value {
        let (kind, message) = match result {
            Ok(result) => return json!({ "name": name, "result": result }),
            Err(SharedError::Cancelled(_)) => {
                ("AbortError", "This operation was aborted".to_string())
            }
            Err(error @ SharedError::Schema(_)) => ("ZodError", error.to_string()),
            Err(error) => ("Error", error.to_string()),
        };
        json!({ "name": name, "type": kind, "error": message })
    }

    fn play(row: &Value) -> Result<(), String> {
        let stage = Arc::new(Stage::default());
        let clock = FakeClock::new(1_000_000);
        let channel = channel(&stage, row["reply"] == true, &clock);
        let mut tokens: HashMap<&str, CancelToken> = HashMap::new();
        let flagged = CancelToken::new();
        flagged.cancel(CancelReason::User);
        tokens.insert("flagged", flagged);
        thread::scope(|scope| {
            let mut outcome = Ok(());
            for (at, wanted) in list(&row["answers"]).iter().enumerate() {
                let step = &wanted["step"];
                let mut answer = Value::Null;
                match text(&step[0]) {
                    "call" => {
                        let token = step[4].as_str().map_or_else(CancelToken::new, |name| {
                            tokens.entry(name).or_default().clone()
                        });
                        let (channel, stage) = (&channel, &stage);
                        scope.spawn(move || {
                            let result = channel.call(text(&step[2]), &step[3], &token);
                            let ended = ended(&step[1], result);
                            stage.change(|progress| progress.ended.push(ended));
                        });
                    }
                    "answer" => stage.settle(number(&step[1]), Ok(step[2].clone())),
                    "fail" => stage.settle(number(&step[1]), Err(text(&step[2]).to_string())),
                    "fire" => {
                        let token = tokens.entry(text(&step[1])).or_default().clone();
                        token.cancel(CancelReason::User);
                    }
                    "tick" => clock.advance(Duration::from_millis(number(&step[1]) as u64)),
                    "listen" => {
                        answer = channel
                            .listen()
                            .err()
                            .map_or(Value::Null, |error| error.to_string().into());
                    }
                    "dispose" => channel.dispose(),
                    other => panic!("no such step: {other}"),
                }
                let calls = list(&wanted["calls"]);
                let aborted: Vec<Value> = list(&wanted["aborted"])
                    .iter()
                    .map(|entry| entry[0].clone())
                    .collect();
                let ends = list(&wanted["ended"]);
                let mut progress = stage.wait_until(|progress| {
                    progress.calls.len() >= calls.len()
                        && progress.aborted.len() >= aborted.len()
                        && progress.ended.len() >= ends.len()
                });
                let its_calls = std::mem::take(&mut progress.calls);
                let mut its_aborted = std::mem::take(&mut progress.aborted);
                let mut its_ends = std::mem::take(&mut progress.ended);
                drop(progress);
                its_aborted.sort_by_key(number);
                its_ends.sort_by(|a, b| text(&a["name"]).cmp(text(&b["name"])));
                let what = if answer != wanted["answer"] {
                    "answer"
                } else if its_calls != *calls {
                    "port calls"
                } else if its_aborted != aborted {
                    "fired tokens"
                } else if its_ends != *ends {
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
    fn the_scripts_of_the_original() {
        let rows = rows("script");
        assert_eq!(rows.len(), 52);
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
            "{} of 52 failed: {faults:#?}",
            faults.len()
        );
    }

    #[test]
    fn the_three_differences_answer_as_the_header_says() {
        let rows = rows("difference");
        let names: Vec<&str> = rows.iter().map(|row| text(&row["name"])).collect();
        assert_eq!(
            names,
            [
                "a-bad-reply-on-a-host-without-one",
                "no-argument",
                "a-source-that-fired-before-the-call",
            ]
        );
        let stage = Arc::new(Stage::default());
        stage.change(|progress| progress.over = true);
        let channel = channel(&stage, false, &FakeClock::new(1_000_000));
        let never = CancelToken::new();
        let bad = channel.call("reply", &json!({}), &never);
        assert!(matches!(bad, Err(SharedError::Schema(_))), "a bad reply");
        for command in ["begin", "cancel", "validate"] {
            let absent = channel.call(command, &Value::Null, &never);
            assert!(matches!(absent, Err(SharedError::Schema(_))), "{command}");
        }
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let closed = channel.call("validate", &request(), &fired).err();
        assert_eq!(
            closed.map(|error| error.to_string()).as_deref(),
            Some("Topic resource connection closed")
        );
        assert_eq!(stage.lock().calls.len(), 0, "the calls of the ports");
    }

    /// What a validation answers whose port says yes behind `abort`.
    fn aborted_by(
        abort: impl FnOnce(&TopicResourceRelayServerChannel, &FakeClock, &CancelToken),
    ) -> Result<Value, SharedError> {
        let stage = Arc::new(Stage::default());
        let clock = FakeClock::new(1_000_000);
        let channel = channel(&stage, false, &clock);
        let cancel = CancelToken::new();
        thread::scope(|scope| {
            let call = scope.spawn(|| channel.call("validate", &request(), &cancel));
            drop(stage.wait_until(|progress| progress.calls.len() == 1));
            abort(&channel, &clock, &cancel);
            stage.settle(0, Ok(Value::Null));
            call.join().expect("a call does not panic")
        })
    }

    #[test]
    fn an_aborted_validation_names_its_reason() {
        let by_caller = aborted_by(|_, _, cancel| {
            cancel.cancel(CancelReason::Superseded);
        });
        assert_eq!(
            by_caller,
            Err(SharedError::Cancelled(CancelReason::Superseded))
        );
        let by_limit = aborted_by(|_, clock, _| clock.advance(Duration::from_secs(120)));
        assert_eq!(by_limit, Err(SharedError::Cancelled(CancelReason::Timeout)));
        let by_end = aborted_by(|channel, _, _| channel.dispose());
        assert_eq!(by_end, Err(SharedError::Cancelled(CancelReason::Shutdown)));
    }

    /// The ports of the original's own test.
    struct OneWorkspace;

    impl TopicResourceRelayDependencies for OneWorkspace {
        fn validate(
            &self,
            request: &ZCodeTopicResourceRelayRequest,
            _cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            let request = serde_json::to_value(request).expect("a request is JSON");
            if request["workspaceIdentity"] == "ssh://owner/work" {
                Ok(())
            } else {
                Err(SharedError::message("Foreign workspace"))
            }
        }

        fn read(
            &self,
            _request: &ZCodeTopicResourceRelayRequest,
            _cancel: &CancelToken,
        ) -> Result<ZCodePromptAttachment, SharedError> {
            let file = json!({
                "kind": "file",
                "filename": "a.txt",
                "mimeType": "text/plain",
                "dataBase64": "aGk=",
                "sizeBytes": 2,
            });
            Ok(serde_json::from_value(file).unwrap_or_else(|_| panic!("the file has the type")))
        }
    }

    #[test]
    fn the_client_reads_through_the_channel_and_a_foreign_workspace_is_refused() {
        let channel: Arc<dyn TopicResourceRelayChannel> =
            Arc::new(create_topic_resource_relay_channel(
                Arc::new(OneWorkspace),
                Arc::new(FakeClock::new(1_000_000)),
            ));
        let never = CancelToken::new();
        let mut request = request();
        request["workspaceIdentity"] = json!("ssh://owner/work");
        let file = read_topic_resource_from_relay(&channel, &request, &never)
            .ok()
            .map(|file| serde_json::to_value(file).expect("a file is JSON"));
        assert!(
            file.is_some_and(|file| file["dataBase64"] == "aGk="),
            "the file"
        );
        request["workspaceIdentity"] = json!("ssh://other/work");
        assert_eq!(
            channel.call("validate", &request, &never),
            Err(SharedError::message("Foreign workspace"))
        );
        assert_eq!(
            channel.call("arbitrary-method", &request, &never),
            Err(SharedError::message("Unsupported topic resource operation"))
        );
    }
}

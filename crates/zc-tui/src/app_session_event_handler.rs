//! Port of `apps/zcode-cli/packages/tui/src/app-session-event-handler.ts`: the entry pipeline of
//! session events into the TUI's state: session gate, then deduplication, then the reducer.
//!
//! `SessionEventApplierInput` (the handlers plus the copy, `getMainSessionId`, `setLastEvent`,
//! `observeSessionEvent`) is the trait [`SessionEventApplierInput`] over
//! [`SessionEventHandlers`]. The set of applied event ids (a JavaScript `Set`, which keeps
//! insertion order) is [`AppliedSessionEventIds`].
//!
//! Differences: the hook `useSessionEventApplier` is [`SessionEventApplierHook`] and
//! `useSessionEventSubscription` is [`SessionEventSubscription`]; the host calls `update` when it
//! draws and `stop` when the screen goes. "The same source" is the same `Arc`. A source may send
//! from any thread, so the input is shared behind a lock that is held while an event is applied:
//! a setter must not send another event through the same input. [`SessionEventApplier`] is the
//! applier with its set alone, for a host that owns its input.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zc_contracts::events::session_events::SessionEvent;
use zc_i18n::types::TuiCopy;

use crate::app_events::{SessionEventHandlers, apply_session_event_to_state};
use crate::app_subagent_events::is_subagent_tool_mirror;
use crate::app_workflow_seed::same_function;
use crate::state::describe_session_event;
use crate::types::{TuiSessionEventSink, TuiSubscribeSessionEvents, TuiUnsubscribe};

/// The memory window of applied event ids.
///
/// Why: the cross-turn subscription and the per-turn `onEvent` deliver the **same** event. The
/// workflow mirror is immune to a double delivery, the transcript is not (`assistant_message`
/// appends unconditionally, so the reply would show twice). Bounded is enough: both sinks fire
/// on the same emit, so a duplicate is always adjacent.
const MAX_REMEMBERED_EVENT_IDS: usize = 2_048;

/// Only events of the **main** session go into the transcript.
///
/// Why: raw events of actors and child sessions reach the parent runtime's external sink set
/// through `notifyExternalChildSessionEvent` and **keep the child's own sessionId**. The TUI's
/// sink hangs on that set, so without the filter an actor's stream deltas, tool calls,
/// `submit_result` and `turn_complete` would all be drawn into the main transcript.
///
/// Without a main session id everything passes: better to render a little more than to leave
/// the transcript blank for a missing id.
pub fn is_main_session_event(event: &SessionEvent, main_session_id: Option<&str>) -> bool {
    // Tool mirrors deliberately carry the parent's sessionId. They are activity metadata, not
    // parent transcript/tool/usage facts.
    if is_subagent_tool_mirror(event) {
        return false;
    }
    let Some(main_session_id) = main_session_id.filter(|id| !id.is_empty()) else {
        return true;
    };
    event.session_id == main_session_id
}

/// What the pipeline needs beside the handlers.
pub trait SessionEventApplierInput: SessionEventHandlers {
    /// `observeSessionEvent?`: sees every event before the gate.
    fn observe_session_event(&mut self, _event: &SessionEvent) {}
    /// The copy.
    fn copy(&self) -> &'static TuiCopy;
    /// `getMainSessionId?`.
    fn get_main_session_id(&self) -> Option<String> {
        None
    }
    /// `setLastEvent`.
    fn set_last_event(&mut self, event: String);
}

/// Applied event ids in insertion order (the original's `Set<string>`).
#[derive(Debug, Clone, Default)]
pub struct AppliedSessionEventIds {
    order: VecDeque<String>,
    ids: HashSet<String>,
}

impl AppliedSessionEventIds {
    /// The number of remembered ids.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no id is remembered.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether `id` is remembered.
    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
}

/// The whole entry pipeline: session gate, deduplication, apply. Returns whether the event was
/// applied. The gate comes before deduplication: a foreign event should not take a slot of the
/// bounded window (pushed out by actor events, a duplicate of the main session would slip
/// through).
pub fn apply_main_session_event(
    event: &SessionEvent,
    applied: &mut AppliedSessionEventIds,
    input: &mut dyn SessionEventApplierInput,
) -> bool {
    let main_session_id = input.get_main_session_id();
    if !is_main_session_event(event, main_session_id.as_deref()) {
        return false;
    }
    if !remember_session_event(applied, event) {
        return false;
    }
    input.set_last_event(describe_session_event(event));
    let copy = input.copy();
    apply_session_event_to_state(event, input, Some(copy));
    true
}

/// `useSessionEventApplier` without React: the applier owns its set of applied ids.
#[derive(Debug, Default)]
pub struct SessionEventApplier {
    applied: AppliedSessionEventIds,
}

impl SessionEventApplier {
    /// A new applier with no applied ids.
    pub fn new() -> SessionEventApplier {
        SessionEventApplier::default()
    }

    /// Lets the input observe the event, then runs the pipeline.
    pub fn apply_event(&mut self, event: &SessionEvent, input: &mut dyn SessionEventApplierInput) {
        input.observe_session_event(event);
        apply_main_session_event(event, &mut self.applied, input);
    }
}

/// The input of one draw, shared with the callback made from it.
pub type SharedSessionEventInput = Arc<Mutex<dyn SessionEventApplierInput + Send>>;

/// Makes the input of one draw and calls the given function with it, once.
pub type WithSessionEventInput =
    Arc<dyn Fn(&mut dyn FnMut(&mut dyn SessionEventApplierInput)) + Send + Sync>;

fn lock<T: ?Sized>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `useSessionEventApplier`: one set of applied ids for all callbacks and for the subscription.
#[derive(Default)]
pub struct SessionEventApplierHook {
    applier: Arc<Mutex<SessionEventApplier>>,
    subscription: SessionEventSubscription,
}

impl SessionEventApplierHook {
    /// The screen draws with this input: gives the callback that applies an event to it. The
    /// subscription uses it from now on; an older callback keeps writing to its own input, but
    /// shares the applied ids.
    pub fn update(
        &mut self,
        subscribe: Option<&TuiSubscribeSessionEvents>,
        input: SharedSessionEventInput,
    ) -> TuiSessionEventSink {
        self.update_with(subscribe, Arc::new(move |apply| apply(&mut *lock(&input))))
    }

    /// [`SessionEventApplierHook::update`] for a host that makes the input for each event itself.
    pub fn update_with(
        &mut self,
        subscribe: Option<&TuiSubscribeSessionEvents>,
        with_input: WithSessionEventInput,
    ) -> TuiSessionEventSink {
        let applier = Arc::clone(&self.applier);
        let apply_event: TuiSessionEventSink = Arc::new(move |event| {
            with_input(&mut |input| lock(&applier).apply_event(event, input));
        });
        self.subscription
            .update(subscribe, Arc::clone(&apply_event));
        apply_event
    }

    /// The screen goes: the subscription ends.
    pub fn stop(&mut self) {
        self.subscription.stop();
    }
}

/// `useSessionEventSubscription`: a subscription that outlives the draws and always calls the
/// newest callback.
#[derive(Default)]
pub struct SessionEventSubscription {
    latest: Arc<Mutex<Option<TuiSessionEventSink>>>,
    source: Option<TuiSubscribeSessionEvents>,
    unsubscribe: Option<TuiUnsubscribe>,
}

impl SessionEventSubscription {
    /// The screen draws: the callback is replaced first; another source ends the subscription
    /// to the one before and then begins its own.
    pub fn update(
        &mut self,
        subscribe: Option<&TuiSubscribeSessionEvents>,
        apply_event: TuiSessionEventSink,
    ) {
        *lock(&self.latest) = Some(apply_event);
        if same_function(self.source.as_ref(), subscribe) {
            return;
        }
        self.stop();
        self.source = subscribe.cloned();
        let latest = Arc::clone(&self.latest);
        self.unsubscribe = subscribe.map(|subscribe| {
            subscribe(Arc::new(move |event| {
                // The callback runs without the lock: it may cause a draw, which replaces it.
                let newest = lock(&latest).clone();
                if let Some(apply_event) = newest {
                    apply_event(event);
                }
            }))
        });
    }

    /// The screen goes, or the source changed: the subscription ends. A sink the source still
    /// holds keeps calling the newest callback, as the original's does.
    pub fn stop(&mut self) {
        if let Some(unsubscribe) = self.unsubscribe.take() {
            unsubscribe();
        }
    }
}

/// Remembers the event; `false` means it was applied already (the caller skips it whole). An
/// event without an id always passes: better to render twice than to swallow an event for a
/// missing key.
pub fn remember_session_event(applied: &mut AppliedSessionEventIds, event: &SessionEvent) -> bool {
    if event.id.is_empty() {
        return true;
    }
    if applied.ids.contains(&event.id) {
        return false;
    }
    applied.ids.insert(event.id.clone());
    applied.order.push_back(event.id.clone());
    while applied.ids.len() > MAX_REMEMBERED_EVENT_IDS {
        // The oldest go first.
        if let Some(oldest) = applied.order.pop_front() {
            applied.ids.remove(&oldest);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::{Value, json};
    use zc_contracts::model::index::ModelUsageSummary;
    use zc_contracts::tools::todo::TodoItem;

    use super::*;
    use crate::app_events::SetStateAction;
    use crate::app_locale::default_tui_copy;
    use crate::app_model::{CacheStats, ContextUsage, Message, NetworkRequest};

    type Trace = Arc<Mutex<Vec<Value>>>;

    fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/thought_events_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// An event source of the probe: its present sink, and the last one it ever got.
    struct Source {
        subscribe: TuiSubscribeSessionEvents,
        live: Arc<Mutex<Option<TuiSessionEventSink>>>,
        last: Arc<Mutex<Option<TuiSessionEventSink>>>,
    }

    impl Source {
        fn new(name: &'static str, trace: &Trace) -> Source {
            let live: Arc<Mutex<Option<TuiSessionEventSink>>> = Arc::default();
            let last: Arc<Mutex<Option<TuiSessionEventSink>>> = Arc::default();
            let (own_live, own_last, own_trace) = (live.clone(), last.clone(), trace.clone());
            let subscribe: TuiSubscribeSessionEvents = Arc::new(move |sink| {
                lock(&own_trace).push(json!(["subscribe", name]));
                *lock(&own_live) = Some(Arc::clone(&sink));
                *lock(&own_last) = Some(Arc::clone(&sink));
                if name == "eager" {
                    sink(&permission_event("now"));
                }
                let (live, trace) = (own_live.clone(), own_trace.clone());
                Box::new(move || {
                    lock(&trace).push(json!(["unsubscribe", name]));
                    let mut live = lock(&live);
                    if live.as_ref().is_some_and(|now| Arc::ptr_eq(now, &sink)) {
                        *live = None;
                    }
                })
            });
            Source {
                subscribe,
                live,
                last,
            }
        }

        fn send(sink: &Mutex<Option<TuiSessionEventSink>>, event: &SessionEvent) {
            let sink = lock(sink).clone();
            if let Some(sink) = sink {
                sink(event);
            }
        }
    }

    fn sources(trace: &Trace) -> HashMap<&'static str, Source> {
        ["a", "b", "eager"]
            .into_iter()
            .map(|name| (name, Source::new(name, trace)))
            .collect()
    }

    fn permission_event(id: &str) -> SessionEvent {
        serde_json::from_value(json!({
            "id": id, "sessionId": "s1", "type": "permission_requested",
            "timestamp": "1970-01-01T00:00:00.000Z", "traceId": "t", "sequenceNumber": 1,
            "payload": {"toolName": "Read"}
        }))
        .unwrap()
    }

    #[test]
    fn the_subscription_follows_the_recorded_scripts() {
        let rows = record("subscription");
        assert_eq!(rows.len(), 5);
        for script in rows {
            let trace = Trace::default();
            let sources = sources(&trace);
            let mut hook = SessionEventSubscription::default();
            for row in script.as_array().unwrap() {
                lock(&trace).clear();
                let step = &row["step"];
                let source = step[1].as_str().map(|name| &sources[name]);
                let more = step[2].as_str().unwrap_or_default().to_string();
                match step[0].as_str().unwrap() {
                    "render" => {
                        let trace = trace.clone();
                        hook.update(
                            source.map(|source| &source.subscribe),
                            Arc::new(move |event| {
                                lock(&trace).push(json!(["apply", more, event.id]));
                            }),
                        );
                    }
                    "emit" => Source::send(&source.unwrap().live, &permission_event(&more)),
                    "late" => Source::send(&source.unwrap().last, &permission_event(&more)),
                    "end" => hook.stop(),
                    other => panic!("{other}"),
                }
                assert_eq!(json!(*lock(&trace)), row["trace"], "{script}");
            }
        }
    }

    /// The input of draw `label`: every call goes into the trace with the label before it.
    struct Input {
        label: usize,
        main: Option<String>,
        observed: bool,
        trace: Trace,
        messages: Arc<Mutex<Vec<Message>>>,
        assistant_message_ids: HashMap<String, String>,
        tool_names: HashMap<String, String>,
    }

    impl Input {
        fn say(&self, name: &str, value: Value) {
            lock(&self.trace).push(json!([self.label, name, value]));
        }
    }

    impl SessionEventHandlers for Input {
        fn set_active_turn_id(&mut self, turn_id: Option<String>) {
            self.say("setActiveTurnId", json!(turn_id));
        }
        fn set_cache_stats(&mut self, _action: SetStateAction<Option<CacheStats>>) {
            self.say("setCacheStats", Value::Null);
        }
        fn set_context_usage(&mut self, _action: SetStateAction<ContextUsage>) {
            self.say("setContextUsage", Value::Null);
        }
        fn set_last_error(&mut self, message: Option<String>) {
            self.say("setLastError", json!(message));
        }
        fn set_live_model_text(&mut self, _action: SetStateAction<String>) {
            self.say("setLiveModelText", Value::Null);
        }
        fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
            let mut messages = lock(&self.messages);
            *messages = action.apply(std::mem::take(&mut *messages));
            let shown: Vec<&str> = messages.iter().map(|one| one.content.as_str()).collect();
            self.say("setMessages", json!(shown));
        }
        fn set_model(&mut self, model: String) {
            self.say("setModel", json!(model));
        }
        fn set_network_requests(&mut self, _action: SetStateAction<Vec<NetworkRequest>>) {
            self.say("setNetworkRequests", Value::Null);
        }
        fn set_status(&mut self, status: String) {
            self.say("setStatus", json!(status));
        }
        fn set_todos(&mut self, _action: SetStateAction<Vec<TodoItem>>) {
            self.say("setTodos", Value::Null);
        }
        fn set_usage(&mut self, _action: SetStateAction<Option<ModelUsageSummary>>) {
            self.say("setUsage", Value::Null);
        }
        fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.assistant_message_ids
        }
        fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.tool_names
        }
    }

    impl SessionEventApplierInput for Input {
        fn observe_session_event(&mut self, event: &SessionEvent) {
            if self.observed {
                self.say("observe", json!(event.id));
            }
        }
        fn copy(&self) -> &'static TuiCopy {
            default_tui_copy()
        }
        fn get_main_session_id(&self) -> Option<String> {
            self.main.clone()
        }
        fn set_last_event(&mut self, event: String) {
            self.say("setLastEvent", json!(event));
        }
    }

    #[test]
    fn the_applier_follows_the_recorded_scripts() {
        let scripts = record("applier");
        assert_eq!(scripts.len(), 7);
        for script in scripts {
            let trace = Trace::default();
            let sources = sources(&trace);
            let messages: Arc<Mutex<Vec<Message>>> = Arc::default();
            let mut hook = SessionEventApplierHook::default();
            let mut callbacks: Vec<TuiSessionEventSink> = Vec::new();
            for row in script["rows"].as_array().unwrap() {
                lock(&trace).clear();
                let step = &row["step"];
                let source = step[1].as_str().map(|name| &sources[name]);
                let event = || serde_json::from_value::<SessionEvent>(step[2].clone()).unwrap();
                match step[0].as_str().unwrap() {
                    "render" => {
                        let input = Input {
                            label: callbacks.len(),
                            main: script["main"].as_str().map(str::to_string),
                            observed: script["unobserved"] == json!(false),
                            trace: trace.clone(),
                            messages: messages.clone(),
                            assistant_message_ids: HashMap::new(),
                            tool_names: HashMap::new(),
                        };
                        callbacks.push(hook.update(
                            source.map(|source| &source.subscribe),
                            Arc::new(Mutex::new(input)),
                        ));
                    }
                    "emit" => Source::send(&source.unwrap().live, &event()),
                    "late" => Source::send(&source.unwrap().last, &event()),
                    "apply" => callbacks[step[1].as_u64().unwrap() as usize](&event()),
                    "end" => hook.stop(),
                    other => panic!("{other}"),
                }
                assert_eq!(json!(*lock(&trace)), row["trace"], "{step}");
            }
        }
    }

    #[test]
    fn the_window_forgets_the_oldest_ids_as_recorded() {
        let mut applied = AppliedSessionEventIds::default();
        for index in 0..MAX_REMEMBERED_EVENT_IDS {
            remember_session_event(&mut applied, &permission_event(&format!("x{index}")));
        }
        let rows = record("window");
        assert_eq!(rows.len(), 1);
        for row in rows[0].as_array().unwrap() {
            let event = permission_event(row["id"].as_str().unwrap());
            let passes = remember_session_event(&mut applied, &event);
            let found = json!({
                "id": event.id, "passes": passes, "size": applied.len(),
                "first": applied.order.front()
            });
            assert_eq!(&found, row);
        }
    }

    fn event(id: &str, session_id: &str, payload: serde_json::Value) -> SessionEvent {
        serde_json::from_value(json!({
            "id": id, "sessionId": session_id, "type": "tool_call_started",
            "timestamp": "1970-01-01T00:00:00.000Z", "traceId": "t", "sequenceNumber": 1,
            "payload": payload
        }))
        .expect("a session event")
    }

    #[test]
    fn the_gate_and_the_window_are_the_originals() {
        let main = event("e1", "s1", json!({}));
        assert!(is_main_session_event(&main, Some("s1")));
        assert!(!is_main_session_event(
            &event("e2", "s2", json!({})),
            Some("s1")
        ));
        assert!(is_main_session_event(&event("e2", "s2", json!({})), None));
        assert!(!is_main_session_event(
            &event("e3", "s1", json!({"source": "subagent"})),
            None
        ));
        let mut applied = AppliedSessionEventIds::default();
        assert!(remember_session_event(&mut applied, &main));
        assert!(!remember_session_event(&mut applied, &main));
        for index in 0..MAX_REMEMBERED_EVENT_IDS {
            remember_session_event(&mut applied, &event(&format!("x{index}"), "s1", json!({})));
        }
        assert_eq!(applied.len(), MAX_REMEMBERED_EVENT_IDS);
        assert!(!applied.contains("e1"));
        assert!(remember_session_event(
            &mut applied,
            &event("", "s1", json!({}))
        ));
    }
}

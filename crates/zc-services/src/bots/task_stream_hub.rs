//! Port of `packages/services/src/bots/taskStreamHub.ts` (51 lines): one live source of events for a
//! task, whatever the number of its targets.
//!
//! NO DEBUG: [`BotTaskStreamHub`] holds the keys of tasks and hands on the events of a conversation.
//!
//! THE RULE OF crates/zc-rpc/src/foundation.rs: this file takes no `Event` but handles of the same
//! kind. Dropping a handle does nothing. The listener that is handed to a source holds the list of
//! its targets alone, never the hub and never the source's handle, so that no circle closes. The
//! hub releases every source in its own dispose.
//!
//! The order of an event: every target is called with it, each on a thread of its own when there is
//! more than one, and the call of the source returns when the last one has ended. A slow target
//! holds up no other, and its failure is dropped, as the original's `allSettled` does it. A target
//! receives an event of a source that calls again only after its return one after the other.
//!
//! Differences:
//! - A stream leaves the hub before its source is released, so that no target joins one that is
//!   ending. The original releases the source first; only a source that calls `add` from its own
//!   dispose could tell (read, not probed).
//! - Two calls of `add` for a new task at the same moment both subscribe; the source of the later
//!   one is released at once, and its target joins the stream of the other. The original has no two
//!   threads; there a `subscribe` that calls `add` for its own task leaves two streams (read, not
//!   probed).
//!
//! Proven by the 11 `hub` rows of lanes/t26/group_g_probe.out, and by a test of its own for the slow
//! target of the original's botTaskStreamHub.test.ts (node 26.15.0; 24.14.0, which the original
//! pins, is not measured).

use std::sync::{Arc, Mutex, MutexGuard};

use zc_rpc::foundation::{Disposable, IDisposable};
use zc_rt::par::par_map;
use zc_shared::errors::SharedError;

/// What a target does with an event.
pub type BotTaskStreamListener<E> = Arc<dyn Fn(&E) -> Result<(), SharedError> + Send + Sync>;

/// What a source calls with every event.
pub type BotTaskStreamReceiver<E> = Arc<dyn Fn(&E) + Send + Sync>;

/// The targets of a stream by their keys, the oldest first.
type Targets<E> = Arc<Mutex<Vec<(String, BotTaskStreamListener<E>)>>>;

/// The streams by the keys of their tasks, the oldest first. Their lock is taken before that of a
/// stream's targets.
type Streams<E> = Arc<Mutex<Vec<(String, Arc<Stream<E>>)>>>;

struct Stream<E> {
    upstream: Disposable,
    targets: Targets<E>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Hands an event to every target and returns when the last one has ended.
fn deliver<E: Send + Sync>(targets: &Targets<E>, event: &E) {
    let listeners: Vec<BotTaskStreamListener<E>> =
        lock(targets).iter().map(|(_, it)| it.clone()).collect();
    // A target that fails is no matter of the others, nor of the source.
    let _ = par_map(listeners.clone(), listeners.len(), |receive| receive(event));
}

/// One target's place in a stream.
struct Target<E> {
    streams: Streams<E>,
    stream: Arc<Stream<E>>,
    target_key: String,
    listener: BotTaskStreamListener<E>,
}

impl<E: Send + Sync + 'static> IDisposable for Target<E> {
    /// Takes the target out, unless its key has another listener by now; the last one ends the
    /// stream.
    fn dispose(&self) {
        let is_last = {
            let mut streams = lock(&self.streams);
            let mut targets = lock(&self.stream.targets);
            let place = targets.iter().position(|(key, listener)| {
                *key == self.target_key && Arc::ptr_eq(listener, &self.listener)
            });
            let Some(place) = place else {
                return;
            };
            targets.remove(place);
            if targets.is_empty() {
                streams.retain(|(_, stream)| !Arc::ptr_eq(stream, &self.stream));
            }
            targets.is_empty()
        };
        if is_last {
            self.stream.upstream.dispose();
        }
    }
}

/// The streams of the tasks.
pub struct BotTaskStreamHub<E> {
    streams: Streams<E>,
}

/// A hub without a stream.
pub fn create_bot_task_stream_hub<E: Send + Sync + 'static>() -> BotTaskStreamHub<E> {
    BotTaskStreamHub {
        streams: Streams::default(),
    }
}

impl<E: Send + Sync + 'static> BotTaskStreamHub<E> {
    /// Sets the listener of a target in the stream of a task, or in `new` when the task has none;
    /// none when there is neither.
    fn join(
        &self,
        task_key: &str,
        target_key: &str,
        listener: &BotTaskStreamListener<E>,
        new: Option<&Arc<Stream<E>>>,
    ) -> Option<Arc<Stream<E>>> {
        let mut streams = lock(&self.streams);
        let standing = streams.iter().find(|(key, _)| key == task_key);
        let stream = match standing {
            Some((_, stream)) => stream.clone(),
            None => {
                let stream = new?.clone();
                streams.push((task_key.to_owned(), stream.clone()));
                stream
            }
        };
        let mut targets = lock(&stream.targets);
        match targets.iter_mut().find(|(key, _)| key == target_key) {
            Some((_, standing)) => *standing = listener.clone(),
            None => targets.push((target_key.to_owned(), listener.clone())),
        }
        drop(targets);
        Some(stream)
    }

    /// Adds a target to the stream of a task; `subscribe` is asked for a source when the task has
    /// no stream. A target that is there already gets the new listener. The answer takes the
    /// target out again.
    pub fn add(
        &self,
        task_key: &str,
        target_key: &str,
        subscribe: impl FnOnce(BotTaskStreamReceiver<E>) -> Disposable,
        listener: BotTaskStreamListener<E>,
    ) -> Disposable {
        let stream = self
            .join(task_key, target_key, &listener, None)
            .unwrap_or_else(|| {
                let targets = Targets::default();
                let of_source = targets.clone();
                let upstream = subscribe(Arc::new(move |event| deliver(&of_source, event)));
                let new = Arc::new(Stream { upstream, targets });
                let joined = self
                    .join(task_key, target_key, &listener, Some(&new))
                    .unwrap_or_else(|| new.clone());
                if !Arc::ptr_eq(&joined, &new) {
                    new.upstream.dispose();
                }
                joined
            });
        Arc::new(Target {
            streams: self.streams.clone(),
            stream,
            target_key: target_key.to_owned(),
            listener,
        })
    }

    /// Takes every target out and releases every source.
    pub fn dispose(&self) {
        let streams = std::mem::take(&mut *lock(&self.streams));
        for (_, stream) in streams {
            lock(&stream.targets).clear();
            stream.upstream.dispose();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rpc::foundation::to_disposable;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    type Log = Arc<Mutex<Vec<Value>>>;

    fn note(log: &Log, line: Value) {
        log.lock().expect("no target panics").push(line);
    }

    /// What was noted since the last call, by its text: the targets of an event have no order here.
    fn taken(log: &Log) -> Vec<String> {
        let lines = std::mem::take(&mut *log.lock().expect("no target panics"));
        let mut lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        lines.sort();
        lines
    }

    fn listener_of(name: &str, log: &Log) -> BotTaskStreamListener<u64> {
        let (name, log) = (name.to_owned(), log.clone());
        Arc::new(move |event| {
            note(&log, json!(["got", name, event]));
            if name == "bad" || name == "rejects" {
                return Err(SharedError::message("failed"));
            }
            Ok(())
        })
    }

    #[test]
    fn targets_share_a_source_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "hub" {
                continue;
            }
            count += 1;
            let hub = create_bot_task_stream_hub::<u64>();
            let log = Log::default();
            let mut sources: Vec<BotTaskStreamReceiver<u64>> = Vec::new();
            let mut handles: Vec<Disposable> = Vec::new();
            let mut listeners: HashMap<String, BotTaskStreamListener<u64>> = HashMap::new();
            let steps = row["steps"].as_array().expect("steps");
            let answers = row["answers"].as_array().expect("answers");
            for (at, (step, wanted)) in steps.iter().zip(answers).enumerate() {
                let text = |key: &str| step[key].as_str().expect("a text");
                let index = |key: &str| step[key].as_u64().expect("a number") as usize;
                match text("op") {
                    "add" => {
                        let listener = listeners
                            .entry(text("listener").to_owned())
                            .or_insert_with(|| listener_of(text("listener"), &log))
                            .clone();
                        let subscribe = |receiver: BotTaskStreamReceiver<u64>| {
                            let source = sources.len();
                            sources.push(receiver.clone());
                            note(&log, json!(["subscribed", source]));
                            if let Some(event) = step["fires"].as_u64() {
                                receiver(&event);
                            }
                            let log = log.clone();
                            to_disposable(move || note(&log, json!(["stopped", source])))
                        };
                        handles.push(hub.add(text("task"), text("target"), subscribe, listener));
                    }
                    "emit" => {
                        if let Some(source) = sources.get(index("source")) {
                            source(&step["event"].as_u64().expect("an event"));
                        }
                    }
                    "dispose" => handles[index("handle")].dispose(),
                    _ => hub.dispose(),
                }
                let mut wanted: Vec<String> = wanted
                    .as_array()
                    .expect("a log")
                    .iter()
                    .map(Value::to_string)
                    .collect();
                wanted.sort();
                assert_eq!(taken(&log), wanted, "hub row {count}, step {at}");
            }
        }
        assert_eq!(count, 11);
    }

    /// THE ORDER IT PROVES: the second target has the event while the first still works on it, and
    /// the source's call returns after the first has ended.
    #[test]
    fn a_slow_target_holds_up_no_other() {
        let hub = create_bot_task_stream_hub::<u64>();
        let log = Log::default();
        let (open, is_open) = channel::<()>();
        let (got, has_got) = channel();
        let (is_open, slow) = (Mutex::new(is_open), log.clone());
        let mut source: Option<BotTaskStreamReceiver<u64>> = None;
        hub.add(
            "task",
            "slow",
            |receiver| {
                source = Some(receiver);
                to_disposable(|| ())
            },
            Arc::new(move |_| {
                let is_open = is_open.lock().expect("no target panics");
                is_open
                    .recv_timeout(LIMIT)
                    .expect("the test opens the gate");
                note(&slow, json!("the slow one ends"));
                Err(SharedError::message("failed"))
            }),
        );
        hub.add(
            "task",
            "quick",
            |_| unreachable!("the task has its source"),
            Arc::new(move |event| {
                got.send(*event).expect("the test listens");
                Ok(())
            }),
        );
        let source = source.expect("the hub subscribed");
        thread::scope(|scope| {
            let (source, ended) = (&source, log.clone());
            let event = scope.spawn(move || {
                source(&1);
                note(&ended, json!("the source goes on"));
            });
            assert_eq!(has_got.recv_timeout(LIMIT), Ok(1));
            note(&log, json!("the quick one has it"));
            open.send(()).expect("the slow one waits");
            event.join().expect("no target panics");
        });
        assert_eq!(
            json!(*log.lock().expect("no target panics")),
            json!([
                "the quick one has it",
                "the slow one ends",
                "the source goes on"
            ])
        );
    }
}

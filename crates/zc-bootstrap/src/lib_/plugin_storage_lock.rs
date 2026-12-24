//! Port of `apps/zcode-cli/packages/bootstrap/src/lib/plugin-storage-lock.ts` (28 lines): the
//! changes of one plugin storage (install, update, uninstall, restore) run one after the other,
//! in the order in which they came. Two of them at once would mix their reading and writing of
//! `installed_plugins.json`, of the cache and of the user's configuration.
//!
//! It holds inside one process only, as in the original. An operation that asks for the lock of
//! its own storage again waits for ever, there and here.
//!
//! Difference of form: the original chains promises; here the caller's thread waits for its turn.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// The numbers of one storage: the next one to give out, the one whose turn it is.
#[derive(Default)]
struct Queue {
    next: u64,
    serving: u64,
}

static QUEUES: Mutex<Option<HashMap<String, Queue>>> = Mutex::new(None);
static TURN: Condvar = Condvar::new();

fn queues() -> MutexGuard<'static, Option<HashMap<String, Queue>>> {
    QUEUES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets the next operation run, also after a panic of this one.
struct Turn<'a> {
    storage_root: &'a str,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut queues = queues();
        let queues = queues.get_or_insert_default();
        if let Some(queue) = queues.get_mut(self.storage_root) {
            queue.serving += 1;
            if queue.serving == queue.next {
                queues.remove(self.storage_root);
            }
        }
        TURN.notify_all();
    }
}

/// Runs `operation` when every earlier one of the same storage has ended, however it ended.
pub fn with_plugin_storage_lock<T>(storage_root: &str, operation: impl FnOnce() -> T) -> T {
    let mut waiting = queues();
    let queue = waiting
        .get_or_insert_default()
        .entry(storage_root.to_string())
        .or_default();
    let ticket = queue.next;
    queue.next += 1;
    while waiting
        .as_ref()
        .and_then(|queues| queues.get(storage_root))
        .is_some_and(|queue| queue.serving != ticket)
    {
        waiting = TURN.wait(waiting).unwrap_or_else(PoisonError::into_inner);
    }
    drop(waiting);
    let _turn = Turn { storage_root };
    operation()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::*;

    /// The row `queue` of plugin_seed_leaves_probe.out. The first operation of `a` ends only
    /// after the one of `b` has: two storages do not wait for each other.
    #[test]
    fn operations_of_one_storage_run_in_their_order() {
        let record = include_str!("../../../../lanes/t23/plugin_seed_leaves_probe.out");
        let row = record.lines().last().expect("a last row");
        let row: Value = serde_json::from_str(row).expect("a JSON row");
        assert_eq!(row["kind"], "queue");

        let events = Mutex::new(Vec::new());
        let say = |event: String| events.lock().expect("the events").push(event);
        let (b_ended, wait_for_b) = channel::<()>();
        let (a_started, wait_for_a) = channel::<()>();
        let waiting = |count: u64| {
            while queues()
                .as_ref()
                .and_then(|queues| queues.get("queue-test-a"))
                .is_none_or(|queue| queue.next - queue.serving < count)
            {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let run = |root: &str, name: &str, body: &dyn Fn()| -> Result<String, String> {
            with_plugin_storage_lock(root, || {
                say(format!("start {name}"));
                body();
                say(format!("end {name}"));
                match name {
                    "a2" => Err(format!("{name} failed")),
                    _ => Ok(name.to_string()),
                }
            })
        };
        let results = std::thread::scope(|scope| {
            let a1 = scope.spawn(|| {
                let wait_for_b = wait_for_b;
                run("queue-test-a", "a1", &|| {
                    a_started.send(()).expect("the test waits");
                    wait_for_b.recv().expect("b ends");
                })
            });
            wait_for_a.recv().expect("a1 starts");
            let a2 = scope.spawn(|| run("queue-test-a", "a2", &|| {}));
            waiting(2);
            let a3 = scope.spawn(|| run("queue-test-a", "a3", &|| {}));
            waiting(3);
            let b1 = run("queue-test-b", "b1", &|| {});
            b_ended.send(()).expect("a1 waits");
            [a1, a2, a3]
                .map(|thread| thread.join().expect("no panic"))
                .into_iter()
                .chain([b1])
                .map(|result| match result {
                    Ok(value) => format!("value {value}"),
                    Err(message) => format!("error {message}"),
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(json!(results), row["results"]);
        assert_eq!(json!(*events.lock().expect("the events")), row["events"]);
        // Only its own storages: another test of this process may hold a lock at this moment.
        let left = |root: &str| queues().get_or_insert_default().contains_key(root);
        assert!(!left("queue-test-a") && !left("queue-test-b"));
    }
}

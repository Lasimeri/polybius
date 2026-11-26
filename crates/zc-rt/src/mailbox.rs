//! Single-consumer mailbox: the port's replacement for `select` and for awaiting several
//! promises. Every event source of a component (model stream, tool results, timers, user input,
//! cancellation) posts into one mailbox, and one thread receives.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::cancel::CancelToken;
use crate::error::{CancelReason, RtError, RtResult};

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    ready: Condvar,
    senders: AtomicUsize,
}

struct Queue<T> {
    items: VecDeque<T>,
    receiver_alive: bool,
}

fn relock<T>(shared: &Shared<T>) -> MutexGuard<'_, Queue<T>> {
    shared
        .queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The sending half; cloneable, usable from any thread.
pub struct Sender<T> {
    shared: Arc<Shared<T>>,
}

/// The receiving half; exactly one per mailbox.
pub struct Mailbox<T> {
    shared: Arc<Shared<T>>,
}

/// Creates an unbounded mailbox.
pub fn mailbox<T>() -> (Sender<T>, Mailbox<T>) {
    let shared = Arc::new(Shared {
        queue: Mutex::new(Queue {
            items: VecDeque::new(),
            receiver_alive: true,
        }),
        ready: Condvar::new(),
        senders: AtomicUsize::new(1),
    });
    (
        Sender {
            shared: shared.clone(),
        },
        Mailbox { shared },
    )
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.shared.senders.fetch_add(1, Ordering::SeqCst);
        Sender {
            shared: self.shared.clone(),
        }
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        if self.shared.senders.fetch_sub(1, Ordering::SeqCst) == 1 {
            drop(relock(&self.shared));
            self.shared.ready.notify_all();
        }
    }
}

impl<T> Sender<T> {
    /// Posts a message. Returns it back when the receiver is gone.
    pub fn send(&self, message: T) -> Result<(), T> {
        let mut queue = relock(&self.shared);
        if !queue.receiver_alive {
            return Err(message);
        }
        queue.items.push_back(message);
        drop(queue);
        self.shared.ready.notify_one();
        Ok(())
    }
}

impl<T> Drop for Mailbox<T> {
    fn drop(&mut self) {
        let mut queue = relock(&self.shared);
        queue.receiver_alive = false;
        queue.items.clear();
    }
}

impl<T: Send + 'static> Mailbox<T> {
    /// Takes a message if one is waiting.
    pub fn try_recv(&self) -> Option<T> {
        relock(&self.shared).items.pop_front()
    }

    /// Blocks for the next message. `Err(Cancelled)` when `cancel` fires first, `Err(Closed)`
    /// when the queue is empty and every sender is gone. Queued messages are delivered before
    /// either error.
    pub fn recv(&self, cancel: &CancelToken) -> RtResult<T> {
        match self.recv_until(None, cancel)? {
            Some(message) => Ok(message),
            None => Err(RtError::Closed),
        }
    }

    /// Like [`Mailbox::recv`] with a real-time limit: `Ok(None)` when `timeout` passes first.
    pub fn recv_timeout(&self, timeout: Duration, cancel: &CancelToken) -> RtResult<Option<T>> {
        let deadline = Instant::now() + timeout;
        let mut queue = relock(&self.shared);
        loop {
            if let Some(message) = queue.items.pop_front() {
                return Ok(Some(message));
            }
            if let Some(reason) = cancel.reason() {
                return Err(RtError::Cancelled(reason));
            }
            if self.shared.senders.load(Ordering::SeqCst) == 0 {
                return Err(RtError::Closed);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            drop(queue);
            let waker = self.cancel_waker(cancel);
            queue = relock(&self.shared);
            if queue.items.is_empty()
                && !cancel.is_cancelled()
                && self.shared.senders.load(Ordering::SeqCst) > 0
            {
                queue = self
                    .shared
                    .ready
                    .wait_timeout(queue, deadline - now)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
            drop(waker);
        }
    }

    fn recv_until(&self, _limit: Option<Instant>, cancel: &CancelToken) -> RtResult<Option<T>> {
        let waker = self.cancel_waker(cancel);
        let mut queue = relock(&self.shared);
        loop {
            if let Some(message) = queue.items.pop_front() {
                drop(queue);
                drop(waker);
                return Ok(Some(message));
            }
            if let Some(reason) = cancel.reason() {
                return Err(RtError::Cancelled(reason));
            }
            if self.shared.senders.load(Ordering::SeqCst) == 0 {
                return Ok(None);
            }
            queue = self
                .shared
                .ready
                .wait(queue)
                .unwrap_or_else(|p| p.into_inner());
        }
    }

    /// Registers a cancel callback that wakes this mailbox's receiver.
    fn cancel_waker(&self, cancel: &CancelToken) -> crate::cancel::CancelGuard {
        let shared = self.shared.clone();
        cancel.on_cancel(move |_: &CancelReason| {
            drop(relock(&shared));
            shared.ready.notify_all();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivers_in_order_then_reports_closed() {
        let (tx, rx) = mailbox::<u32>();
        let second = tx.clone();
        tx.send(1).unwrap();
        second.send(2).unwrap();
        drop((tx, second));
        let never = CancelToken::new();
        assert_eq!(rx.recv(&never).unwrap(), 1);
        assert_eq!(rx.recv(&never).unwrap(), 2);
        assert!(matches!(rx.recv(&never), Err(RtError::Closed)));
    }

    #[test]
    fn recv_wakes_on_cancel_and_on_send_from_another_thread() {
        let (tx, rx) = mailbox::<&'static str>();
        let token = CancelToken::new();
        let remote = token.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            tx.send("hello").unwrap();
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
            tx
        });
        assert_eq!(rx.recv(&token).unwrap(), "hello");
        assert!(rx.recv(&token).unwrap_err().is_cancelled());
        drop(worker.join().unwrap());
    }

    #[test]
    fn timeout_and_dead_receiver() {
        let (tx, rx) = mailbox::<u8>();
        assert!(
            rx.recv_timeout(Duration::from_millis(10), &CancelToken::new())
                .unwrap()
                .is_none()
        );
        tx.send(7).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5), &CancelToken::new())
                .unwrap(),
            Some(7)
        );
        assert_eq!(rx.try_recv(), None);
        drop(rx);
        assert_eq!(tx.send(9), Err(9));
    }
}

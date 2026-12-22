//! Port of `apps/zcode-cli/packages/cli/src/runtime-event-subscriber.ts` (45 lines): reading the
//! runtime's cross-turn session event subscription.
//!
//! A module of its own because two hosts use it (headless `prompt-command.ts` and the terminal
//! interface's event relay); it only answers "can this runtime be subscribed across turns".
//!
//! Difference from the TypeScript: the original reads `subscribeEvents` dynamically from an
//! `unknown` runtime, because a test double injected through `RunDependencies.createZCodeApp`
//! may have any shape. Here the runtime is the typed `AgentRuntime`, which always has the
//! method, so the reader always answers with a subscriber.

use std::sync::Arc;

use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::session_port::SessionEventSink;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;

/// The detach handle of a subscription.
pub type DetachEvents = Box<dyn FnOnce() + Send>;

/// One session event callback.
pub type OnSessionEvent = Arc<dyn Fn(&SessionEvent) + Send + Sync>;

struct CallbackSink(OnSessionEvent);

impl SessionEventSink for CallbackSink {
    fn on_session_event(&self, event: &SessionEvent) {
        (self.0)(event);
    }
}

/// `readRuntimeEventSubscriber(runtime)(sink)`: subscribes `on_session_event` to every session
/// event of the runtime across turns; the returned function detaches it.
pub fn subscribe_runtime_events(
    runtime: &Arc<AgentRuntime>,
    on_session_event: OnSessionEvent,
) -> DetachEvents {
    let unsubscribe = runtime.subscribe_events(Arc::new(CallbackSink(on_session_event)));
    Box::new(move || drop(unsubscribe))
}

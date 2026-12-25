//! Port of `packages/services/src/zcode-agent/zcodeProtocolTransport.ts` (18 lines): what carries
//! the messages of the agent protocol.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! Differences:
//! - `disposeAndWait` is an optional method, and zcodeProtocolClient.ts asks at line 289 whether a
//!   transport has it. [`ZCodeProtocolTransport::dispose_and_wait`] answers `None` where a
//!   transport offers none, and has then done nothing.
//! - The code and the signal of a close can be absent or null in the original; here both are
//!   `None`. The event's one subscriber in the services, zcodeProtocolClient.ts line 123, reads
//!   neither: it reads the reason, and an empty reason as none.

use zc_rpc::foundation::{Event, IDisposable};
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol::index::ZCodeProtocolMessage;

/// The kind of a transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZCodeProtocolTransportKind {
    /// `"stdio"`
    Stdio,
    /// `"websocket"`
    Websocket,
    /// `"memory"`
    Memory,
}

/// Why a transport closed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeProtocolTransportClosedEvent {
    /// The exit code of the agent process.
    pub code: Option<i32>,
    /// The name of the signal that ended the agent process.
    pub signal: Option<String>,
    /// The reason in words.
    pub reason: Option<String>,
}

/// Carries protocol messages both ways.
pub trait ZCodeProtocolTransport: IDisposable {
    fn kind(&self) -> ZCodeProtocolTransportKind;

    fn on_message(&self) -> Event<ZCodeProtocolMessage>;

    fn on_close(&self) -> Event<ZCodeProtocolTransportClosedEvent>;

    fn send(&self, message: &ZCodeProtocolMessage) -> Result<(), SharedError>;

    /// Closes the transport and waits until it is closed; `None` where the transport offers no
    /// such wait.
    fn dispose_and_wait(&self) -> Option<Result<(), SharedError>> {
        None
    }
}

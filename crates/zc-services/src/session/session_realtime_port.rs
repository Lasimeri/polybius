//! Port of `packages/services/src/session/sessionRealtimePort.ts` (45 lines): what a session needs
//! of the other hosts that show or run the same task.
//!
//! Types only, proven by the files that use them.
//!
//! The original leaves the request's id out of what a caller hands over (`Omit`), for the port
//! gives it. A lease request without its id is a [`TaskRunLeaseTarget`]. A command without its id
//! is a function of the id, [`OwnerCommandWithoutId`]: no command with an empty id can exist, and
//! an implementation sees the command only after it has given the id.
//!
//! The two events keep the rule of zc_rpc::foundation: the trait holds no listener. A call that
//! waits takes a cancel token, which the original has not.

use zc_rpc::foundation::Event;
use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::task_realtime::{
    TaskOwnerCommandDelivery, TaskOwnerCommandRequest, TaskOwnerCommandResult,
    TaskRealtimeDeliveredEvent, TaskRealtimeEvent, TaskRealtimeHostDeliveryKind,
    TaskRunLeaseResult, TaskRunLeaseTarget, TaskStreamMirrorPublishOp, TaskStreamMirrorTarget,
};

/// Any of the commands to a task's owner, once it is given its `command_request_id`.
pub type OwnerCommandWithoutId = Box<dyn FnOnce(String) -> TaskOwnerCommandRequest + Send>;

pub trait SessionRealtimePort: Send + Sync {
    fn host_id(&self) -> &str;

    fn delivery_kind(&self) -> Option<TaskRealtimeHostDeliveryKind>;

    fn publish(&self, event: &TaskRealtimeEvent);

    fn acquire_task_run_lease(
        &self,
        target: &TaskRunLeaseTarget,
        cancel: &CancelToken,
    ) -> Result<TaskRunLeaseResult, SharedError>;

    fn release_task_run_lease(&self, target: &TaskRunLeaseTarget);

    fn publish_stream_op(&self, target: &TaskStreamMirrorTarget, op: &TaskStreamMirrorPublishOp);

    fn request_owner_command(
        &self,
        command: OwnerCommandWithoutId,
        cancel: &CancelToken,
    ) -> Result<TaskOwnerCommandResult, SharedError>;

    fn on_did_receive_event(&self) -> Event<TaskRealtimeDeliveredEvent>;

    fn on_did_receive_owner_command(&self) -> Event<TaskOwnerCommandDelivery>;

    fn publish_owner_command_result(&self, result: &TaskOwnerCommandResult);

    fn dispose(&self);
}

//! Port of `packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts`
//! (48 lines): the contract of the service that brings the attachments of a prompt to the machine
//! where the session runs.
//!
//! The interface knows this service alone and none of the ways to reach another machine. A local
//! host answers the path of the file itself and copies nothing; for a remote host the file is
//! staged over there first.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.

use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// How far a transfer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAttachmentTransferPhase {
    /// `"uploading"`
    Uploading,
    /// `"committing"`
    Committing,
    /// `"complete"`
    Complete,
    /// `"canceled"`
    Canceled,
}

/// The progress of a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAttachmentTransferProgress {
    /// The operation.
    pub operation_id: String,
    /// The phase.
    pub phase: PromptAttachmentTransferPhase,
    /// The bytes that are sent.
    pub uploaded_bytes: u64,
    /// The bytes there are.
    pub total_bytes: u64,
}

/// Asks for a file to be staged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptAttachmentStageParams {
    /// The operation.
    pub operation_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The identity of a remote workspace.
    pub workspace_identity: Option<String>,
    /// The runtime session of a remote workspace.
    pub remote_session_id: Option<String>,
    /// Where the file lies on this machine.
    pub local_path: String,
    /// Its name.
    pub file_name: String,
    /// Its MIME type.
    pub mime: String,
    /// Its size, where the caller knows it.
    pub size_bytes: Option<u64>,
}

/// A file that the session can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAttachmentStageResult {
    /// The operation.
    pub operation_id: String,
    /// What names the file for the session.
    pub ref_: String,
    /// Its size.
    pub bytes: u64,
    /// Whether it was copied.
    pub staged: bool,
}

/// Stages the attachments of prompts.
pub trait IPromptAttachmentTransferService: Send + Sync {
    fn stage(
        &self,
        params: &PromptAttachmentStageParams,
    ) -> Result<PromptAttachmentStageResult, SharedError>;

    fn adopt(&self, operation_id: &str) -> Result<(), SharedError>;

    fn cancel(&self, operation_id: &str) -> Result<(), SharedError>;

    fn cleanup(&self, operation_id: &str) -> Result<(), SharedError>;

    /// The progress of one transfer.
    fn on_dynamic_progress(&self, operation_id: &str) -> Event<PromptAttachmentTransferProgress>;
}

pub const I_PROMPT_ATTACHMENT_TRANSFER_SERVICE: ServiceDescriptor<
    dyn IPromptAttachmentTransferService,
> = create_service_descriptor(ServiceChannels::PromptAttachmentTransfer.as_str());

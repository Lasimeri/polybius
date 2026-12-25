//! Port of `packages/services/src/feedback/feedback.ts` (67 lines): the contract of the feedback
//! service.
//!
//! The contract alone: no host, no address and no request stands in it, in the original neither.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! Names added for the shapes that the original writes in place: [`FeedbackUploadPhase`],
//! [`FeedbackAttachmentFile`], [`FeedbackAttachmentData`], [`FeedbackLogArchiveOptions`],
//! [`FeedbackLogArchive`]. The options of `attachLogsFromExport` have one optional flag, which is
//! the parameter itself here.
//!
//! [`FeedbackAttachmentData`] has no Debug: it holds the content of a user's file.

use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::feedback::{
    CreateFeedbackTicketInput, FeedbackAttachment, FeedbackAttachmentKind, FeedbackComment,
    FeedbackDeviceInfo, FeedbackListQuery, FeedbackListResult, FeedbackTicketDetail,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// How far an upload is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackUploadPhase {
    /// `"preparing"`
    Preparing,
    /// `"uploading"`
    Uploading,
    /// `"complete"`
    Complete,
    /// `"canceled"`
    Canceled,
}

/// The progress of an upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackUploadProgress {
    /// The upload.
    pub id: String,
    /// The phase.
    pub phase: FeedbackUploadPhase,
    /// The bytes that are sent.
    pub uploaded_bytes: u64,
    /// The bytes there are.
    pub total_bytes: u64,
}

/// The options of [`IFeedbackService::create`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackCreateOptions {
    /// The operation, for its cancellation.
    pub operation_id: Option<String>,
}

/// A file to attach, by its path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackAttachmentFile {
    /// The path.
    pub path: String,
    /// The name to give it.
    pub filename: Option<String>,
    /// Its content type.
    pub content_type: Option<String>,
    /// The message it belongs to.
    pub message_id: Option<String>,
}

/// A file to attach, by its content.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FeedbackAttachmentData {
    /// The content in Base64.
    pub data_base64: String,
    /// The name to give it.
    pub filename: String,
    /// Its content type.
    pub content_type: String,
    /// The message it belongs to.
    pub message_id: Option<String>,
}

/// The options of [`IFeedbackService::prepare_compact_log_archive`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackLogArchiveOptions {
    /// Whether the archive holds everything.
    pub full: Option<bool>,
    /// The upload whose progress is told.
    pub progress_id: Option<String>,
}

/// An archive of logs that lies ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackLogArchive {
    /// Its path.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
}

/// Creates feedback tickets, reads them and attaches files to them.
pub trait IFeedbackService: Send + Sync {
    fn create(
        &self,
        input: &CreateFeedbackTicketInput,
        options: Option<&FeedbackCreateOptions>,
    ) -> Result<FeedbackTicketDetail, SharedError>;

    fn cancel_create(&self, operation_id: &str) -> Result<(), SharedError>;

    fn list(&self, query: Option<&FeedbackListQuery>) -> Result<FeedbackListResult, SharedError>;

    fn get(&self, id: &str) -> Result<FeedbackTicketDetail, SharedError>;

    fn comment(&self, id: &str, body: &str) -> Result<FeedbackComment, SharedError>;

    fn upload_attachment(
        &self,
        id: &str,
        kind: FeedbackAttachmentKind,
        file: &FeedbackAttachmentFile,
    ) -> Result<FeedbackAttachment, SharedError>;

    fn upload_attachment_with_progress(
        &self,
        id: &str,
        kind: FeedbackAttachmentKind,
        file: &FeedbackAttachmentFile,
        progress_id: &str,
    ) -> Result<FeedbackAttachment, SharedError>;

    fn cancel_upload(&self, progress_id: &str) -> Result<(), SharedError>;

    /// The progress of one upload.
    fn on_dynamic_upload_progress(&self, id: &str) -> Event<FeedbackUploadProgress>;

    fn upload_attachment_data(
        &self,
        id: &str,
        kind: FeedbackAttachmentKind,
        file: &FeedbackAttachmentData,
    ) -> Result<FeedbackAttachment, SharedError>;

    fn attach_logs_from_export(
        &self,
        id: &str,
        full: Option<bool>,
    ) -> Result<FeedbackAttachment, SharedError>;

    fn get_device_snapshot(&self) -> Result<FeedbackDeviceInfo, SharedError>;

    fn prepare_compact_log_archive(
        &self,
        options: Option<&FeedbackLogArchiveOptions>,
    ) -> Result<FeedbackLogArchive, SharedError>;

    fn cleanup_prepared_log_archive(&self, path: &str) -> Result<(), SharedError>;

    fn reveal_log_archive(&self, path: &str) -> Result<(), SharedError>;
}

pub const I_FEEDBACK_SERVICE: ServiceDescriptor<dyn IFeedbackService> =
    create_service_descriptor(ServiceChannels::Feedback.as_str());

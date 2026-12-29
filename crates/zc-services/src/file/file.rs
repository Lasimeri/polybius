//! Port of `packages/services/src/file/file.ts` (82 lines): the service of the files of a host.
//!
//! Parameters are taken one by one but for [`WorkspaceFileSearchParams`]. Names of the port for
//! what the original writes in place: [`FileExistence`], [`EnsuredConversationWorkspace`],
//! [`EnsuredWorkspacePurpose`], [`WorkspaceFileSearchIgnore`], [`WorkspaceFileSearchIgnoreSource`],
//! [`WorkspaceFileSearchIgnoreTransform`].
//!
//! ANSWERS WITH ONE MEMBER are that member here. Whoever puts one on a wire writes the original's
//! object:
//! - `create_default_workspace` and `create_scratch_workspace`: `{ path }`;
//! - `apply_workspace_file_search_ignore_transform`: `{ content }`.
//!
//! RECORDED DEVIATION, THE PACKED LIST IN PIECES. `list_workspace_files_range` answers the UTF-16
//! units of its piece, where the original answers a string:
//! - `offset` and `length` count UTF-16 units of the packed text, as the answer of
//!   `list_workspace_files_length` does.
//! - An edge may fall inside a surrogate pair, and the two halves heal only when the pieces are
//!   joined. The original's string holds a half; a `String` does not, and a file's name would be
//!   lost in silence.
//! - A CALLER MUST NOT DECODE A PIECE BY ITSELF: it joins the units of all pieces and decodes once.
//!
//! Read, not probed. OWED by the file that implements the method: a row with a name above U+FFFF
//! across an edge.
//!
//! UNITS elsewhere: `offset` and `length` of `read_text_file` and of `read_file_range`, and every
//! `max_bytes`, count bytes (for `read_text_file` by the comments of its answer's type; read, not
//! probed).
//!
//! CANCEL TOKENS. The original has no signal here. The three methods that can walk a whole
//! workspace take one: `search_workspace_files`, `list_workspace_files_length`,
//! `list_workspace_files_range`. The other 14 take none, for they touch one file, one directory or
//! the paths they are given (judged).
//!
//! No Debug: [`WorkspaceFileSearchParams`], [`FileExistence`], [`EnsuredConversationWorkspace`]
//! and [`WorkspaceFileSearchIgnore`]. They hold paths, a query and the content of a user's file.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::protocol::{
    FileBinaryPreview, FileEntry, FileMediaPreview, FileStat, FileTextSlice, WorkspaceFileEntry,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`IFileService::search_workspace_files`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceFileSearchParams {
    pub root_path: String,
    pub workspace_identity: Option<String>,
    pub query: String,
    pub limit: Option<u64>,
    /// A second scan after one without a hit: it passes by an index of the files that has not
    /// expired yet.
    pub refresh: Option<bool>,
}

/// Whether one path exists.
#[derive(Clone, PartialEq, Eq)]
pub struct FileExistence {
    pub path: String,
    pub exists: bool,
}

/// What [`IFileService::ensure_conversation_workspace`] answers.
#[derive(Clone, PartialEq, Eq)]
pub struct EnsuredConversationWorkspace {
    pub path: String,
    pub created: bool,
    pub workspace_purpose: EnsuredWorkspacePurpose,
}

/// The one purpose the original names, `conversation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnsuredWorkspacePurpose {
    Conversation,
}

/// The rules that keep files out of the search of a workspace.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceFileSearchIgnore {
    pub content: String,
    pub source: WorkspaceFileSearchIgnoreSource,
}

/// Where the text of the rules comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileSearchIgnoreSource {
    /// The content of the file, which exists.
    File,
    /// A preview of the first content: the file does not exist, and only saving writes it.
    Template,
}

/// What the settings page can do to one section of the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileSearchIgnoreTransform {
    /// `sync-gitignore`: rewrites the section taken from gitignore alone; the defaults and the
    /// user's own section stay.
    SyncGitignore,
    /// `reset-defaults`: resets the section of the defaults alone; the section taken from gitignore
    /// and the user's own stay.
    ResetDefaults,
}

pub trait IFileService: Send + Sync {
    /// The host matches and answers a bounded list of candidates, so that a screen need not fetch
    /// the whole index of the files.
    fn search_workspace_files(
        &self,
        params: &WorkspaceFileSearchParams,
        cancel: &CancelToken,
    ) -> Result<Vec<WorkspaceFileEntry>, SharedError>;

    fn readdir(
        &self,
        path: &str,
        include_hidden: Option<bool>,
    ) -> Result<Vec<FileEntry>, SharedError>;

    fn stat(&self, path: &str) -> Result<FileStat, SharedError>;

    fn check_files_exist(&self, paths: &[String]) -> Result<Vec<FileExistence>, SharedError>;

    fn resolve_path(&self, path: &str) -> Result<String, SharedError>;

    fn ensure_conversation_workspace(&self) -> Result<EnsuredConversationWorkspace, SharedError>;

    /// The path of the workspace.
    fn create_default_workspace(&self) -> Result<String, SharedError>;

    /// The path of the workspace.
    fn create_scratch_workspace(&self, name: &str) -> Result<String, SharedError>;

    fn read_text_file(
        &self,
        path: &str,
        offset: Option<u64>,
        length: Option<u64>,
    ) -> Result<FileTextSlice, SharedError>;

    fn read_media_preview(
        &self,
        path: &str,
        max_bytes: Option<u64>,
    ) -> Result<FileMediaPreview, SharedError>;

    /// Reads a stretch of a file's raw bytes, so that a large binary file (a PDF) is loaded piece
    /// by piece as it is needed. At the end of the file the answer is shorter than asked.
    fn read_file_range(&self, path: &str, offset: u64, length: u64)
    -> Result<Vec<u8>, SharedError>;

    fn read_binary_preview(
        &self,
        path: &str,
        max_bytes: Option<u64>,
    ) -> Result<FileBinaryPreview, SharedError>;

    /// The length of the packed index of a workspace's files, in UTF-16 units. A caller fetches the
    /// text in pieces of a length it chooses with `list_workspace_files_range`.
    fn list_workspace_files_length(
        &self,
        root_path: &str,
        cancel: &CancelToken,
    ) -> Result<u64, SharedError>;

    /// The UTF-16 units from `offset` up to `offset + length` of the packed index, in the form of
    /// `workspace_file_entries_codec`. The pieces are joined before anything is decoded: an edge
    /// can fall inside a surrogate pair.
    ///
    /// The original keeps a piece below about 4 MB, for a larger message holds up its receiver for
    /// seconds; its host keeps the whole packed text for 60 seconds under a signature of the
    /// ignore file, so a piece is only a slice.
    fn list_workspace_files_range(
        &self,
        root_path: &str,
        offset: u64,
        length: u64,
        cancel: &CancelToken,
    ) -> Result<Vec<u16>, SharedError>;

    /// Reads the ignore rules of a workspace's search, for the settings page.
    fn read_workspace_file_search_ignore(
        &self,
        root_path: &str,
    ) -> Result<WorkspaceFileSearchIgnore, SharedError>;

    /// The new content after one section was changed. It fills the editor; only saving writes it.
    fn apply_workspace_file_search_ignore_transform(
        &self,
        root_path: &str,
        transform: WorkspaceFileSearchIgnoreTransform,
    ) -> Result<String, SharedError>;

    fn write_workspace_file_search_ignore(
        &self,
        root_path: &str,
        content: &str,
    ) -> Result<(), SharedError>;
}

pub const I_FILE_SERVICE: ServiceDescriptor<dyn IFileService> =
    create_service_descriptor(ServiceChannels::File.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_FILE_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "file/file.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_FILE_SERVICE.channel_name
        );
    }
}

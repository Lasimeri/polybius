//! Port of `packages/services/src/media-preview/mediaPreview.ts` (94 lines): how a screen gets at a
//! user's video or sound, as an address or as its bytes in base64.
//!
//! The file writes nothing, starts nothing, opens no connection and keeps no lock and no thread. It
//! asks the file service and up to two functions that are handed in, with nothing held.
//!
//! THE STAT RUNS BEFORE AUTHORIZE, so a path that authorize would refuse is already told apart as
//! absent, a directory or a file by the error that comes back. The original does it, the port
//! keeps it.
//!
//! ON THE INLINE WAY THIS FILE AUTHORIZES NOTHING: up to the limit, it reads what the file service
//! lets it read, and whether that service bounds a path is NOT READ here. The inline way is taken
//! wherever one of the two functions is missing, also when the other one is authorize.
//!
//! RECORDED DEVIATION, THE ERROR TEXTS. The original's three end in the path of the user's file;
//! the port's stop in front of its colon:
//! - `Unsupported media preview format: PATH`;
//! - `Path is not a media file: PATH`;
//! - `Media file is too large for inline preview: PATH`.
//!
//! An error of the file service or of the caller's functions goes through as it is.
//!
//! CANCEL TOKENS, the port's own: the original has no signal here. `prepare` and
//! `refresh_playback_url` take one, for an implementation can wait on another machine. `release`
//! takes none, because a cut release would leave the preview open: ITS IMPLEMENTER BOUNDS ITS
//! TIME. The implementation of this file looks at the token in four places: in front of the stat,
//! of authorize, of the address and of the read. A step under way ends, and the next one is not
//! begun. No look stands behind the address or the read, so an address that is made, which can hold
//! something in its host until a `release`, reaches its caller.
//!
//! OPTIONAL IN THE ORIGINAL: `refresh_playback_url` and `release`. Their default bodies answer
//! None, "this service has no such method"; the service of this file has neither.
//!
//! THE FUNCTION THAT MAKES THE ADDRESS answers a plain text in the original's type, and a throw of
//! it rejects `prepare`. Here it answers a `Result`.
//!
//! THE LIMIT is a whole number that is not negative. The original's type lets a fraction, a
//! negative number or NaN through (read, not probed).
//!
//! TIMES are milliseconds as JavaScript numbers, `f64`; nothing in this file makes one.
//! [`RefreshedPlaybackUrl`] is a name of the port for what the original writes in place.
//!
//! No Debug: [`MediaPreviewPreparation`], [`RefreshedPlaybackUrl`] and
//! [`MediaPreviewServiceOptions`]. They hold a user's path, an address, the content of a file. No
//! serde form: none of them crosses a wire in one process.
//!
//! Proven by lanes/t26/media_preview_probe.out (29 rows, bun 1.4.2).

use std::sync::Arc;

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::media_preview::MediaPreviewKind;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::file::file::IFileService;

/// What a screen plays.
#[derive(Clone, PartialEq)]
pub enum MediaPreviewPreparation {
    /// `local-url`: an address of this machine.
    LocalUrl {
        media_type: String,
        /// The path that authorize answered.
        path: String,
        size: u64,
        url: String,
    },
    /// `host-range-url`: an address that a host serves in ranges, for a time. This file makes none.
    HostRangeUrl {
        media_type: String,
        path: String,
        preview_id: String,
        size: u64,
        url: String,
        url_expires_at: f64,
    },
    /// `inline`: the content itself.
    Inline {
        data_base64: String,
        /// As the read names it.
        media_type: String,
        /// The path as the caller gave it.
        path: String,
        /// As the read counts it.
        size: u64,
    },
}

/// A new address for a preview whose old one runs out.
#[derive(Clone, PartialEq)]
pub struct RefreshedPlaybackUrl {
    pub url: String,
    pub expires_at: f64,
}

pub trait IMediaPreviewService: Send + Sync {
    fn prepare(
        &self,
        path: &str,
        expected_kind: MediaPreviewKind,
        cancel: &CancelToken,
    ) -> Result<MediaPreviewPreparation, SharedError>;

    /// None: this service has no such method.
    fn refresh_playback_url(
        &self,
        _preview_id: &str,
        _cancel: &CancelToken,
    ) -> Option<Result<RefreshedPlaybackUrl, SharedError>> {
        None
    }

    /// None: this service has no such method. Its implementer bounds its time.
    fn release(&self, _preview_id: &str) -> Option<Result<(), SharedError>> {
        None
    }
}

pub const I_MEDIA_PREVIEW_SERVICE: ServiceDescriptor<dyn IMediaPreviewService> =
    create_service_descriptor(ServiceChannels::MediaPreview.as_str());

/// A function of the caller that turns a path into a text.
pub type MediaPreviewPathFunction = Arc<dyn Fn(&str) -> Result<String, SharedError> + Send + Sync>;

/// What [`create_media_preview_service`] is given.
#[derive(Clone)]
pub struct MediaPreviewServiceOptions {
    pub file_service: Arc<dyn IFileService>,
    /// Refuses a path or answers the one to serve.
    pub authorize_local_media_preview_path: Option<MediaPreviewPathFunction>,
    /// The address for a path that authorize answered.
    pub create_local_media_preview_url: Option<MediaPreviewPathFunction>,
    /// The most bytes that go inline; 8 MiB where nothing is given.
    pub inline_max_bytes: Option<u64>,
}

pub fn create_media_preview_service(
    options: MediaPreviewServiceOptions,
) -> Arc<dyn IMediaPreviewService> {
    Arc::new(MediaPreviewService { options })
}

struct MediaPreviewService {
    options: MediaPreviewServiceOptions,
}

/// The limit of the original where its caller gives none.
const DEFAULT_INLINE_MAX_BYTES: u64 = 8 * 1024 * 1024;

impl IMediaPreviewService for MediaPreviewService {
    fn prepare(
        &self,
        path: &str,
        expected_kind: MediaPreviewKind,
        cancel: &CancelToken,
    ) -> Result<MediaPreviewPreparation, SharedError> {
        let format = zc_shared::media_preview::get_media_preview_format(path)
            .filter(|format| format.kind == expected_kind)
            .ok_or_else(|| SharedError::message("Unsupported media preview format"))?;

        cancel.check()?;
        let stat = self.options.file_service.stat(path)?;
        let size = stat
            .size
            .filter(|_| stat.type_ == zc_shared::protocol::FileEntryType::File)
            .ok_or_else(|| SharedError::message("Path is not a media file"))?;

        if let (Some(authorize), Some(create_url)) = (
            &self.options.authorize_local_media_preview_path,
            &self.options.create_local_media_preview_url,
        ) {
            cancel.check()?;
            let canonical_path = authorize(path)?;
            // An address can register something in its host that a caller who has gone never
            // releases.
            cancel.check()?;
            let url = create_url(&canonical_path)?;
            return Ok(MediaPreviewPreparation::LocalUrl {
                media_type: format.media_type.to_owned(),
                path: canonical_path,
                size,
                url,
            });
        }

        let max_bytes = self
            .options
            .inline_max_bytes
            .unwrap_or(DEFAULT_INLINE_MAX_BYTES);
        if size > max_bytes {
            return Err(SharedError::message(
                "Media file is too large for inline preview",
            ));
        }

        cancel.check()?;
        let preview = self
            .options
            .file_service
            .read_media_preview(path, Some(max_bytes))?;
        Ok(MediaPreviewPreparation::Inline {
            data_base64: preview.data_base64,
            media_type: preview.media_type,
            path: path.to_owned(),
            size: preview.total_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_rt::{CancelReason, CancelToken};
    use zc_shared::errors::SharedError;
    use zc_shared::media_preview::MediaPreviewKind;
    use zc_shared::protocol::{
        FileBinaryPreview, FileEntry, FileMediaPreview, FileStat, FileTextSlice, WorkspaceFileEntry,
    };

    use super::{
        I_MEDIA_PREVIEW_SERVICE, IMediaPreviewService, MediaPreviewPathFunction,
        MediaPreviewPreparation, MediaPreviewServiceOptions, create_media_preview_service,
    };
    use crate::file::file::{
        EnsuredConversationWorkspace, FileExistence, IFileService, WorkspaceFileSearchIgnore,
        WorkspaceFileSearchIgnoreTransform, WorkspaceFileSearchParams,
    };

    const RECORD: &str = include_str!("../../../../lanes/t26/media_preview_probe.out");

    fn rows() -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .collect()
    }

    /// Every call of a double in order, and the step inside which the token fires.
    struct Calls {
        made: Mutex<Vec<Value>>,
        fires_in: Option<&'static str>,
        cancel: CancelToken,
    }

    impl Calls {
        fn note(&self, step: &str, call: Value) {
            self.made.lock().expect("the calls").push(call);
            if self.fires_in == Some(step) {
                self.cancel.cancel(CancelReason::User);
            }
        }

        fn taken(&self) -> Vec<Value> {
            self.made.lock().expect("the calls").clone()
        }
    }

    /// `{ answer }` or `{ error }` of a row.
    fn settle<T: serde::de::DeserializeOwned>(outcome: &Value) -> Result<T, SharedError> {
        match outcome["error"].as_str() {
            Some(error) => Err(SharedError::message(error)),
            None => Ok(serde_json::from_value(outcome["answer"].clone()).expect("an answer")),
        }
    }

    struct Files {
        calls: Arc<Calls>,
        stat: Value,
        read: Value,
    }

    impl Files {
        fn never<T>(&self) -> Result<T, SharedError> {
            self.calls.note("other", json!(["other"]));
            Err(SharedError::message("a method that is not asked"))
        }
    }

    impl IFileService for Files {
        fn stat(&self, path: &str) -> Result<FileStat, SharedError> {
            self.calls.note("stat", json!(["stat", path]));
            settle(&self.stat)
        }
        fn read_media_preview(
            &self,
            path: &str,
            max_bytes: Option<u64>,
        ) -> Result<FileMediaPreview, SharedError> {
            self.calls.note("read", json!(["read", path, max_bytes]));
            settle(&self.read)
        }
        fn search_workspace_files(
            &self,
            _: &WorkspaceFileSearchParams,
            _: &CancelToken,
        ) -> Result<Vec<WorkspaceFileEntry>, SharedError> {
            self.never()
        }
        fn readdir(&self, _: &str, _: Option<bool>) -> Result<Vec<FileEntry>, SharedError> {
            self.never()
        }
        fn check_files_exist(&self, _: &[String]) -> Result<Vec<FileExistence>, SharedError> {
            self.never()
        }
        fn resolve_path(&self, _: &str) -> Result<String, SharedError> {
            self.never()
        }
        fn ensure_conversation_workspace(
            &self,
        ) -> Result<EnsuredConversationWorkspace, SharedError> {
            self.never()
        }
        fn create_default_workspace(&self) -> Result<String, SharedError> {
            self.never()
        }
        fn create_scratch_workspace(&self, _: &str) -> Result<String, SharedError> {
            self.never()
        }
        fn read_text_file(
            &self,
            _: &str,
            _: Option<u64>,
            _: Option<u64>,
        ) -> Result<FileTextSlice, SharedError> {
            self.never()
        }
        fn read_file_range(&self, _: &str, _: u64, _: u64) -> Result<Vec<u8>, SharedError> {
            self.never()
        }
        fn read_binary_preview(
            &self,
            _: &str,
            _: Option<u64>,
        ) -> Result<FileBinaryPreview, SharedError> {
            self.never()
        }
        fn list_workspace_files_length(
            &self,
            _: &str,
            _: &CancelToken,
        ) -> Result<u64, SharedError> {
            self.never()
        }
        fn list_workspace_files_range(
            &self,
            _: &str,
            _: u64,
            _: u64,
            _: &CancelToken,
        ) -> Result<Vec<u16>, SharedError> {
            self.never()
        }
        fn read_workspace_file_search_ignore(
            &self,
            _: &str,
        ) -> Result<WorkspaceFileSearchIgnore, SharedError> {
            self.never()
        }
        fn apply_workspace_file_search_ignore_transform(
            &self,
            _: &str,
            _: WorkspaceFileSearchIgnoreTransform,
        ) -> Result<String, SharedError> {
            self.never()
        }
        fn write_workspace_file_search_ignore(&self, _: &str, _: &str) -> Result<(), SharedError> {
            self.never()
        }
    }

    /// A function of the caller, there only where the row has one.
    fn function(
        calls: &Arc<Calls>,
        step: &'static str,
        outcome: &Value,
    ) -> Option<MediaPreviewPathFunction> {
        if outcome.is_null() {
            return None;
        }
        let (calls, outcome) = (Arc::clone(calls), outcome.clone());
        Some(Arc::new(move |path: &str| {
            calls.note(step, json!([step, path]));
            settle(&outcome)
        }))
    }

    /// The service of a row's input over doubles.
    fn service(
        input: &Value,
        fires_in: Option<&'static str>,
    ) -> (Arc<dyn IMediaPreviewService>, Arc<Calls>) {
        let calls = Arc::new(Calls {
            made: Mutex::new(Vec::new()),
            fires_in,
            cancel: CancelToken::new(),
        });
        let service = create_media_preview_service(MediaPreviewServiceOptions {
            file_service: Arc::new(Files {
                calls: Arc::clone(&calls),
                stat: input["stat"].clone(),
                read: input["read"].clone(),
            }),
            authorize_local_media_preview_path: function(&calls, "authorize", &input["authorize"]),
            create_local_media_preview_url: function(&calls, "address", &input["address"]),
            inline_max_bytes: input["inlineMaxBytes"].as_u64(),
        });
        (service, calls)
    }

    fn prepare(
        service: &Arc<dyn IMediaPreviewService>,
        calls: &Calls,
        input: &Value,
    ) -> Result<MediaPreviewPreparation, SharedError> {
        let kind = match input["expectedKind"].as_str() {
            Some("video") => MediaPreviewKind::Video,
            Some("audio") => MediaPreviewKind::Audio,
            _ => panic!("a row with another kind"),
        };
        service.prepare(input["path"].as_str().expect("a path"), kind, &calls.cancel)
    }

    /// The object that the original answers.
    fn as_the_original(answer: &MediaPreviewPreparation) -> Value {
        match answer {
            MediaPreviewPreparation::LocalUrl {
                media_type,
                path,
                size,
                url,
            } => json!({ "kind": "local-url", "mediaType": media_type, "path": path,
                "size": size, "url": url }),
            MediaPreviewPreparation::HostRangeUrl { .. } => json!("this file makes none"),
            MediaPreviewPreparation::Inline {
                data_base64,
                media_type,
                path,
                size,
            } => json!({ "kind": "inline", "dataBase64": data_base64, "mediaType": media_type,
                "path": path, "size": size }),
        }
    }

    #[test]
    fn every_row_is_answered_as_the_original_answers_it() {
        let mut played = 0;
        let mut different = Vec::new();
        for row in rows().iter().filter(|row| row["kind"] == "case") {
            played += 1;
            let name = row["name"].as_str().expect("a name");
            let input = &row["input"];
            let (service, calls) = service(input, None);
            let as_recorded = match prepare(&service, &calls, input) {
                Ok(answer) => as_the_original(&answer) == row["answer"],
                Err(error) => row["error"].as_str().is_some_and(|text| {
                    // The recorded deviation: the port's text stops in front of the path.
                    let ending = format!(": {}", input["path"].as_str().expect("a path"));
                    error.to_string() == text.strip_suffix(&ending).unwrap_or(text)
                }),
            };
            if !as_recorded {
                different.push(format!("{name}: the outcome"));
            }
            if Value::Array(calls.taken()) != row["calls"] {
                different.push(format!("{name}: the calls"));
            }
        }
        assert_eq!(played, 27);
        assert!(different.is_empty(), "{}: {different:?}", different.len());
    }

    #[test]
    fn a_token_ends_the_work_in_front_of_the_next_step() {
        // The row, where the token fires, the calls that are made, whether an answer comes.
        let cases: [(&str, Option<&'static str>, &[&str], bool); 6] = [
            ("inline, video", Some("before"), &[], false),
            ("inline, video", Some("stat"), &["stat"], false),
            ("local address, video", Some("stat"), &["stat"], false),
            (
                "local address, video",
                Some("authorize"),
                &["stat", "authorize"],
                false,
            ),
            (
                "local address, video",
                Some("address"),
                &["stat", "authorize", "address"],
                true,
            ),
            ("inline, video", Some("read"), &["stat", "read"], true),
        ];
        let rows = rows();
        let mut different = Vec::new();
        for (name, fires_in, steps, answered) in cases {
            let row = rows
                .iter()
                .find(|row| row["name"] == name)
                .expect("the record holds the row");
            let (service, calls) = service(&row["input"], fires_in);
            if fires_in == Some("before") {
                calls.cancel.cancel(CancelReason::User);
            }
            let outcome = prepare(&service, &calls, &row["input"]);
            let as_expected = match &outcome {
                Ok(answer) => answered && as_the_original(answer) == row["answer"],
                Err(error) => !answered && error.is_cancelled(),
            };
            let made = calls.taken();
            let made: Vec<_> = made.iter().filter_map(|call| call[0].as_str()).collect();
            if !as_expected || made != steps {
                different.push((name, fires_in));
            }
        }
        assert!(different.is_empty(), "{}: {different:?}", different.len());
    }

    #[test]
    fn the_contract_is_the_one_of_the_original() {
        let rows = rows();
        let contract = rows
            .iter()
            .find(|row| row["kind"] == "contract")
            .expect("the record holds the row");
        assert_eq!(
            contract["channelName"],
            I_MEDIA_PREVIEW_SERVICE.channel_name
        );
        assert_eq!(contract["methods"], json!(["prepare"]));
        let (service, calls) = service(&json!({}), None);
        assert!(
            service
                .refresh_playback_url("invented", &calls.cancel)
                .is_none()
        );
        assert!(service.release("invented").is_none());
        assert!(calls.taken().is_empty());
    }
}

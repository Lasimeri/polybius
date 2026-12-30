//! Port of `packages/services/src/plugin-sync/pluginSyncArchive.ts` (317 lines): packs a user's
//! plugin files as tar in gzip in memory, and unpacks such an archive below a directory that the
//! caller names.
//!
//! WHERE THIS FILE TOUCHES THE DISK, all of it:
//! - A PATH IS JOINED in `make_directories`, one part at a time, behind
//!   `normalize_plugin_sync_relative_path` and `resolve_plugin_sync_path_within`, which
//!   [`extract_plugin_sync_archive`] calls for every entry before anything else is done with its
//!   path; and in `append_tar_entry`, a name that the directory itself listed.
//! - A SOURCE IS OPENED in `open_source`, without following a link and without blocking; the open
//!   file must be a regular one.
//! - A FILE IS OPENED FOR WRITING, AND ITS BYTES ARE WRITTEN, in `write_file`, without following a
//!   link. The sum of the sizes is judged against the limit before that call.
//! - A DIRECTORY IS MADE in `make_directories`, and the target with its parents at the head of
//!   [`extract_plugin_sync_archive`]. The target is made by one call that fails where it exists.
//!
//! A FAILURE OR A CANCELLATION OF [`extract_plugin_sync_archive`] LEAVES A PART BEHIND, as in the
//! original: THE CALLER REMOVES THE DIRECTORY. The token is asked before every entry.
//!
//! ITS TWIN IS skill_sync/skill_sync_archive.rs. The original has these functions twice, so does
//! the port. A CHANGE OF ONE OF THESE GUARDS IS CARRIED TO THE OTHER FILE: no link is followed, a
//! source is a regular file and its size is judged before it is read, an unpacking has a bound, a
//! header's checksum is judged, a size is plain octal digits, a path is checked before any join, a
//! target that stands is refused. NOT the same there: the bound, the order of the checks, the
//! rights of a file, the end of a tar.
//!
//! No error holds an absolute path or content. A path inside the archive is shown by
//! `escape_debug`, cut at 256 characters. No Debug: [`PluginSyncArchiveEntry`] (the content of a
//! user's file) and [`PluginSyncArchiveMetadata`] with its two parts (names out of a user's
//! settings).
//!
//! RECORDED DEVIATIONS, the original's side in the rows:
//! - The headers' user and group are "polybius" (the original writes its own name; no reader looks
//!   at them).
//! - A target that stands is refused; the original unpacks into it (row `a target that stands`).
//! - A header whose checksum is wrong is refused; the original compares none (row `a header with a
//!   wrong checksum`). All 115 headers of the `create` rows carry the right one.
//! - A size that is not plain octal digits is refused. The original reads `19` as 1, and at `9` it
//!   makes an empty file and ends without an error (9 rows). A negative size appears to loop
//!   without end there: read, not probed.
//! - Unpacking always has a bound: without a limit of the caller 50 MiB, where the original has
//!   none (read, not probed).
//! - Damage of the gzip is named as damage; with a limit the original calls it "exceeds limit" (6
//!   rows).
//! - A path with NUL is refused when an archive is built; the original writes it into the header
//!   (row `a path with NUL`).
//! - An unsupported source is named by its path in the archive, not by its place on the disk.
//!
//! Further differences: `now_ms` is handed in; a source's name that is not UTF-8 is refused (node
//! decodes it with loss: read, not probed); two names that `localeCompare` calls equal stand in the
//! order of their bytes. The order of names is `zc_libs::locale_compare`, whose header says for
//! which ranges of characters it is not proven.
//!
//! AS IN THE ORIGINAL: the mode of a directory entry is ignored; only the sizes of files count
//! toward the limit; a later entry of one path overwrites the earlier; a link or any other
//! non-file below a source refuses the whole archive; there is no bound on the size of a source
//! below 8 GiB, which a header no longer holds, on the number of its files or on its depth (a path
//! of more than 256 bytes ends the walk).
//!
//! NOT TESTED: a FIFO or a link that takes the place of a source between the question and the open
//! (a test cannot make the first without `unsafe` or a program, nor time the second); a directory
//! that becomes a link between the question and its listing would be followed.
//!
//! Proven by the 179 rows of lanes/t26/plugin_sync_archive_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::path::{Path, PathBuf};
use std::{fmt, io};

use serde::Serialize;
use zc_libs::codec;
use zc_rt::{CancelReason, CancelToken};

use super::plugin_sync_path;

/// The file in every archive that says which plugins it holds.
pub const PLUGIN_SYNC_METADATA_ARCHIVE_PATH: &str = ".zcode-plugin-sync.json";

/// One thing to pack.
#[derive(Clone, PartialEq)]
pub enum PluginSyncArchiveEntry {
    /// A file or a whole directory on the disk.
    Source {
        /// Where it is.
        source_path: PathBuf,
        /// Its path in the archive.
        archive_path: String,
    },
    /// A file whose content is handed in.
    Content {
        /// The content.
        content: Vec<u8>,
        /// Its path in the archive.
        archive_path: String,
        /// Its mode; 0644 where there is none.
        mode: Option<u32>,
        /// Its time in milliseconds; now where there is none.
        mtime_ms: Option<i64>,
    },
}

/// One plugin in the archive.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncArchivePlugin {
    /// Its name.
    pub name: String,
    /// Its id.
    pub plugin_id: String,
    /// Its directory in the archive.
    pub directory_name: String,
    /// Whether it is switched on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// One marketplace in the archive.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncArchiveMarketplaceSource {
    /// Its id.
    pub marketplace_id: String,
    /// Its directory in the archive.
    pub directory_name: String,
}

/// The content of [`PLUGIN_SYNC_METADATA_ARCHIVE_PATH`].
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncArchiveMetadata {
    /// The plugins.
    pub plugins: Vec<PluginSyncArchivePlugin>,
    /// The marketplaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marketplace_sources: Option<Vec<PluginSyncArchiveMarketplaceSource>>,
}

/// How to unpack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PluginSyncArchiveExtractOptions {
    /// The most bytes that all files together may have.
    pub max_extracted_bytes: Option<u64>,
}

/// Why an archive was not built or not unpacked. A `path` is one inside the archive, escaped and
/// cut.
#[derive(Debug)]
pub enum PluginSyncArchiveError {
    /// The caller's token fired.
    Cancelled(CancelReason),
    /// A path that could leave its directory.
    UnsafePath {
        /// The path.
        path: String,
    },
    /// A path that a header cannot hold.
    PathTooLong {
        /// The path.
        path: String,
    },
    /// A size or a time that a header cannot hold.
    HeaderValueTooLong {
        /// The number, in octal.
        value: String,
    },
    /// A source that is neither a file nor a directory.
    UnsupportedSource {
        /// Its path in the archive.
        path: String,
    },
    /// A name below a source directory that is not UTF-8.
    SourceNameNotUtf8 {
        /// The path of its directory in the archive.
        path: String,
    },
    /// The gzip is damaged.
    Damaged(codec::GunzipError),
    /// The files are larger than the caller allows.
    ExceedsLimit {
        /// The sizes up to and with the file that was refused.
        extracted: u64,
        /// What the caller allows.
        limit: u64,
    },
    /// The unpacked archive is larger than its bound.
    UnpackedTooLarge {
        /// The bound in bytes.
        max_output: usize,
    },
    /// An entry ends behind the end of the archive.
    Truncated,
    /// A header's checksum is wrong.
    InvalidChecksum,
    /// A size that is not plain octal digits.
    InvalidSize,
    /// An entry that is neither a file nor a directory.
    UnsupportedEntryType {
        /// The type, escaped.
        type_flag: String,
    },
    /// The disk refused a step.
    Io {
        /// The step.
        step: &'static str,
        /// The path in the archive, where the step has one.
        path: Option<String>,
        /// The kind of the refusal.
        kind: io::ErrorKind,
    },
}

impl fmt::Display for PluginSyncArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            Self::UnsafePath { path } => write!(f, "unsafe plugin archive path: {path}"),
            Self::PathTooLong { path } => write!(f, "plugin archive path is too long: {path}"),
            Self::HeaderValueTooLong { value } => {
                write!(f, "plugin archive header value is too long: {value}")
            }
            Self::UnsupportedSource { path } => {
                write!(f, "unsupported plugin archive source: {path}")
            }
            Self::SourceNameNotUtf8 { path } => {
                write!(f, "a name in a plugin archive source is not UTF-8: {path}")
            }
            Self::Damaged(reason) => write!(f, "damaged plugin sync archive: {reason}"),
            Self::ExceedsLimit { extracted, limit } => {
                write!(f, "plugin sync archive exceeds limit: {extracted}/{limit}")
            }
            Self::UnpackedTooLarge { max_output } => write!(
                f,
                "plugin sync archive exceeds limit: the unpacked data is larger than {max_output} bytes"
            ),
            Self::Truncated => f.write_str("truncated plugin sync archive entry"),
            Self::InvalidChecksum => f.write_str("wrong checksum of a plugin sync archive header"),
            Self::InvalidSize => f.write_str("invalid size of a plugin sync archive entry"),
            Self::UnsupportedEntryType { type_flag } => {
                write!(f, "unsupported plugin archive entry type: {type_flag}")
            }
            Self::Io {
                step,
                path: Some(path),
                kind,
            } => write!(f, "plugin sync archive: cannot {step}: {path}: {kind}"),
            Self::Io {
                step,
                path: None,
                kind,
            } => write!(f, "plugin sync archive: cannot {step}: {kind}"),
        }
    }
}

impl std::error::Error for PluginSyncArchiveError {}

/// A path inside the archive as an error shows it.
fn shown(path: &str) -> String {
    path.escape_debug().take(256).collect()
}

impl From<plugin_sync_path::UnsafePluginSyncPathError> for PluginSyncArchiveError {
    fn from(error: plugin_sync_path::UnsafePluginSyncPathError) -> Self {
        Self::UnsafePath {
            path: shown(&error.path),
        }
    }
}

/// The size of a block of a tar.
const TAR_BLOCK_SIZE: usize = 512;
/// The empty blocks at the end of a tar.
const TAR_END_BLOCK_BYTES: usize = TAR_BLOCK_SIZE * 2;
/// The user and the group in every header.
const TAR_OWNER: &str = "polybius";

/// What a header says.
struct TarHeader<'a> {
    entry_path: &'a str,
    mode: u32,
    mtime_seconds: i64,
    size: usize,
    type_flag: u8,
}

/// Packs the entries in their order, and the metadata behind them. `now_ms` is the time of what has
/// none of its own.
pub fn create_plugin_sync_archive(
    entries: &[PluginSyncArchiveEntry],
    metadata: &PluginSyncArchiveMetadata,
    now_ms: i64,
    cancel: &CancelToken,
) -> Result<Vec<u8>, PluginSyncArchiveError> {
    stop_if_cancelled(cancel)?;
    let mut tar = Vec::new();
    for entry in entries {
        stop_if_cancelled(cancel)?;
        match entry {
            PluginSyncArchiveEntry::Source {
                source_path,
                archive_path,
            } => {
                let archive_path = normalize_archive_path(archive_path)?;
                append_tar_entry(&mut tar, source_path, &archive_path, cancel)?;
            }
            PluginSyncArchiveEntry::Content {
                content,
                archive_path,
                mode,
                mtime_ms,
            } => append_tar_file(
                &mut tar,
                &normalize_archive_path(archive_path)?,
                content,
                mode.unwrap_or(0o644),
                mtime_ms.unwrap_or(now_ms).div_euclid(1000),
            )?,
        }
    }
    let mut text = serde_json::to_string_pretty(metadata)
        .expect("texts, booleans and lists always have a JSON form");
    text.push('\n');
    append_tar_file(
        &mut tar,
        PLUGIN_SYNC_METADATA_ARCHIVE_PATH,
        text.as_bytes(),
        0o644,
        now_ms.div_euclid(1000),
    )?;
    tar.resize(tar.len() + TAR_END_BLOCK_BYTES, 0);
    Ok(codec::gzip(&tar))
}

fn stop_if_cancelled(cancel: &CancelToken) -> Result<(), PluginSyncArchiveError> {
    match cancel.reason() {
        Some(reason) => Err(PluginSyncArchiveError::Cancelled(reason)),
        None => Ok(()),
    }
}

fn io_error(step: &'static str, path: Option<&str>, error: &io::Error) -> PluginSyncArchiveError {
    PluginSyncArchiveError::Io {
        step,
        path: path.map(shown),
        kind: error.kind(),
    }
}

/// Adds a file, or a directory with all that lies below it. No link is followed.
fn append_tar_entry(
    tar: &mut Vec<u8>,
    source_path: &Path,
    archive_path: &str,
    cancel: &CancelToken,
) -> Result<(), PluginSyncArchiveError> {
    use std::os::unix::fs::MetadataExt;
    use zc_libs::locale_compare::{CompareOptions, locale_compare};

    stop_if_cancelled(cancel)?;
    let stat = std::fs::symlink_metadata(source_path)
        .map_err(|error| io_error("look at a source", Some(archive_path), &error))?;
    if stat.is_file() {
        let (content, stat) = read_source(source_path, archive_path)?;
        return append_tar_file(tar, archive_path, &content, stat.mode(), stat.mtime());
    }
    if !stat.is_dir() {
        return Err(PluginSyncArchiveError::UnsupportedSource {
            path: shown(archive_path),
        });
    }
    tar.extend(create_tar_header(&TarHeader {
        entry_path: &format!("{archive_path}/"),
        mode: stat.mode(),
        mtime_seconds: stat.mtime(),
        size: 0,
        type_flag: b'5',
    })?);
    let refused = |error| io_error("list a source directory", Some(archive_path), &error);
    let mut names = Vec::new();
    for child in std::fs::read_dir(source_path).map_err(refused)? {
        let name = child.map_err(refused)?.file_name();
        names.push(
            name.into_string()
                .map_err(|_| PluginSyncArchiveError::SourceNameNotUtf8 {
                    path: shown(archive_path),
                })?,
        );
    }
    names.sort_unstable();
    names.sort_by(|left, right| locale_compare(left, right, CompareOptions::default()));
    for name in names {
        let child_path = normalize_archive_path(&format!("{archive_path}/{name}"))?;
        append_tar_entry(tar, &source_path.join(&name), &child_path, cancel)?;
    }
    Ok(())
}

/// The content of a source and what the open file says of itself.
fn read_source(
    source_path: &Path,
    archive_path: &str,
) -> Result<(Vec<u8>, std::fs::Metadata), PluginSyncArchiveError> {
    let refused = |error| io_error("read a source", Some(archive_path), &error);
    let mut file = open_source(source_path).map_err(refused)?;
    let stat = file.metadata().map_err(refused)?;
    if !stat.is_file() {
        return Err(PluginSyncArchiveError::UnsupportedSource {
            path: shown(archive_path),
        });
    }
    size_field(stat.len())?;
    let mut content = Vec::new();
    io::Read::read_to_end(&mut file, &mut content).map_err(refused)?;
    Ok((content, stat))
}

/// A size as a header holds it; one of 8 GiB or more is refused.
fn size_field(size: u64) -> Result<String, PluginSyncArchiveError> {
    tar_octal(i64::try_from(size).unwrap_or(i64::MAX), 12)
}

/// Opens a source for reading: a link is refused, and something that would make an open wait does
/// not.
fn open_source(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

fn append_tar_file(
    tar: &mut Vec<u8>,
    archive_path: &str,
    content: &[u8],
    mode: u32,
    mtime_seconds: i64,
) -> Result<(), PluginSyncArchiveError> {
    tar.extend(create_tar_header(&TarHeader {
        entry_path: archive_path,
        mode,
        mtime_seconds,
        size: content.len(),
        type_flag: b'0',
    })?);
    tar.extend_from_slice(content);
    tar.resize(tar.len().next_multiple_of(TAR_BLOCK_SIZE), 0);
    Ok(())
}

fn create_tar_header(options: &TarHeader) -> Result<[u8; TAR_BLOCK_SIZE], PluginSyncArchiveError> {
    let mut header = [0; TAR_BLOCK_SIZE];
    let (name, prefix) = split_tar_entry_path(options.entry_path)?;
    let mut write = |text: &str, at: usize| {
        header[at..at + text.len()].copy_from_slice(text.as_bytes());
    };
    write(name, 0);
    write(&tar_octal(i64::from(options.mode & 0o777), 8)?, 100);
    write(&tar_octal(0, 8)?, 108);
    write(&tar_octal(0, 8)?, 116);
    write(&size_field(options.size as u64)?, 124);
    write(&tar_octal(options.mtime_seconds, 12)?, 136);
    write("ustar", 257);
    write("00", 263);
    write(TAR_OWNER, 265);
    write(TAR_OWNER, 297);
    write(prefix, 345);
    header[156] = options.type_flag;
    let checksum = tar_checksum(&header);
    header[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
    Ok(header)
}

/// The sum of a header's bytes, its own field counted as eight blanks.
fn tar_checksum(header: &[u8]) -> u32 {
    let sum = |bytes: &[u8]| bytes.iter().map(|byte| u32::from(*byte)).sum::<u32>();
    sum(&header[..148]) + 8 * u32::from(b' ') + sum(&header[156..])
}

/// The name (at most 100 bytes) and the prefix (at most 155) of a path. The name of a directory can
/// be empty: its prefix is then the whole path.
fn split_tar_entry_path(entry_path: &str) -> Result<(&str, &str), PluginSyncArchiveError> {
    if entry_path.len() <= 100 {
        return Ok((entry_path, ""));
    }
    entry_path
        .rmatch_indices('/')
        .map(|(at, _)| (&entry_path[at + 1..], &entry_path[..at]))
        .find(|(name, prefix)| name.len() <= 100 && prefix.len() <= 155)
        .ok_or_else(|| PluginSyncArchiveError::PathTooLong {
            path: shown(entry_path),
        })
}

/// A number as a field of `length` bytes holds it, the last of which stays zero. A time before 1970
/// has its minus sign behind the zeros, as in the original (row `time -1`).
fn tar_octal(value: i64, length: usize) -> Result<String, PluginSyncArchiveError> {
    let sign = if value < 0 { "-" } else { "" };
    let encoded = format!("{sign}{:o}", value.unsigned_abs());
    if encoded.len() >= length {
        return Err(PluginSyncArchiveError::HeaderValueTooLong { value: encoded });
    }
    Ok(format!("{encoded:0>width$}", width = length - 1))
}

/// The checked form of a path in the archive. A NUL would cut it in the header.
fn normalize_archive_path(path: &str) -> Result<String, PluginSyncArchiveError> {
    if path.contains('\0') {
        return Err(PluginSyncArchiveError::UnsafePath { path: shown(path) });
    }
    Ok(plugin_sync_path::normalize_plugin_sync_relative_path(
        path, None,
    )?)
}

/// Unpacks an archive into `target_dir`, which must not exist; its parents are made.
///
/// A failure or a cancellation leaves what was unpacked so far: THE CALLER REMOVES THE DIRECTORY.
pub fn extract_plugin_sync_archive(
    archive: &[u8],
    target_dir: &Path,
    options: &PluginSyncArchiveExtractOptions,
    cancel: &CancelToken,
) -> Result<(), PluginSyncArchiveError> {
    stop_if_cancelled(cancel)?;
    let target_root = make_target(target_dir)
        .map_err(|error| io_error("make the target directory", None, &error))?;
    let limit = options.max_extracted_bytes;
    let tar = codec::gunzip(archive, max_tar_bytes(limit)).map_err(|error| match error {
        codec::GunzipError::TooLarge { max_output } => {
            PluginSyncArchiveError::UnpackedTooLarge { max_output }
        }
        damage => PluginSyncArchiveError::Damaged(damage),
    })?;
    let mut offset = 0;
    let mut extracted = 0;
    while let Some(header) = tar.get(offset..offset + TAR_BLOCK_SIZE) {
        stop_if_cancelled(cancel)?;
        offset += TAR_BLOCK_SIZE;
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        if parse_octal(&read_tar_string(header, 148, 8)) != Some(i64::from(tar_checksum(header))) {
            return Err(PluginSyncArchiveError::InvalidChecksum);
        }
        let size = read_tar_size(header)?;
        let data = usize::try_from(size)
            .ok()
            .and_then(|size| tar.get(offset..)?.get(..size))
            .ok_or(PluginSyncArchiveError::Truncated)?;
        offset += data.len().next_multiple_of(TAR_BLOCK_SIZE);

        let archive_path = normalize_archive_path(&read_tar_entry_path(header))?;
        let target_path = plugin_sync_path::resolve_plugin_sync_path_within(
            "/",
            &target_root,
            &archive_path,
            None,
        )?;
        let refused = |step| {
            let path = archive_path.as_str();
            move |error: io::Error| io_error(step, Some(path), &error)
        };
        match header[156] {
            b'5' => make_directories(Path::new(&target_root), &archive_path)
                .map_err(refused("make a directory"))?,
            b'0' | 0 => {
                extracted += size;
                if let Some(limit) = limit.filter(|limit| extracted > *limit) {
                    return Err(PluginSyncArchiveError::ExceedsLimit { extracted, limit });
                }
                if let Some((parent, _)) = archive_path.rsplit_once('/') {
                    make_directories(Path::new(&target_root), parent)
                        .map_err(refused("make a directory"))?;
                }
                write_file(Path::new(&target_path), data, read_tar_mode(header))
                    .map_err(refused("write a file"))?;
            }
            _ => {
                return Err(PluginSyncArchiveError::UnsupportedEntryType {
                    type_flag: shown(&read_tar_string(header, 156, 1)),
                });
            }
        }
    }
    Ok(())
}

/// The most bytes that an archive may unpack to: the original's sum, and 50 MiB where the caller
/// sets no limit.
fn max_tar_bytes(max_extracted_bytes: Option<u64>) -> usize {
    match max_extracted_bytes {
        Some(limit) => usize::try_from(limit)
            .unwrap_or(usize::MAX)
            .saturating_add(TAR_END_BLOCK_BYTES + TAR_BLOCK_SIZE * 512),
        None => 50 * 1024 * 1024,
    }
}

/// Makes the target, which must not exist, and its parents. The answer is its absolute path.
fn make_target(target_dir: &Path) -> io::Result<String> {
    let absolute = std::path::absolute(target_dir)?;
    let text = absolute.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let root = zc_libs::posix_path::resolve("/", &[text]);
    if let Some(parent) = Path::new(&root).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(&root)?;
    Ok(root)
}

/// Makes each directory of `relative` below `root`. What stands there already must be a directory
/// and no link to one.
fn make_directories(root: &Path, relative: &str) -> io::Result<()> {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        path.push(part);
        if let Err(error) = std::fs::create_dir(&path) {
            let stands = error.kind() == io::ErrorKind::AlreadyExists
                && std::fs::symlink_metadata(&path)?.is_dir();
            if !stands {
                return Err(error);
            }
        }
    }
    Ok(())
}

/// Writes a file and gives it exactly `mode`, whatever the process's umask is. A file that stands
/// is overwritten, a link is refused.
fn write_file(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    io::Write::write_all(&mut file, data)?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))
}

fn read_tar_entry_path(header: &[u8]) -> String {
    let name = read_tar_string(header, 0, 100);
    let prefix = read_tar_string(header, 345, 155);
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

/// A field up to its first NUL.
fn read_tar_string(header: &[u8], offset: usize, length: usize) -> String {
    let field = &header[offset..offset + length];
    let end = field.iter().position(|byte| *byte == 0).unwrap_or(length);
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// `text` without the blanks of ASCII around it, where nothing but octal digits is left; an empty
/// one is 0. A field of a header has at most 12 digits.
fn parse_octal(text: &str) -> Option<i64> {
    let digits = trim_blanks(text);
    if digits.is_empty() {
        return Some(0);
    }
    if !digits.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
        return None;
    }
    i64::from_str_radix(digits, 8).ok()
}

fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|sign| matches!(sign, '\t'..='\r' | ' '))
}

fn read_tar_size(header: &[u8]) -> Result<u64, PluginSyncArchiveError> {
    parse_octal(&read_tar_string(header, 124, 12))
        .and_then(|size| u64::try_from(size).ok())
        .ok_or(PluginSyncArchiveError::InvalidSize)
}

/// The mode of a file, read as loosely as `parseInt(text, 8)` does: the digits at the head count,
/// and what is no number or not above zero is 0644.
fn read_tar_mode(header: &[u8]) -> u32 {
    let field = read_tar_string(header, 100, 8);
    let text = trim_blanks(&field);
    let digits = text.strip_prefix('+').unwrap_or(text);
    let end = digits
        .find(|sign| !matches!(sign, '0'..='7'))
        .unwrap_or(digits.len());
    match u32::from_str_radix(&digits[..end], 8) {
        Ok(mode) if mode > 0 => mode & 0o777,
        _ => 0o644,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::{Duration, SystemTime};

    use serde_json::Value;

    use super::*;

    #[test]
    fn the_bound_of_an_unpacking_follows_from_the_limit() {
        assert_eq!(max_tar_bytes(Some(3)), 3 + 1024 + 262_144);
        assert_eq!(max_tar_bytes(Some(u64::MAX)), usize::MAX);
        assert_eq!(max_tar_bytes(None), 52_428_800);
    }

    /// The file has no block on the disk. 8 TiB and not 8 GiB: a body that reads before it judges
    /// fails here at its reservation of memory and reads nothing either.
    #[test]
    fn the_size_of_a_source_is_judged_before_it_is_read() {
        let scratch = Scratch::new("size");
        let path = scratch.0.join("sparse");
        let file = fs::File::create(&path).expect("made");
        file.set_len(1 << 43).expect("a sparse file");
        let refused = matches!(
            read_source(&path, "p"),
            Err(PluginSyncArchiveError::HeaderValueTooLong { value }) if value == "200000000000000"
        );
        assert!(refused, "a source of 8 TiB is refused by its size");
    }

    #[test]
    fn a_source_is_not_opened_through_a_link() {
        let scratch = Scratch::new("open");
        let (file, link) = (scratch.0.join("file"), scratch.0.join("link"));
        fs::write(&file, "x").expect("written");
        symlink(&file, &link).expect("linked");
        assert!(open_source(&file).is_ok());
        assert!(open_source(&link).is_err());
    }

    #[test]
    fn a_source_that_is_open_must_be_a_file() {
        let scratch = Scratch::new("read");
        assert!(matches!(
            read_source(&scratch.0, "p"),
            Err(PluginSyncArchiveError::UnsupportedSource { path }) if path == "p"
        ));
    }

    #[test]
    fn a_file_is_not_written_through_a_link() {
        let scratch = Scratch::new("write");
        let (file, link) = (scratch.0.join("file"), scratch.0.join("link"));
        fs::write(&file, "before").expect("written");
        symlink(&file, &link).expect("linked");
        assert!(write_file(&link, b"after", 0o600).is_err());
        assert_eq!(fs::read(&file).expect("read"), b"before");
    }

    #[test]
    fn a_directory_is_not_made_through_a_link() {
        let scratch = Scratch::new("directory");
        let (outside, root) = (scratch.0.join("outside"), scratch.0.join("root"));
        fs::create_dir(&outside).expect("made");
        fs::create_dir(&root).expect("made");
        symlink(&outside, root.join("link")).expect("linked");
        assert!(make_directories(&root, "link/below").is_err());
        assert_eq!(fs::read_dir(&outside).expect("listed").count(), 0);
    }

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/plugin_sync_archive_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }

    fn hex(value: &Value) -> Vec<u8> {
        codec::hex_decode(text(value)).expect("hex")
    }

    fn assert_none(wrong: &[String]) {
        assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
    }

    /// A directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("plugin-archive-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        /// Whether a text of the error names this directory.
        fn is_named_by(&self, error: &PluginSyncArchiveError) -> bool {
            format!("{error}{error:?}").contains(self.0.to_str().expect("a text"))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What lies below a directory: a file with its mode and content, a directory without.
    type Tree = BTreeMap<String, Option<(u32, Vec<u8>)>>;

    fn tree_at(root: &Path) -> Tree {
        let mut tree = Tree::new();
        let mut open = vec![root.to_path_buf()];
        while let Some(path) = open.pop() {
            let Ok(stat) = fs::symlink_metadata(&path) else {
                continue;
            };
            let below = path.strip_prefix(root).expect("below the root");
            let key = below.to_str().expect("a text").to_string();
            if stat.is_dir() {
                let children = fs::read_dir(&path).expect("listed");
                open.extend(children.map(|child| child.expect("a child").path()));
                tree.insert(key, None);
            } else {
                assert!(stat.is_file(), "only files and directories are made");
                let mode = stat.permissions().mode() & 0o7777;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("readable");
                tree.insert(key, Some((mode, fs::read(&path).expect("read"))));
            }
        }
        tree
    }

    /// The tree of a row, which stands below `/target`.
    fn tree_of(row: &Value) -> Tree {
        list(&row["tree"])
            .iter()
            .map(|node| {
                let path = text(&node["path"]).strip_prefix("/target").expect("below");
                let file = (node["type"] == "file").then(|| {
                    let mode = node["mode"].as_u64().expect("a mode") as u32;
                    (mode, hex(&node["content"]))
                });
                (path.trim_start_matches('/').to_string(), file)
            })
            .collect()
    }

    fn tar_of(row: &Value) -> Vec<u8> {
        let length = row["tar"]["length"].as_u64().expect("a length");
        let mut tar = vec![0; length as usize];
        for (index, block) in list(&row["tar"]["blocks"]).iter().enumerate() {
            let bytes = hex(block);
            tar[index * 512..][..bytes.len()].copy_from_slice(&bytes);
        }
        tar
    }

    fn packed(row: &Value) -> Vec<u8> {
        match row.get("gzip") {
            Some(gzip) => hex(gzip),
            None => codec::gzip(&tar_of(row)),
        }
    }

    /// The original's archive with the port's user and group in every header.
    fn with_own_owner(mut tar: Vec<u8>) -> Vec<u8> {
        let mut at = 0;
        while at + 512 <= tar.len() && tar[at..at + 512].iter().any(|byte| *byte != 0) {
            let header = &mut tar[at..at + 512];
            header[265..273].copy_from_slice(b"polybius");
            header[297..305].copy_from_slice(b"polybius");
            header[148..156].fill(b' ');
            let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            let size = std::str::from_utf8(&header[124..135]).expect("digits");
            let size = usize::from_str_radix(size, 8).expect("a size");
            at += 512 + size.div_ceil(512) * 512;
        }
        tar
    }

    /// Puts the nodes of a row on the disk.
    fn plant(root: &Path, nodes: &[Value]) {
        let at = |node: &Value| root.join(&text(&node["path"])[1..]);
        for node in nodes {
            let path = at(node);
            fs::create_dir_all(path.parent().expect("a parent")).expect("made");
            match text(&node["type"]) {
                "directory" => fs::create_dir_all(&path).expect("made"),
                "file" => fs::write(&path, hex(&node["content"])).expect("written"),
                "link" => {
                    fs::write(root.join("pointed"), "p").expect("written");
                    symlink(root.join("pointed"), &path).expect("linked");
                }
                // `entries_of` names a device in the place of the socket.
                "socket" => {}
                other => panic!("a node of the type {other}"),
            }
        }
        for node in nodes.iter().rev() {
            if !matches!(text(&node["type"]), "directory" | "file") {
                continue;
            }
            let path = at(node);
            let mode = node["mode"].as_u64().expect("a mode") as u32;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set");
            let ms = node["mtimeMs"].as_f64().unwrap_or(1_600_000_000_000.0);
            let time = SystemTime::UNIX_EPOCH + Duration::from_nanos((ms * 1e6) as u64);
            let times = fs::FileTimes::new().set_modified(time);
            let open = fs::File::open(&path).expect("opened");
            open.set_times(times).expect("set");
        }
    }

    fn entries_of(row: &Value, root: &Path) -> Vec<PluginSyncArchiveEntry> {
        let socket = list(&row["nodes"])
            .iter()
            .any(|node| node["type"] == "socket");
        list(&row["entries"])
            .iter()
            .map(|entry| {
                let archive_path = text(&entry["archivePath"]).to_string();
                match entry.get("sourcePath") {
                    Some(_) if socket => PluginSyncArchiveEntry::Source {
                        source_path: PathBuf::from("/dev/null"),
                        archive_path,
                    },
                    Some(source) => PluginSyncArchiveEntry::Source {
                        source_path: root.join(&text(source)[1..]),
                        archive_path,
                    },
                    None => PluginSyncArchiveEntry::Content {
                        content: text(&entry["content"]).as_bytes().to_vec(),
                        archive_path,
                        mode: entry["mode"].as_u64().map(|mode| mode as u32),
                        mtime_ms: entry["mtimeMs"].as_f64().map(|ms| ms.floor() as i64),
                    },
                }
            })
            .collect()
    }

    fn metadata_of(row: &Value) -> PluginSyncArchiveMetadata {
        let member = |value: &Value, name: &str| text(&value[name]).to_string();
        let metadata = &row["metadata"];
        PluginSyncArchiveMetadata {
            plugins: list(&metadata["plugins"])
                .iter()
                .map(|plugin| PluginSyncArchivePlugin {
                    name: member(plugin, "name"),
                    plugin_id: member(plugin, "pluginId"),
                    directory_name: member(plugin, "directoryName"),
                    enabled: plugin["enabled"].as_bool(),
                })
                .collect(),
            marketplace_sources: metadata.get("marketplaceSources").map(|sources| {
                list(sources)
                    .iter()
                    .map(|source| PluginSyncArchiveMarketplaceSource {
                        marketplace_id: member(source, "marketplaceId"),
                        directory_name: member(source, "directoryName"),
                    })
                    .collect()
            }),
        }
    }

    fn create(row: &Value, root: &Path) -> Result<Vec<u8>, PluginSyncArchiveError> {
        let now_ms = rows("meta")[0]["now"].as_i64().expect("a time");
        let entries = entries_of(row, root);
        create_plugin_sync_archive(&entries, &metadata_of(row), now_ms, &CancelToken::new())
    }

    fn extract(row: &Value, target: &Path) -> Result<(), PluginSyncArchiveError> {
        let options = PluginSyncArchiveExtractOptions {
            max_extracted_bytes: row["limit"].as_u64(),
        };
        extract_plugin_sync_archive(&packed(row), target, &options, &CancelToken::new())
    }

    /// The port's text for an error of the original: a path escaped and cut, damage named as such.
    fn own_text(original: &str) -> String {
        const LIMIT: &str = "plugin sync archive exceeds limit: ";
        if let Some(rest) = original.strip_prefix(LIMIT) {
            return if let Some(rest) = rest.strip_prefix("Cannot create a Buffer") {
                let rest = rest.strip_prefix(" larger than").expect("a bound");
                format!("{LIMIT}the unpacked data is larger than{rest}")
            } else if rest.contains('/') {
                original.to_string()
            } else {
                format!("damaged plugin sync archive: {rest}")
            };
        }
        match original.split_once(": ") {
            Some((head, tail)) => {
                let tail: String = tail.escape_debug().take(256).collect();
                format!("{head}: {tail}")
            }
            None if original.starts_with("truncated") => original.to_string(),
            None => format!("damaged plugin sync archive: {original}"),
        }
    }

    /// What is wrong with an error, by its row.
    fn fault(row: &Value, error: &PluginSyncArchiveError, scratch: &Scratch) -> Option<String> {
        let name = text(&row["name"]);
        if scratch.is_named_by(error) {
            return Some(format!("{name}: names a place on the disk"));
        }
        let expected = match row["error"].as_str() {
            // The original names the place on the disk.
            Some("unsupported plugin archive source: /src/l") if name.contains("below") => {
                "unsupported plugin archive source: p/l".to_string()
            }
            Some(original) if original.starts_with("unsupported plugin archive source") => {
                "unsupported plugin archive source: p".to_string()
            }
            Some(original) => own_text(original),
            None => {
                let refused = matches!(error, PluginSyncArchiveError::Io { .. });
                return (!refused).then(|| format!("{name}: {error}"));
            }
        };
        (error.to_string() != expected).then(|| format!("{name}: {error}, not {expected}"))
    }

    #[test]
    fn an_archive_is_built_as_the_rows_say() {
        let scratch = Scratch::new("create");
        let rows = rows("create");
        assert_eq!(rows.len(), 41);
        let mut wrong = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let name = text(&row["name"]);
            let root = scratch.0.join(index.to_string());
            plant(&root, list(&row["nodes"]));
            let answer = create(row, &root);
            if name == "a path with NUL" {
                match answer {
                    Err(PluginSyncArchiveError::UnsafePath { path }) if path == "a\\0b" => {}
                    _ => wrong.push(format!("{name}: is not refused as unsafe")),
                }
                continue;
            }
            match answer {
                Ok(bytes) => {
                    let tar = codec::gunzip(&bytes, 1 << 20).expect("a gzip");
                    if tar != with_own_owner(tar_of(row)) {
                        wrong.push(format!("{name}: other bytes"));
                    }
                }
                Err(error) => wrong.push(format!("{name}: {error}")),
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_cannot_be_packed_is_refused_as_the_rows_say() {
        let scratch = Scratch::new("refused");
        let rows = rows("create-error");
        assert_eq!(rows.len(), 20);
        let mut wrong = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let root = scratch.0.join(index.to_string());
            plant(&root, list(&row["nodes"]));
            match create(row, &root) {
                Ok(_) => wrong.push(format!("{}: is packed", row["name"])),
                Err(error) => wrong.extend(fault(row, &error, &scratch)),
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_source_name_that_is_not_utf8_is_refused() {
        let scratch = Scratch::new("utf8");
        let source = scratch.0.join("src");
        fs::create_dir(&source).expect("made");
        fs::write(source.join(OsStr::from_bytes(b"a\xff")), "x").expect("written");
        let entries = [PluginSyncArchiveEntry::Source {
            source_path: source,
            archive_path: "p".to_string(),
        }];
        let metadata = PluginSyncArchiveMetadata {
            plugins: Vec::new(),
            marketplace_sources: None,
        };
        let answer = create_plugin_sync_archive(&entries, &metadata, 0, &CancelToken::new());
        assert!(matches!(
            answer,
            Err(PluginSyncArchiveError::SourceNameNotUtf8 { path }) if path == "p"
        ));
    }

    #[test]
    fn an_archive_is_unpacked_as_the_rows_say() {
        let scratch = Scratch::new("extract");
        let rows = rows("extract");
        assert_eq!(rows.len(), 56);
        let mut wrong = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let target = scratch.0.join(index.to_string()).join("target");
            if let Err(error) = extract(row, &target) {
                wrong.push(format!("{}: {error}", row["name"]));
            } else if tree_at(&target) != tree_of(row) {
                wrong.push(format!("{}: another tree", row["name"]));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_cannot_be_unpacked_is_refused_as_the_rows_say() {
        let scratch = Scratch::new("damaged");
        let rows = rows("extract-error");
        assert_eq!(rows.len(), 50);
        let mut wrong = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let parent = scratch.0.join(index.to_string());
            let target = parent.join("target");
            match extract(row, &target) {
                Ok(()) => wrong.push(format!("{}: is unpacked", row["name"])),
                Err(error) => wrong.extend(fault(row, &error, &scratch)),
            }
            if tree_at(&target) != tree_of(row) {
                wrong.push(format!("{}: leaves another tree", row["name"]));
            }
            let beside = fs::read_dir(&parent).map_or(0, Iterator::count);
            if beside != 1 {
                wrong.push(format!("{}: {beside} things beside", row["name"]));
            }
        }
        let outside = fs::read_dir(&scratch.0).expect("listed").count();
        assert_none(&wrong);
        assert_eq!(outside, rows.len(), "nothing outside the targets");
    }

    #[test]
    fn what_the_original_wrongly_accepts_is_refused() {
        let scratch = Scratch::new("difference");
        let rows = rows("difference");
        assert_eq!(rows.len(), 11);
        let mut wrong = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let target = scratch.0.join(index.to_string()).join("target");
            let nodes = list(&row["nodes"]);
            plant(target.parent().expect("a parent"), nodes);
            let before = tree_at(&target);
            let as_ruled = match (text(&row["why"]), extract(row, &target)) {
                ("target", Err(PluginSyncArchiveError::Io { kind, .. })) => {
                    kind == io::ErrorKind::AlreadyExists && before.len() == 3
                }
                ("checksum", Err(PluginSyncArchiveError::InvalidChecksum))
                | ("size", Err(PluginSyncArchiveError::InvalidSize)) => true,
                _ => false,
            };
            if !as_ruled {
                wrong.push(format!("{}: another answer", row["name"]));
            }
            let mut after = tree_at(&target);
            if nodes.is_empty() {
                // The new target itself.
                after.remove("");
            } else {
                // `tree_at` made the files readable when it looked the first time.
                for (path, file) in &before {
                    let content = |file: &Option<(u32, Vec<u8>)>| {
                        file.as_ref().map(|(_, content)| content.clone())
                    };
                    if after.remove(path).as_ref().map(content) != Some(content(file)) {
                        wrong.push(format!("{}: a file changed", row["name"]));
                    }
                }
            }
            if !after.is_empty() {
                wrong.push(format!("{}: something was made", row["name"]));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_was_packed_is_unpacked_again() {
        let scratch = Scratch::new("round");
        let source = scratch.0.join("src");
        fs::create_dir_all(source.join("bin/deep")).expect("made");
        fs::create_dir(source.join("empty")).expect("made");
        for (path, content, mode) in [
            ("bin/run", vec![b'r'; 1000], 0o755),
            ("bin/deep/data", (0..=255).collect(), 0o600),
            ("README.md", Vec::new(), 0o644),
        ] {
            fs::write(source.join(path), content).expect("written");
            fs::set_permissions(source.join(path), fs::Permissions::from_mode(mode)).expect("set");
        }
        let entries = [PluginSyncArchiveEntry::Source {
            source_path: source.clone(),
            archive_path: "one".to_string(),
        }];
        let metadata = PluginSyncArchiveMetadata {
            plugins: Vec::new(),
            marketplace_sources: None,
        };
        let never = CancelToken::new();
        let archive = create_plugin_sync_archive(&entries, &metadata, 0, &never).expect("packed");
        let target = scratch.0.join("target");
        let options = PluginSyncArchiveExtractOptions::default();
        extract_plugin_sync_archive(&archive, &target, &options, &never).expect("unpacked");
        assert!(tree_at(&target.join("one")) == tree_at(&source));
        let metadata = fs::read_to_string(target.join(PLUGIN_SYNC_METADATA_ARCHIVE_PATH));
        assert_eq!(metadata.expect("the metadata"), "{\n  \"plugins\": []\n}\n");
    }

    #[test]
    fn a_fired_token_stops_both_and_nothing_is_made() {
        let scratch = Scratch::new("cancel");
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let metadata = PluginSyncArchiveMetadata {
            plugins: Vec::new(),
            marketplace_sources: None,
        };
        let created = create_plugin_sync_archive(&[], &metadata, 0, &fired);
        assert!(matches!(created, Err(PluginSyncArchiveError::Cancelled(_))));
        let target = scratch.0.join("target");
        let options = PluginSyncArchiveExtractOptions::default();
        let archive = codec::gzip(&[0; 1024]);
        let extracted = extract_plugin_sync_archive(&archive, &target, &options, &fired);
        assert!(matches!(
            extracted,
            Err(PluginSyncArchiveError::Cancelled(_))
        ));
        assert!(!target.exists());
    }
}

//! IT WRITES FILES AND DIRECTORIES OF A USER AT PATHS THAT COME FROM OUTSIDE.
//!
//! Port of `packages/services/src/skill-sync/skillSyncArchive.ts` (338 lines): packs a user's skills
//! as tar in gzip in memory, and unpacks such an archive below a directory that the caller names.
//!
//! WHAT THE CALLER OF [`extract_skill_sync_archive`] MUST DO (the port of skillSyncService.ts): HAND
//! IN A PATH THAT DOES NOT STAND YET, BELOW A DIRECTORY OF ITS OWN, AND REMOVE IT AFTER A FAILURE OR
//! A CANCELLATION, which leave behind what was unpacked so far. The token is asked before every
//! entry. A link among the parents of the target is followed: they are the caller's own.
//! THE BOUND OF AN UNPACKING FOLLOWS THE CALLER'S LIMIT, SO A CALLER THAT HANDS IN A HUGE LIMIT HAS
//! NO BOUND: the whole unpacked tar lies in memory before the first file is written.
//!
//! WHERE THIS FILE TOUCHES THE DISK, all of it:
//! - A PATH IS JOINED in `make_directories`, one part at a time, and in
//!   `resolve_skill_sync_path_within`, both behind `normalize_skill_sync_relative_path`:
//!   [`extract_skill_sync_archive`] calls the two checks for every entry, a directory too, before
//!   anything else is done with its path. And in `append_tar_entry`, a name that the directory
//!   itself listed.
//! - A SOURCE IS OPENED in `open_source`, behind an lstat, without following a link and without
//!   blocking; `read_source` asks the open file once more whether it is a regular one.
//! - A FILE IS OPENED FOR WRITING, AND ITS BYTES ARE WRITTEN, in `write_file`, without following a
//!   link. The sum of the sizes is judged against the limit before that call.
//! - A DIRECTORY IS MADE in `make_directories`, and the target with its parents in `make_target`.
//!   The target is made by one call that fails where anything stands, a link too.
//!
//! ITS TWIN IS plugin_sync/plugin_sync_archive.rs. The original has these functions twice, so does
//! the port. A CHANGE OF ONE OF THESE GUARDS IS CARRIED TO THE OTHER FILE: no link is followed, a
//! source is a regular file and its size is judged before it is read, an unpacking has a bound, a
//! header's checksum is judged, a size is plain octal digits, a path is checked before any join, a
//! target that stands is refused. NOT the same there: the bound, the order of the checks, the
//! rights of a file, the end of a tar.
//!
//! No error holds an absolute path or content. A path inside the archive is shown by
//! `escape_debug`, cut at 256 characters. No Debug: [`SkillSyncArchiveEntry`] (a place in a user's
//! directories).
//!
//! RECORDED DEVIATIONS, the original's side in the rows:
//! - The headers' user and group are "polybius" (the original writes its own name; no reader looks
//!   at them).
//! - A target that stands is refused; the original unpacks into it (row `a target that stands`).
//! - A header whose checksum is wrong is refused; the original compares none (row `a header with a
//!   wrong checksum`).
//! - A size that is not plain octal digits is refused. The original reads `19` as 1 (5 rows).
//! - An unpacking has a bound: the caller's limit and 64 MiB for headers and padding, or 50 MiB in
//!   all without a limit; above it stands an error of its own kind. The original has none (2 rows).
//!   600 files of one byte at a limit of 600 are unpacked by both (row `many small files at the
//!   limit`).
//! - The whole gzip is unpacked before the first file is written, so a damaged one leaves the empty
//!   target alone. The original can leave files behind (1 file where the last byte is missing, none
//!   where the check sum or the length is wrong).
//! - A path with NUL is refused when an archive is built; the original writes it into the header
//!   (row `a path with NUL`).
//! - An unsupported source is named by its path in the archive, not by its place on the disk.
//! - A source of 8 GiB or more is refused by the length of the open file, before it is read; the
//!   original appears to write the last eleven digits of its size (read, not probed). A file that
//!   grows while it is read is judged once more when its header is made, by what was read.
//!
//! Further differences: a source's name that is not UTF-8 is refused (node decodes it with loss:
//! read, not probed); two names that `localeCompare` calls equal stand in the order of their bytes.
//! The order of names is `zc_libs::locale_compare`, whose header says for which ranges of characters
//! it is not proven.
//!
//! AS IN THE ORIGINAL: THE MODE OF AN ENTRY IS NOT APPLIED, SO A SCRIPT LOSES ITS EXECUTE BIT; the
//! rights are those of any new file of the process. The size, the path, the type, the limit and
//! the data of an entry are judged in this order. Only the sizes of files count toward the limit. A
//! later entry of one path overwrites the earlier. A tail that is shorter than a block is an error.
//! A link or any other non-file below a source refuses the whole archive. There is no bound on the
//! number of a source's files or on its depth (a path of more than 256 bytes ends the walk).
//!
//! NOT TESTED: a FIFO or a link that takes the place of a source between the question and the open;
//! a directory that becomes a link between the question and its listing would be followed.
//!
//! Proven by the 170 rows of lanes/t26/skill_sync_archive_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::path::{Path, PathBuf};
use std::{fmt, io};

use zc_libs::codec;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::skill_sync::{SkillSyncSizeLimitErrorData, SkillSyncSizeLimitPhase};

use super::skill_sync_errors::{SkillSyncSizeLimitError, create_skill_sync_size_limit_error};
use super::skill_sync_path;

/// One thing to pack: a file or a whole directory on the disk.
#[derive(Clone, PartialEq)]
pub struct SkillSyncArchiveEntry {
    /// Where it is.
    pub source_path: PathBuf,
    /// Its path in the archive.
    pub archive_path: String,
}

/// How to unpack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SkillSyncArchiveExtractOptions {
    /// The most bytes that all files together may have.
    pub max_extracted_bytes: Option<u64>,
}

/// Why an archive was not built or not unpacked. A `path` is one inside the archive, escaped and
/// cut.
#[derive(Debug)]
pub enum SkillSyncArchiveError {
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
    /// A file whose size a header cannot hold.
    SourceTooLarge {
        /// Its path in the archive.
        path: String,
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
    SizeLimit(SkillSyncSizeLimitError),
    /// The unpacked archive, its headers and padding included, is larger than its bound.
    UnpackedTooLarge {
        /// The bound in bytes.
        max_output: usize,
    },
    /// The archive ends inside a block or inside an entry.
    Truncated,
    /// The archive ends where the content of an entry should begin.
    TruncatedEntry,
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

impl fmt::Display for SkillSyncArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            Self::UnsafePath { path } => write!(f, "unsafe skill archive path: {path}"),
            Self::PathTooLong { path } => write!(f, "skill archive path is too long: {path}"),
            Self::SourceTooLarge { path } => {
                write!(f, "skill archive source is too large: {path}")
            }
            Self::UnsupportedSource { path } => {
                write!(f, "unsupported skill archive source: {path}")
            }
            Self::SourceNameNotUtf8 { path } => {
                write!(f, "a name in a skill archive source is not UTF-8: {path}")
            }
            Self::Damaged(reason) => write!(f, "damaged skill sync archive: {reason}"),
            Self::SizeLimit(error) => error.fmt(f),
            Self::UnpackedTooLarge { max_output } => write!(
                f,
                "skill sync archive is too large: unpacked it has more than {max_output} bytes"
            ),
            Self::Truncated => f.write_str("truncated skill sync archive"),
            Self::TruncatedEntry => f.write_str("truncated skill sync archive entry"),
            Self::InvalidChecksum => f.write_str("wrong checksum of a skill sync archive header"),
            Self::InvalidSize => f.write_str("invalid skill sync archive entry size"),
            Self::UnsupportedEntryType { type_flag } => {
                write!(f, "unsupported skill archive entry type: {type_flag}")
            }
            Self::Io {
                step,
                path: Some(path),
                kind,
            } => write!(f, "skill sync archive: cannot {step}: {path}: {kind}"),
            Self::Io {
                step,
                path: None,
                kind,
            } => write!(f, "skill sync archive: cannot {step}: {kind}"),
        }
    }
}

impl std::error::Error for SkillSyncArchiveError {}

/// A path inside the archive as an error shows it.
fn shown(path: &str) -> String {
    path.escape_debug().take(256).collect()
}

impl From<skill_sync_path::UnsafeSkillSyncPathError> for SkillSyncArchiveError {
    fn from(error: skill_sync_path::UnsafeSkillSyncPathError) -> Self {
        Self::UnsafePath {
            path: shown(&error.path),
        }
    }
}

/// What this file calls a path that could leave its directory.
const UNSAFE_PATH_LABEL: &str = "unsafe skill archive path";
/// The size of a block of a tar.
const TAR_BLOCK_SIZE: usize = 512;
/// The empty blocks at the end of a tar.
const TAR_END_BLOCK_BYTES: usize = TAR_BLOCK_SIZE * 2;
/// The user and the group in every header.
const TAR_OWNER: &str = "polybius";
/// The first size that the eleven octal digits of a header do not hold.
const TAR_SIZE_END: u64 = 1 << 33;

/// What a header says.
struct TarHeader<'a> {
    entry_path: &'a str,
    mode: u32,
    mtime_seconds: i64,
    size: u64,
    type_flag: u8,
}

/// Packs the entries in their order.
pub fn create_skill_sync_archive(
    entries: &[SkillSyncArchiveEntry],
    cancel: &CancelToken,
) -> Result<Vec<u8>, SkillSyncArchiveError> {
    stop_if_cancelled(cancel)?;
    let mut tar = Vec::new();
    for entry in entries {
        let archive_path = normalize_archive_path(&entry.archive_path)?;
        append_tar_entry(&mut tar, &entry.source_path, &archive_path, cancel)?;
    }
    tar.resize(tar.len() + TAR_END_BLOCK_BYTES, 0);
    Ok(codec::gzip(&tar))
}

fn stop_if_cancelled(cancel: &CancelToken) -> Result<(), SkillSyncArchiveError> {
    match cancel.reason() {
        Some(reason) => Err(SkillSyncArchiveError::Cancelled(reason)),
        None => Ok(()),
    }
}

fn io_error(step: &'static str, path: Option<&str>, error: &io::Error) -> SkillSyncArchiveError {
    SkillSyncArchiveError::Io {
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
) -> Result<(), SkillSyncArchiveError> {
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
        return Err(SkillSyncArchiveError::UnsupportedSource {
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
                .map_err(|_| SkillSyncArchiveError::SourceNameNotUtf8 {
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
) -> Result<(Vec<u8>, std::fs::Metadata), SkillSyncArchiveError> {
    let refused = |error| io_error("read a source", Some(archive_path), &error);
    let mut file = open_source(source_path).map_err(refused)?;
    let stat = file.metadata().map_err(refused)?;
    if !stat.is_file() {
        return Err(SkillSyncArchiveError::UnsupportedSource {
            path: shown(archive_path),
        });
    }
    judge_size(stat.len(), archive_path)?;
    let mut content = Vec::new();
    io::Read::read_to_end(&mut file, &mut content).map_err(refused)?;
    Ok((content, stat))
}

/// Refuses a size that a header cannot hold.
fn judge_size(size: u64, archive_path: &str) -> Result<(), SkillSyncArchiveError> {
    if size >= TAR_SIZE_END {
        return Err(SkillSyncArchiveError::SourceTooLarge {
            path: shown(archive_path),
        });
    }
    Ok(())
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
) -> Result<(), SkillSyncArchiveError> {
    tar.extend(create_tar_header(&TarHeader {
        entry_path: archive_path,
        mode,
        mtime_seconds,
        size: content.len() as u64,
        type_flag: b'0',
    })?);
    tar.extend_from_slice(content);
    tar.resize(tar.len().next_multiple_of(TAR_BLOCK_SIZE), 0);
    Ok(())
}

fn create_tar_header(options: &TarHeader) -> Result<[u8; TAR_BLOCK_SIZE], SkillSyncArchiveError> {
    judge_size(options.size, options.entry_path)?;
    let mut header = [0; TAR_BLOCK_SIZE];
    let (name, prefix) = split_tar_entry_path(options.entry_path)?;
    let mut write = |text: &str, at: usize| {
        header[at..at + text.len()].copy_from_slice(text.as_bytes());
    };
    write(name, 0);
    write(&tar_octal(i64::from(options.mode & 0o777), 7), 100);
    write(&tar_octal(0, 7), 108);
    write(&tar_octal(0, 7), 116);
    write(&tar_octal(options.size.cast_signed(), 11), 124);
    write(&tar_octal(options.mtime_seconds, 11), 136);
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
fn split_tar_entry_path(entry_path: &str) -> Result<(&str, &str), SkillSyncArchiveError> {
    if entry_path.len() <= 100 {
        return Ok((entry_path, ""));
    }
    entry_path
        .rmatch_indices('/')
        .map(|(at, _)| (&entry_path[at + 1..], &entry_path[..at]))
        .find(|(name, prefix)| name.len() <= 100 && prefix.len() <= 155)
        .ok_or_else(|| SkillSyncArchiveError::PathTooLong {
            path: shown(entry_path),
        })
}

/// A number in exactly `digits` octal digits. As in the original a time before 1970 has its minus
/// sign behind the zeros (row `time -1`), and of a time that needs more digits the last ones stay
/// (row `time 8589934592000`).
fn tar_octal(value: i64, digits: usize) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let encoded = format!("{sign}{:o}", value.unsigned_abs());
    let padded = format!("{encoded:0>digits$}");
    padded[padded.len() - digits..].to_owned()
}

/// The checked form of a path in the archive. A NUL would cut it in the header.
fn normalize_archive_path(path: &str) -> Result<String, SkillSyncArchiveError> {
    if path.contains('\0') {
        return Err(SkillSyncArchiveError::UnsafePath { path: shown(path) });
    }
    Ok(skill_sync_path::normalize_skill_sync_relative_path(
        path,
        Some(UNSAFE_PATH_LABEL),
    )?)
}

/// Unpacks an archive into `target_dir`, which must not exist; its parents are made.
///
/// A failure or a cancellation leaves what was unpacked so far: THE CALLER REMOVES THE DIRECTORY.
pub fn extract_skill_sync_archive(
    archive: &[u8],
    target_dir: &Path,
    options: &SkillSyncArchiveExtractOptions,
    cancel: &CancelToken,
) -> Result<(), SkillSyncArchiveError> {
    stop_if_cancelled(cancel)?;
    let target_root = make_target(target_dir)
        .map_err(|error| io_error("make the target directory", None, &error))?;
    let limit = options.max_extracted_bytes;
    let tar = codec::gunzip(archive, max_tar_bytes(limit)).map_err(|error| match error {
        codec::GunzipError::TooLarge { max_output } => {
            SkillSyncArchiveError::UnpackedTooLarge { max_output }
        }
        damage => SkillSyncArchiveError::Damaged(damage),
    })?;
    let mut rest = tar.as_slice();
    let mut extracted = 0;
    while !rest.is_empty() {
        stop_if_cancelled(cancel)?;
        let header = take(&mut rest, TAR_BLOCK_SIZE as u64)?;
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        if parse_octal(&read_tar_string(header, 148, 8)) != Some(u64::from(tar_checksum(header))) {
            return Err(SkillSyncArchiveError::InvalidChecksum);
        }
        let size = parse_octal(&read_tar_string(header, 124, 12))
            .ok_or(SkillSyncArchiveError::InvalidSize)?;
        let archive_path = normalize_archive_path(&read_tar_entry_path(header))?;
        let target_path = skill_sync_path::resolve_skill_sync_path_within(
            "/",
            &target_root,
            &archive_path,
            Some(UNSAFE_PATH_LABEL),
        )?;
        let refused = |step| {
            let path = archive_path.as_str();
            move |error: io::Error| io_error(step, Some(path), &error)
        };
        match header[156] {
            b'5' => {
                take(&mut rest, size.next_multiple_of(TAR_BLOCK_SIZE as u64))?;
                make_directories(Path::new(&target_root), &archive_path)
                    .map_err(refused("make a directory"))?;
            }
            b'0' | 0 => {
                extracted += size;
                if let Some(max_bytes) = limit.filter(|limit| extracted > *limit) {
                    return Err(SkillSyncArchiveError::SizeLimit(
                        create_skill_sync_size_limit_error(SkillSyncSizeLimitErrorData {
                            actual_bytes: extracted,
                            max_bytes,
                            phase: SkillSyncSizeLimitPhase::ExtractedContent,
                        }),
                    ));
                }
                if size > 0 && rest.is_empty() {
                    return Err(SkillSyncArchiveError::TruncatedEntry);
                }
                let data = take(&mut rest, size)?;
                take(
                    &mut rest,
                    size.next_multiple_of(TAR_BLOCK_SIZE as u64) - size,
                )?;
                if let Some((parent, _)) = archive_path.rsplit_once('/') {
                    make_directories(Path::new(&target_root), parent)
                        .map_err(refused("make a directory"))?;
                }
                write_file(Path::new(&target_path), data).map_err(refused("write a file"))?;
            }
            _ => {
                return Err(SkillSyncArchiveError::UnsupportedEntryType {
                    type_flag: shown(&read_tar_string(header, 156, 1)),
                });
            }
        }
    }
    Ok(())
}

/// The next `count` bytes of the tar.
fn take<'a>(rest: &mut &'a [u8], count: u64) -> Result<&'a [u8], SkillSyncArchiveError> {
    let (taken, behind) = usize::try_from(count)
        .ok()
        .and_then(|count| rest.split_at_checked(count))
        .ok_or(SkillSyncArchiveError::Truncated)?;
    *rest = behind;
    Ok(taken)
}

/// What the headers and the padding of an archive may have above the caller's limit: 65,536 files
/// have at most 1,023 bytes of them each.
const TAR_OVERHEAD_BYTES: usize = 64 * 1024 * 1024;

/// The most bytes that an archive may unpack to; 50 MiB where the caller sets no limit.
fn max_tar_bytes(max_extracted_bytes: Option<u64>) -> usize {
    match max_extracted_bytes {
        Some(limit) => usize::try_from(limit)
            .unwrap_or(usize::MAX)
            .saturating_add(TAR_OVERHEAD_BYTES),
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

/// Writes a file with the rights that the process gives a new one. A file that stands is
/// overwritten and keeps its rights, a link is refused.
fn write_file(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    io::Write::write_all(&mut file, data)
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
fn parse_octal(text: &str) -> Option<u64> {
    let digits = text.trim_matches(|sign| matches!(sign, '\t'..='\r' | ' '));
    if digits.is_empty() {
        return Some(0);
    }
    if !digits.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
        return None;
    }
    u64::from_str_radix(digits, 8).ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::{Duration, SystemTime};

    use serde_json::Value;

    use super::*;

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/skill_sync_archive_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "the rows of the kind {kind}");
        rows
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
                .with_file_name(format!("skill-archive-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        /// Whether a text of the error names this directory.
        fn is_named_by(&self, error: &SkillSyncArchiveError) -> bool {
            format!("{error}{error:?}").contains(self.0.to_str().expect("a text"))
        }

        /// The mode that a file gets here from a program that names none.
        fn default_mode(&self) -> u32 {
            let path = self.0.join("made-with-the-default");
            fs::write(&path, "").expect("written");
            mode_of(&path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode_of(path: &Path) -> u32 {
        let stat = fs::symlink_metadata(path).expect("a file");
        stat.permissions().mode() & 0o7777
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
            let key = below.to_str().expect("a text").to_owned();
            if stat.is_dir() {
                let children = fs::read_dir(&path).expect("listed");
                open.extend(children.map(|child| child.expect("a child").path()));
                tree.insert(key, None);
            } else {
                assert!(stat.is_file(), "only files and directories are made");
                tree.insert(key, Some((mode_of(&path), fs::read(&path).expect("read"))));
            }
        }
        tree
    }

    /// The tree of a row, which stands below `/target`; a file without a mode has the default.
    fn tree_of(row: &Value, default_mode: u32) -> Tree {
        list(&row["tree"])
            .iter()
            .map(|node| {
                let path = text(&node["path"]).strip_prefix("/target").expect("below");
                let file = (node["type"] == "file").then(|| {
                    let mode = node["mode"]
                        .as_u64()
                        .map_or(default_mode, |mode| mode as u32);
                    (mode, hex(&node["content"]))
                });
                (path.trim_start_matches('/').to_owned(), file)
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
        const MIB: usize = 1 << 20;
        if let Some(gzip) = row.get("gzip") {
            return hex(gzip);
        }
        let length = row["tar"]["length"].as_u64().expect("a length") as usize;
        if length > MIB && list(&row["tar"]["blocks"]).is_empty() {
            // Members of 1 MiB each: packing the zeros in one piece takes seconds here.
            let mut members = codec::gzip(&vec![0; MIB]).repeat(length / MIB);
            members.extend(codec::gzip(&vec![0; length % MIB]));
            return members;
        }
        codec::gzip(&tar_of(row))
    }

    #[test]
    fn the_bound_of_an_unpacking_follows_from_the_limit() {
        assert_eq!(max_tar_bytes(Some(3)), 3 + 67_108_864);
        assert_eq!(max_tar_bytes(Some(u64::MAX)), usize::MAX);
        assert_eq!(max_tar_bytes(None), 52_428_800);
    }

    #[test]
    fn a_source_that_a_header_cannot_hold_is_refused() {
        let header = |size| {
            create_tar_header(&TarHeader {
                entry_path: "p",
                mode: 0o644,
                mtime_seconds: 0,
                size,
                type_flag: b'0',
            })
        };
        let largest = header((1 << 33) - 1).expect("a header");
        assert_eq!(&largest[124..136], b"77777777777\0");
        assert!(matches!(
            header(1 << 33),
            Err(SkillSyncArchiveError::SourceTooLarge { path }) if path == "p"
        ));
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
            Err(SkillSyncArchiveError::SourceTooLarge { path }) if path == "p"
        );
        assert!(refused, "a source of 8 TiB is refused by its size");
    }

    #[test]
    fn a_source_is_a_regular_file_and_no_link_to_one() {
        let scratch = Scratch::new("source");
        let (file, link) = (scratch.0.join("file"), scratch.0.join("link"));
        fs::write(&file, "x").expect("written");
        symlink(&file, &link).expect("linked");
        assert!(open_source(&file).is_ok());
        assert!(open_source(&link).is_err());
        assert!(matches!(
            read_source(&scratch.0, "p"),
            Err(SkillSyncArchiveError::UnsupportedSource { path }) if path == "p"
        ));
    }

    #[test]
    fn a_source_name_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;

        let scratch = Scratch::new("utf8");
        let name = std::ffi::OsStr::from_bytes(b"a\xff");
        fs::write(scratch.0.join(name), "x").expect("written");
        let entry = SkillSyncArchiveEntry {
            source_path: scratch.0.clone(),
            archive_path: "p".to_owned(),
        };
        assert!(matches!(
            create_skill_sync_archive(&[entry], &CancelToken::new()),
            Err(SkillSyncArchiveError::SourceNameNotUtf8 { path }) if path == "p"
        ));
    }

    #[test]
    fn nothing_is_written_through_a_link_below_the_target() {
        let scratch = Scratch::new("below");
        let (outside, root) = (scratch.0.join("outside"), scratch.0.join("root"));
        fs::create_dir(&outside).expect("made");
        fs::create_dir(&root).expect("made");
        fs::write(outside.join("file"), "before").expect("written");
        symlink(&outside, root.join("directory")).expect("linked");
        symlink(outside.join("file"), root.join("file")).expect("linked");
        assert!(make_directories(&root, "directory/below").is_err());
        assert!(write_file(&root.join("file"), b"after").is_err());
        let file = Some((mode_of(&outside.join("file")), b"before".to_vec()));
        let untouched = Tree::from([(String::new(), None), ("file".to_owned(), file)]);
        assert!(tree_at(&outside) == untouched);
    }

    #[test]
    fn a_link_in_the_place_of_the_target_is_not_followed() {
        let scratch = Scratch::new("place");
        let (outside, parent) = (scratch.0.join("outside"), scratch.0.join("parent"));
        fs::create_dir(&outside).expect("made");
        fs::create_dir(&parent).expect("made");
        symlink(&outside, parent.join("standing")).expect("linked");
        symlink(outside.join("none"), parent.join("dangling")).expect("linked");
        let row = &rows("extract", 43)[0];
        for name in ["standing", "dangling"] {
            let refused = matches!(
                extract(row, &parent.join(name)),
                Err(SkillSyncArchiveError::Io {
                    kind: io::ErrorKind::AlreadyExists,
                    ..
                })
            );
            assert!(refused, "the link {name}");
            let untouched = Tree::from([(String::new(), None)]);
            assert!(tree_at(&outside) == untouched, "behind the link {name}");
        }
    }

    #[test]
    fn a_fired_token_stops_both_and_nothing_is_made() {
        let scratch = Scratch::new("cancel");
        let fired = CancelToken::new();
        fired.cancel(CancelReason::User);
        let created = create_skill_sync_archive(&[], &fired);
        assert!(matches!(created, Err(SkillSyncArchiveError::Cancelled(_))));
        let target = scratch.0.join("target");
        let options = SkillSyncArchiveExtractOptions::default();
        let archive = codec::gzip(&[0; 1024]);
        let extracted = extract_skill_sync_archive(&archive, &target, &options, &fired);
        assert!(matches!(
            extracted,
            Err(SkillSyncArchiveError::Cancelled(_))
        ));
        assert!(!target.exists());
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
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        for node in nodes.iter().rev() {
            if !matches!(text(&node["type"]), "directory" | "file") {
                continue;
            }
            let path = at(node);
            let open = fs::File::open(&path).expect("opened");
            open.set_times(fs::FileTimes::new().set_modified(time))
                .expect("set");
            let mode = node["mode"].as_u64().expect("a mode") as u32;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set");
        }
    }

    fn entries_of(row: &Value, root: &Path) -> Vec<SkillSyncArchiveEntry> {
        let nodes = list(&row["nodes"]);
        let socket = nodes.iter().any(|node| node["type"] == "socket");
        list(&row["entries"])
            .iter()
            .map(|entry| SkillSyncArchiveEntry {
                source_path: if socket {
                    PathBuf::from("/dev/null")
                } else {
                    root.join(&text(&entry["sourcePath"])[1..])
                },
                archive_path: text(&entry["archivePath"]).to_owned(),
            })
            .collect()
    }

    fn create(row: &Value, root: &Path) -> Result<Vec<u8>, SkillSyncArchiveError> {
        fs::create_dir_all(root).expect("made");
        plant(root, list(&row["nodes"]));
        create_skill_sync_archive(&entries_of(row, root), &CancelToken::new())
    }

    fn extract(row: &Value, target: &Path) -> Result<(), SkillSyncArchiveError> {
        let options = SkillSyncArchiveExtractOptions {
            max_extracted_bytes: row["limit"].as_u64(),
        };
        extract_skill_sync_archive(&packed(row), target, &options, &CancelToken::new())
    }

    /// The original's text with the port's form of the path or the type at its end.
    fn own_text(original: &str) -> String {
        for prefix in [
            "unsafe skill archive path: ",
            "skill archive path is too long: ",
            "unsupported skill archive entry type: ",
        ] {
            if let Some(end) = original.strip_prefix(prefix) {
                return format!("{prefix}{}", shown(end));
            }
        }
        original.to_owned()
    }

    /// What is wrong with an error, against the original's in the row.
    fn fault(row: &Value, error: &SkillSyncArchiveError) -> Option<String> {
        let name = text(&row["name"]);
        let right = match (row["error"].as_str(), row["code"].as_str(), error) {
            (_, Some("ENOENT"), SkillSyncArchiveError::Io { kind, .. }) => {
                *kind == io::ErrorKind::NotFound
            }
            (_, Some("EEXIST"), SkillSyncArchiveError::Io { kind, .. }) => {
                *kind == io::ErrorKind::AlreadyExists
            }
            (_, Some("EISDIR"), SkillSyncArchiveError::Io { kind, .. }) => {
                *kind == io::ErrorKind::IsADirectory
            }
            (Some(original), None, SkillSyncArchiveError::SizeLimit(limit)) => {
                let data: SkillSyncSizeLimitErrorData =
                    serde_json::from_value(row["data"].clone()).expect("the data of a row");
                limit.data == data && error.to_string() == original
            }
            (Some(_), None, SkillSyncArchiveError::Damaged(_)) => row.get("gzip").is_some(),
            (Some(original), None, _) if original.starts_with("unsupported skill archive s") => {
                let below = if name == "a link below a directory" {
                    "/l"
                } else {
                    ""
                };
                error.to_string() == format!("unsupported skill archive source: p{below}")
            }
            (Some(original), None, _) => error.to_string() == own_text(original),
            _ => false,
        };
        (!right).then(|| format!("{name}: {error}"))
    }

    #[test]
    fn an_archive_is_built_as_the_rows_say() {
        let scratch = Scratch::new("create");
        let mut wrong = Vec::new();
        for (index, row) in rows("create", 35).iter().enumerate() {
            let name = text(&row["name"]);
            // No file system holds each of these times, and nobody reads a file of mode 0.
            let direct = name.starts_with("time ") || name == "mode 0";
            let tar = if direct {
                let node = &row["nodes"][0];
                let mode = node["mode"].as_u64().expect("a mode") as u32;
                let ms = node["mtimeMs"].as_f64().unwrap_or(1_600_000_000_000.0);
                let seconds = (ms / 1000.0).floor() as i64;
                let mut tar = Vec::new();
                append_tar_file(&mut tar, "a", &hex(&node["content"]), mode, seconds).map(|()| {
                    tar.resize(tar.len() + 1024, 0);
                    tar
                })
            } else {
                create(row, &scratch.0.join(index.to_string()))
                    .map(|archive| codec::gunzip(&archive, 1 << 26).expect("a gzip"))
            };
            match tar {
                Ok(tar) if tar == with_own_owner(tar_of(row)) => {}
                Ok(_) => wrong.push(format!("{name}: another archive")),
                Err(error) => wrong.push(format!("{name}: {error}")),
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_cannot_be_packed_is_refused_as_the_rows_say() {
        let scratch = Scratch::new("create-error");
        let mut wrong = Vec::new();
        for (index, row) in rows("create-error", 19).iter().enumerate() {
            match create(row, &scratch.0.join(index.to_string())) {
                Ok(_) => wrong.push(format!("{}: packed", row["name"])),
                Err(error) => {
                    wrong.extend(fault(row, &error));
                    if scratch.is_named_by(&error) {
                        wrong.push(format!("{}: names a place on the disk", row["name"]));
                    }
                }
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn an_archive_is_unpacked_as_the_rows_say() {
        let scratch = Scratch::new("extract");
        let default_mode = scratch.default_mode();
        let mut wrong = Vec::new();
        for (index, row) in rows("extract", 43).iter().enumerate() {
            let target = scratch.0.join(index.to_string());
            match extract(row, &target) {
                Ok(()) if tree_at(&target) == tree_of(row, default_mode) => {}
                Ok(()) => wrong.push(format!("{}: another tree", row["name"])),
                Err(error) => wrong.push(format!("{}: {error}", row["name"])),
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn what_cannot_be_unpacked_is_refused_as_the_rows_say() {
        let scratch = Scratch::new("extract-error");
        let default_mode = scratch.default_mode();
        let mut wrong = Vec::new();
        for (index, row) in rows("extract-error", 61).iter().enumerate() {
            let target = scratch.0.join(index.to_string());
            match extract(row, &target) {
                Ok(()) => wrong.push(format!("{}: unpacked", row["name"])),
                Err(error) => {
                    wrong.extend(fault(row, &error));
                    if scratch.is_named_by(&error) {
                        wrong.push(format!("{}: names a place on the disk", row["name"]));
                    }
                }
            }
            // A damaged gzip leaves nothing here but the empty target.
            let tree = match row.get("gzip") {
                Some(_) => Tree::from([(String::new(), None)]),
                None => tree_of(row, default_mode),
            };
            if tree_at(&target) != tree {
                wrong.push(format!("{}: another tree", row["name"]));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn many_small_files_at_the_limit_are_unpacked() {
        let scratch = Scratch::new("many");
        let row = &rows("many", 1)[0];
        let (source, target) = (scratch.0.join("source"), scratch.0.join("target"));
        fs::create_dir(&source).expect("made");
        let files = row["files"].as_u64().expect("a number");
        assert_eq!(row["written"], files);
        for index in 0..files {
            fs::write(source.join(format!("n{index}")), hex(&row["content"])).expect("written");
        }
        let entry = SkillSyncArchiveEntry {
            source_path: source.clone(),
            archive_path: "p".to_owned(),
        };
        let archive = create_skill_sync_archive(&[entry], &CancelToken::new()).expect("packed");
        let options = SkillSyncArchiveExtractOptions {
            max_extracted_bytes: row["limit"].as_u64(),
        };
        extract_skill_sync_archive(&archive, &target, &options, &CancelToken::new())
            .expect("unpacked");
        assert!(tree_at(&target.join("p")) == tree_at(&source));
    }

    /// The rows of the kind `difference` that no test plays, each with its reason.
    const NOT_PLAYED: [(&str, &str); 1] = [(
        "above the limit and 64 MiB",
        "it unpacks more than 64 MiB; `the_bound_of_an_unpacking_follows_from_the_limit` proves its \
         number, and the row above 50 MiB proves that the number is heeded",
    )];

    #[test]
    fn what_the_original_accepts_and_the_port_refuses() {
        let scratch = Scratch::new("difference");
        let nul = &rows("create-difference", 1)[0];
        let mut wrong = Vec::new();
        match create(nul, &scratch.0.join("nul")) {
            Err(SkillSyncArchiveError::UnsafePath { path }) if path == "a\\0b" => {}
            _ => wrong.push("a path with NUL".to_owned()),
        }
        let differences = rows("difference", 9);
        let played: Vec<&Value> = differences
            .iter()
            .filter(|row| NOT_PLAYED.iter().all(|(name, _)| row["name"] != *name))
            .collect();
        for (name, reason) in NOT_PLAYED {
            let again = played.iter().any(|row| row["name"] == name);
            assert!(
                !again,
                "{name} is played and stands in NOT_PLAYED: {reason}"
            );
        }
        assert_eq!(played.len() + NOT_PLAYED.len(), differences.len());
        for (index, row) in played.into_iter().enumerate() {
            let root = scratch.0.join(index.to_string());
            fs::create_dir(&root).expect("made");
            plant(&root, list(&row["nodes"]));
            let target = root.join("target");
            let before = tree_at(&target);
            let answer = extract(row, &target);
            let (right, tree) = match text(&row["why"]) {
                "target" => (
                    matches!(
                        answer,
                        Err(SkillSyncArchiveError::Io {
                            kind: io::ErrorKind::AlreadyExists,
                            ..
                        })
                    ),
                    before,
                ),
                why => (
                    match why {
                        "checksum" => {
                            matches!(answer, Err(SkillSyncArchiveError::InvalidChecksum))
                        }
                        "size" => matches!(answer, Err(SkillSyncArchiveError::InvalidSize)),
                        "bound" => {
                            matches!(answer, Err(SkillSyncArchiveError::UnpackedTooLarge { .. }))
                        }
                        other => panic!("a difference of the kind {other}"),
                    },
                    Tree::from([(String::new(), None)]),
                ),
            };
            if !right {
                wrong.push(format!("{}: not refused as it should be", row["name"]));
            }
            if tree_at(&target) != tree {
                wrong.push(format!("{}: another tree", row["name"]));
            }
        }
        assert_none(&wrong);
    }
}

//! ZIP archives: a reader after `yauzl` 3.x and a writer after `yazl` 3.x.
//!
//! The reader walks the central directory entry by entry like `yauzl` with
//! `lazyEntries: true`, with the same checks and the same error texts: end-of-central-directory
//! search with ZIP64 support, Info-ZIP Unicode path fields, CP437 and UTF-8 names, backslash
//! handling (`strictFileNames`), absolute and `..` names rejected, `validateEntrySizes` for stored
//! and deflated entries, strong encryption refused. Entry data is stored or deflated (method 8)
//! and inflated by `miniz_oxide`. Like `yauzl` it does not check CRC-32 unless asked
//! ([`ZipOptions::verify_crc32`]).
//!
//! The writer is `yazl`: UTF-8 names, Info-ZIP universal timestamp field in the central
//! directory, DOS time in the local time zone (or UTC), version made by Unix 6.3, data
//! descriptors for streamed entries, ZIP64 records on demand or when forced. For the same
//! stored entries it produces the same bytes (pinned against `yazl` in the tests); deflated
//! entries use `miniz_oxide`, so their compressed bytes differ from zlib's.
//!
//! On top of the reader, [`ZipArchive::extract_to_dir`] ports the extraction loop of
//! `apps/zcode-cli/packages/adapters/src/plugins/zip-source.ts` (entry, size and total limits,
//! zip-slip safe names, symlink and encryption refusal).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use miniz_oxide::deflate::core::{CompressorOxide, create_comp_flags_from_zip_params};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use zc_rt::{CancelReason, CancelToken, RtError};

use crate::codec::{Crc32, crc32};

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CENTRAL: u32 = 0x0201_4b50;
const SIG_EOCDR: u32 = 0x0605_4b50;
const SIG_ZIP64_EOCDR: u32 = 0x0606_4b50;
const SIG_ZIP64_LOCATOR: u32 = 0x0706_4b50;
const SIG_DATA_DESCRIPTOR: u32 = 0x0807_4b50;

/// A name of an extra field this module understands.
const EXTRA_ZIP64: u16 = 0x0001;
const EXTRA_NTFS: u16 = 0x000a;
const EXTRA_UNIX_TIME: u16 = 0x5455;
const EXTRA_UNICODE_PATH: u16 = 0x7075;

const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
const FLAG_STRONG_ENCRYPTION: u16 = 0x0040;
const FLAG_UTF8: u16 = 0x0800;

const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;

/// Everything that can go wrong. The text of [`ZipError::Invalid`], [`ZipError::Unsupported`] and
/// [`ZipError::InvalidInput`] is the message of the corresponding `yauzl` or `yazl` error; the
/// structured variants print the messages of the plugin zip extractor of ZCodium.
#[derive(Debug)]
pub enum ZipError {
    /// An operating-system error.
    Io(io::Error),
    /// A malformed archive.
    Invalid(String),
    /// A valid archive using something this reader does not do (compression method, encryption).
    Unsupported(String),
    /// A bad argument to the writer.
    InvalidInput(String),
    /// An entry name that is absolute, climbs out with `..`, or is otherwise unsafe to extract.
    UnsafePath(String),
    /// More entries than [`ExtractLimits::max_entries`].
    TooManyEntries {
        /// Entries seen so far.
        count: usize,
        /// The limit.
        max: usize,
    },
    /// A single entry larger than [`ExtractLimits::max_entry_bytes`].
    EntryTooLarge {
        /// The entry name.
        name: String,
    },
    /// More extracted bytes than [`ExtractLimits::max_total_bytes`].
    TotalTooLarge {
        /// Bytes extracted so far.
        bytes: u64,
        /// The limit.
        max: u64,
    },
    /// An encrypted entry.
    Encrypted(String),
    /// A symbolic link entry.
    Symlink(String),
    /// An entry that is neither a regular file nor a directory.
    UnsupportedEntryType(String),
    /// Two entries with the same name (when [`ExtractOptions::reject_duplicates`] is set).
    DuplicateEntry(String),
    /// The cancel token fired.
    Cancelled(CancelReason),
}

impl ZipError {
    /// True for `Cancelled`.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, ZipError::Cancelled(_))
    }

    fn invalid(text: impl Into<String>) -> ZipError {
        ZipError::Invalid(text.into())
    }
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZipError::Io(err) => write!(f, "{err}"),
            ZipError::Invalid(text)
            | ZipError::Unsupported(text)
            | ZipError::InvalidInput(text) => f.write_str(text),
            ZipError::UnsafePath(path) => write!(f, "Unsafe plugin zip path: {path}"),
            ZipError::TooManyEntries { count, max } => {
                write!(f, "Plugin zip has too many entries: {count}/{max}")
            }
            ZipError::EntryTooLarge { name } => {
                write!(f, "Plugin zip entry exceeds single file limit: {name}")
            }
            ZipError::TotalTooLarge { bytes, max } => {
                write!(
                    f,
                    "Plugin zip extracted content exceeds limit: {bytes}/{max}"
                )
            }
            ZipError::Encrypted(name) => {
                write!(f, "Encrypted plugin zip entries are not supported: {name}")
            }
            ZipError::Symlink(name) => {
                write!(f, "Plugin zip entry symlinks are not supported: {name}")
            }
            ZipError::UnsupportedEntryType(name) => {
                write!(f, "Unsupported plugin zip entry type: {name}")
            }
            ZipError::DuplicateEntry(name) => {
                write!(f, "Component archive contains duplicate entry: {name}")
            }
            ZipError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
        }
    }
}

impl std::error::Error for ZipError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ZipError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for ZipError {
    fn from(err: io::Error) -> Self {
        ZipError::Io(err)
    }
}

impl From<RtError> for ZipError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => ZipError::Cancelled(reason),
            RtError::Io(err) => ZipError::Io(err),
            RtError::Closed => ZipError::Io(io::Error::from(io::ErrorKind::BrokenPipe)),
            RtError::Other(text) => ZipError::Io(io::Error::other(text)),
        }
    }
}

impl From<ZipError> for io::Error {
    fn from(err: ZipError) -> Self {
        match err {
            ZipError::Io(err) => err,
            other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Little-endian field access, CP437, civil time
// ---------------------------------------------------------------------------------------------

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from(u32_at(bytes, offset)) | u64::from(u32_at(bytes, offset + 4)) << 32
}

/// The glyphs `yauzl` and `yazl` use for every byte of CP437 (including the control range).
const CP437: &str = "\u{0}\u{263a}\u{263b}\u{2665}\u{2666}\u{2663}\u{2660}\u{2022}\u{25d8}\u{25cb}\u{25d9}\u{2642}\u{2640}\u{266a}\u{266b}\u{263c}\u{25ba}\u{25c4}\u{2195}\u{203c}\u{b6}\u{a7}\u{25ac}\u{21a8}\u{2191}\u{2193}\u{2192}\u{2190}\u{221f}\u{2194}\u{25b2}\u{25bc} !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{2302}\u{c7}\u{fc}\u{e9}\u{e2}\u{e4}\u{e0}\u{e5}\u{e7}\u{ea}\u{eb}\u{e8}\u{ef}\u{ee}\u{ec}\u{c4}\u{c5}\u{c9}\u{e6}\u{c6}\u{f4}\u{f6}\u{f2}\u{fb}\u{f9}\u{ff}\u{d6}\u{dc}\u{a2}\u{a3}\u{a5}\u{20a7}\u{192}\u{e1}\u{ed}\u{f3}\u{fa}\u{f1}\u{d1}\u{aa}\u{ba}\u{bf}\u{2310}\u{ac}\u{bd}\u{bc}\u{a1}\u{ab}\u{bb}\u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{2561}\u{2562}\u{2556}\u{2555}\u{2563}\u{2551}\u{2557}\u{255d}\u{255c}\u{255b}\u{2510}\u{2514}\u{2534}\u{252c}\u{251c}\u{2500}\u{253c}\u{255e}\u{255f}\u{255a}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256c}\u{2567}\u{2568}\u{2564}\u{2565}\u{2559}\u{2558}\u{2552}\u{2553}\u{256b}\u{256a}\u{2518}\u{250c}\u{2588}\u{2584}\u{258c}\u{2590}\u{2580}\u{3b1}\u{df}\u{393}\u{3c0}\u{3a3}\u{3c3}\u{b5}\u{3c4}\u{3a6}\u{398}\u{3a9}\u{3b4}\u{221e}\u{3c6}\u{3b5}\u{2229}\u{2261}\u{b1}\u{2265}\u{2264}\u{2320}\u{2321}\u{f7}\u{2248}\u{b0}\u{2219}\u{b7}\u{221a}\u{207f}\u{b2}\u{25a0}\u{a0}";

fn decode_cp437(bytes: &[u8]) -> String {
    let table: Vec<char> = CP437.chars().collect();
    bytes.iter().map(|&byte| table[usize::from(byte)]).collect()
}

fn encode_cp437(text: &str) -> Result<Vec<u8>, ZipError> {
    if text.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return Ok(text.as_bytes().to_vec());
    }
    let table: Vec<char> = CP437.chars().collect();
    text.chars()
        .map(|ch| {
            table
                .iter()
                .position(|&candidate| candidate == ch)
                .map(|index| index as u8)
                .ok_or_else(|| {
                    ZipError::InvalidInput(format!("character not encodable in CP437: {ch:?}"))
                })
        })
        .collect()
}

/// Which clock the DOS date and time fields of an entry are read and written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZipTimezone {
    /// The process's local time zone (what `yauzl` and `yazl` use unless told otherwise).
    #[default]
    Local,
    /// UTC, independent of the machine.
    Utc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Civil {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn civil_from_unix(secs: i64, timezone: ZipTimezone) -> Civil {
    if timezone == ZipTimezone::Local
        && let Some(civil) = local_civil(secs)
    {
        return civil;
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    Civil {
        year,
        month,
        day,
        hour: rem / 3600,
        minute: rem % 3600 / 60,
        second: rem % 60,
    }
}

fn local_civil(secs: i64) -> Option<Civil> {
    let time = libc::time_t::try_from(secs).ok()?;
    // SAFETY: `tm` is a plain C struct whose all-zero value is valid; localtime_r only writes it.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers refer to live, properly aligned values for the whole call.
    let result = unsafe { libc::localtime_r(&time, &mut tm) };
    if result.is_null() {
        return None;
    }
    Some(Civil {
        year: i64::from(tm.tm_year) + 1900,
        month: (tm.tm_mon + 1) as u32,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
        second: tm.tm_sec.clamp(0, 59) as u32,
    })
}

fn unix_from_civil(civil: Civil, timezone: ZipTimezone) -> i64 {
    if timezone == ZipTimezone::Local
        && let Some(secs) = local_unix(civil)
    {
        return secs;
    }
    days_from_civil(civil.year, civil.month, civil.day) * 86_400
        + i64::from(civil.hour) * 3600
        + i64::from(civil.minute) * 60
        + i64::from(civil.second)
}

fn local_unix(civil: Civil) -> Option<i64> {
    // SAFETY: `tm` is a plain C struct whose all-zero value is valid; every field mktime reads is
    // set below (tm_isdst -1 asks it to decide).
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = i32::try_from(civil.year - 1900).ok()?;
    tm.tm_mon = civil.month as i32 - 1;
    tm.tm_mday = civil.day as i32;
    tm.tm_hour = civil.hour as i32;
    tm.tm_min = civil.minute as i32;
    tm.tm_sec = civil.second as i32;
    tm.tm_isdst = -1;
    // SAFETY: `tm` is a valid, initialised struct; mktime may normalise it in place.
    let secs = unsafe { libc::mktime(&mut tm) };
    (secs != -1).then_some(secs)
}

/// The DOS `(date, time)` words of an instant, clamped to 1980-01-01 .. 2107-12-31 23:59:58.
fn dos_date_time(secs: i64, timezone: ZipTimezone) -> (u16, u16) {
    let min = Civil {
        year: 1980,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
    let max = Civil {
        year: 2107,
        month: 12,
        day: 31,
        hour: 23,
        minute: 59,
        second: 58,
    };
    let civil = civil_from_unix(secs, timezone).clamp(min, max);
    let date = civil.day | (civil.month << 5) | (((civil.year - 1980) as u32) << 9);
    let time = (civil.second / 2) | (civil.minute << 5) | (civil.hour << 11);
    (date as u16, time as u16)
}

/// Seconds since the epoch of a DOS `(date, time)` pair read in `timezone`.
fn unix_from_dos(date: u16, time: u16, timezone: ZipTimezone) -> i64 {
    let civil = Civil {
        year: i64::from(date >> 9 & 0x7f) + 1980,
        month: u32::from(date >> 5 & 0xf),
        day: u32::from(date & 0x1f),
        hour: u32::from(time >> 11 & 0x1f),
        minute: u32::from(time >> 5 & 0x3f),
        second: u32::from(time & 0x1f) * 2,
    };
    unix_from_civil(civil, timezone)
}

// ---------------------------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------------------------

/// Reader options (the options of `yauzl.open`; `decodeStrings` is always on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipOptions {
    /// Check that stored entries have equal compressed and uncompressed sizes and that deflated
    /// entries inflate to exactly the declared size (`validateEntrySizes`, on by default).
    pub validate_entry_sizes: bool,
    /// Keep backslashes in names, which are then rejected; otherwise they become `/`
    /// (`strictFileNames`, off by default).
    pub strict_file_names: bool,
    /// Also verify the CRC-32 of every entry read (not done by `yauzl`).
    pub verify_crc32: bool,
}

impl Default for ZipOptions {
    fn default() -> Self {
        ZipOptions {
            validate_entry_sizes: true,
            strict_file_names: false,
            verify_crc32: false,
        }
    }
}

/// One extra field of a central directory record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraField {
    /// The header id.
    pub id: u16,
    /// The data bytes.
    pub data: Vec<u8>,
}

/// A central directory record (the `Entry` of `yauzl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    /// The decoded, validated name (with `/` separators; directories end in `/`).
    pub file_name: String,
    /// The name bytes as stored.
    pub file_name_raw: Vec<u8>,
    /// The entry comment.
    pub file_comment: String,
    /// Version made by.
    pub version_made_by: u16,
    /// Version needed to extract.
    pub version_needed_to_extract: u16,
    /// General purpose bit flag.
    pub general_purpose_bit_flag: u16,
    /// Compression method (0 stored, 8 deflate).
    pub compression_method: u16,
    /// DOS modification time.
    pub last_mod_file_time: u16,
    /// DOS modification date.
    pub last_mod_file_date: u16,
    /// Stored CRC-32 of the uncompressed data.
    pub crc32: u32,
    /// Compressed size.
    pub compressed_size: u64,
    /// Uncompressed size.
    pub uncompressed_size: u64,
    /// Internal file attributes.
    pub internal_file_attributes: u16,
    /// External file attributes (Unix mode in the high 16 bits for archives made on Unix).
    pub external_file_attributes: u32,
    /// Offset of the local header.
    pub relative_offset_of_local_header: u64,
    /// The parsed extra fields.
    pub extra_fields: Vec<ExtraField>,
}

impl ZipEntry {
    /// True when the name ends in `/`.
    pub fn is_directory(&self) -> bool {
        self.file_name.ends_with('/')
    }

    /// Bit 0 of the general purpose flag.
    pub fn is_encrypted(&self) -> bool {
        self.general_purpose_bit_flag & FLAG_ENCRYPTED != 0
    }

    /// Compression method 8.
    pub fn is_compressed(&self) -> bool {
        self.compression_method == METHOD_DEFLATED
    }

    /// Not encrypted and stored or deflated.
    pub fn can_decode_file_data(&self) -> bool {
        !self.is_encrypted()
            && (self.compression_method == METHOD_STORED
                || self.compression_method == METHOD_DEFLATED)
    }

    /// The Unix mode (file type and permission bits) kept in the high half of the external
    /// attributes, `0` when the archive did not come from Unix.
    pub fn unix_mode(&self) -> u32 {
        (self.external_file_attributes >> 16) & 0xffff
    }

    /// The file-type bits of [`ZipEntry::unix_mode`] (`0o120000` symlink, `0o100000` file,
    /// `0o040000` directory, `0` unknown).
    pub fn unix_file_type(&self) -> u32 {
        self.unix_mode() & 0o170_000
    }

    /// Modification time as seconds since the epoch: the Info-ZIP universal timestamp or the
    /// NTFS timestamp when present, otherwise the DOS fields read in `timezone`
    /// (`getLastModDate`).
    pub fn last_mod_unix_secs(&self, timezone: ZipTimezone) -> i64 {
        for field in &self.extra_fields {
            if field.id == EXTRA_UNIX_TIME && field.data.len() >= 5 && field.data[0] & 1 != 0 {
                let stamp = i32::from_le_bytes([
                    field.data[1],
                    field.data[2],
                    field.data[3],
                    field.data[4],
                ]);
                return i64::from(stamp);
            }
            if field.id == EXTRA_NTFS
                && field.data.len() == 32
                && u16_at(&field.data, 4) == 1
                && u16_at(&field.data, 6) == 24
            {
                let low = u64::from(u32_at(&field.data, 8));
                let high = i64::from(u32_at(&field.data, 12) as i32);
                let ticks = high as i128 * 4_294_967_296 + low as i128;
                return (ticks / 10_000_000 - 11_644_473_600) as i64;
            }
        }
        unix_from_dos(self.last_mod_file_date, self.last_mod_file_time, timezone)
    }
}

/// An open archive.
#[derive(Debug)]
pub struct ZipArchive<R> {
    reader: R,
    file_size: u64,
    cursor: u64,
    entry_count: u64,
    entries_read: u64,
    comment: String,
    options: ZipOptions,
    failed: bool,
}

impl ZipArchive<Cursor<Vec<u8>>> {
    /// Opens an archive held in memory (`yauzl.fromBuffer`).
    pub fn from_bytes(bytes: Vec<u8>, options: &ZipOptions) -> Result<Self, ZipError> {
        ZipArchive::new(Cursor::new(bytes), options)
    }
}

impl ZipArchive<File> {
    /// Opens an archive file (`yauzl.open`).
    pub fn open(path: &Path, options: &ZipOptions) -> Result<Self, ZipError> {
        ZipArchive::new(File::open(path)?, options)
    }
}

fn read_exact_at<R: Read + Seek>(
    reader: &mut R,
    pos: u64,
    len: usize,
) -> Result<Vec<u8>, ZipError> {
    let mut buffer = vec![0u8; len];
    if len == 0 {
        return Ok(buffer);
    }
    reader.seek(SeekFrom::Start(pos))?;
    reader
        .read_exact(&mut buffer)
        .map_err(|err| match err.kind() {
            io::ErrorKind::UnexpectedEof => ZipError::invalid("unexpected EOF"),
            _ => ZipError::Io(err),
        })?;
    Ok(buffer)
}

fn parse_extra_fields(raw: &[u8]) -> Result<Vec<ExtraField>, ZipError> {
    let mut fields = Vec::new();
    let mut index = 0;
    while index + 3 < raw.len() {
        let id = u16_at(raw, index);
        let size = usize::from(u16_at(raw, index + 2));
        let start = index + 4;
        let end = start + size;
        if end > raw.len() {
            return Err(ZipError::invalid(
                "extra field length exceeds extra field buffer size",
            ));
        }
        fields.push(ExtraField {
            id,
            data: raw[start..end].to_vec(),
        });
        index = end;
    }
    Ok(fields)
}

/// The name check of `yauzl`'s `validateFileName`.
fn validate_file_name(name: &str) -> Result<(), ZipError> {
    if name.contains('\\') {
        return Err(ZipError::invalid(format!(
            "invalid characters in fileName: {name}"
        )));
    }
    if name.starts_with('/') || has_drive_prefix(name) {
        return Err(ZipError::invalid(format!("absolute path: {name}")));
    }
    if name.split('/').any(|part| part == "..") {
        return Err(ZipError::invalid(format!("invalid relative path: {name}")));
    }
    Ok(())
}

fn has_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn decode_name(flags: u16, raw: &[u8], extra: &[ExtraField], strict: bool) -> String {
    let mut name = None;
    for field in extra {
        if field.id != EXTRA_UNICODE_PATH || field.data.len() < 6 || field.data[0] != 1 {
            continue;
        }
        if crc32(raw) != u32_at(&field.data, 1) {
            continue;
        }
        name = Some(String::from_utf8_lossy(&field.data[5..]).into_owned());
        break;
    }
    let name = name.unwrap_or_else(|| {
        if flags & FLAG_UTF8 != 0 {
            String::from_utf8_lossy(raw).into_owned()
        } else {
            decode_cp437(raw)
        }
    });
    if strict {
        name
    } else {
        name.replace('\\', "/")
    }
}

impl<R: Read + Seek> ZipArchive<R> {
    /// Reads the end-of-central-directory record (and the ZIP64 one when present) of `reader`.
    pub fn new(mut reader: R, options: &ZipOptions) -> Result<Self, ZipError> {
        const EOCDR_SIZE: usize = 22;
        const LOCATOR_SIZE: usize = 20;
        let total = reader.seek(SeekFrom::End(0))?;
        let window = (total).min((LOCATOR_SIZE + EOCDR_SIZE + 0xffff) as u64) as usize;
        let window_start = total - window as u64;
        let buffer = read_exact_at(&mut reader, window_start, window)?;
        let not_found = || {
            ZipError::invalid(
                "End of central directory record signature not found. Either not a zip file, or \
                 file is truncated.",
            )
        };
        if window < EOCDR_SIZE {
            return Err(not_found());
        }
        for i in (0..=window - EOCDR_SIZE).rev() {
            if u32_at(&buffer, i) != SIG_EOCDR {
                continue;
            }
            let eocdr = &buffer[i..];
            let mut disk_number = u32::from(u16_at(eocdr, 4));
            let mut entry_count = u64::from(u16_at(eocdr, 10));
            let mut cd_offset = u64::from(u32_at(eocdr, 16));
            let comment_length = usize::from(u16_at(eocdr, 20));
            let expected = eocdr.len() - EOCDR_SIZE;
            if comment_length != expected {
                return Err(ZipError::invalid(format!(
                    "Invalid comment length. Expected: {expected}. Found: {comment_length}. Are \
                     there extra bytes at the end of the file? Or is the end of central dir \
                     signature `PK\u{263a}\u{263b}` in the comment?"
                )));
            }
            let comment = decode_cp437(&eocdr[EOCDR_SIZE..]);
            if i >= LOCATOR_SIZE && u32_at(&buffer, i - LOCATOR_SIZE) == SIG_ZIP64_LOCATOR {
                let zip64_offset = u64_at(&buffer, i - LOCATOR_SIZE + 8);
                let record = read_exact_at(&mut reader, zip64_offset, 56)?;
                if u32_at(&record, 0) != SIG_ZIP64_EOCDR {
                    return Err(ZipError::invalid(
                        "invalid zip64 end of central directory record signature",
                    ));
                }
                disk_number = u32_at(&record, 16);
                if disk_number != 0 {
                    return Err(ZipError::invalid(format!(
                        "multi-disk zip files are not supported: found disk number: {disk_number}"
                    )));
                }
                entry_count = u64_at(&record, 32);
                cd_offset = u64_at(&record, 48);
            } else if disk_number != 0 {
                return Err(ZipError::invalid(format!(
                    "multi-disk zip files are not supported: found disk number: {disk_number}"
                )));
            }
            return Ok(ZipArchive {
                reader,
                file_size: total,
                cursor: cd_offset,
                entry_count,
                entries_read: 0,
                comment,
                options: *options,
                failed: false,
            });
        }
        Err(not_found())
    }

    /// The number of entries the central directory announces.
    pub fn entry_count(&self) -> u64 {
        self.entry_count
    }

    /// The archive comment (always decoded as CP437).
    pub fn comment(&self) -> &str {
        &self.comment
    }

    /// The options the archive was opened with.
    pub fn options(&self) -> &ZipOptions {
        &self.options
    }

    /// Reads the next central directory record (`readEntry`); `Ok(None)` after the last one. An
    /// error ends the walk: later calls return an error too.
    pub fn next_entry(&mut self) -> Result<Option<ZipEntry>, ZipError> {
        if self.failed {
            return Err(ZipError::invalid("the central directory could not be read"));
        }
        if self.entries_read == self.entry_count {
            return Ok(None);
        }
        match self.read_central_record() {
            Ok(entry) => Ok(Some(entry)),
            Err(err) => {
                self.failed = true;
                Err(err)
            }
        }
    }

    /// Reads every remaining central directory record.
    pub fn entries(&mut self) -> Result<Vec<ZipEntry>, ZipError> {
        let mut entries = Vec::new();
        while let Some(entry) = self.next_entry()? {
            entries.push(entry);
        }
        Ok(entries)
    }

    fn read_central_record(&mut self) -> Result<ZipEntry, ZipError> {
        let fixed = read_exact_at(&mut self.reader, self.cursor, 46)?;
        let signature = u32_at(&fixed, 0);
        if signature != SIG_CENTRAL {
            return Err(ZipError::invalid(format!(
                "invalid central directory file header signature: 0x{signature:x}"
            )));
        }
        let flags = u16_at(&fixed, 8);
        if flags & FLAG_STRONG_ENCRYPTION != 0 {
            return Err(ZipError::invalid("strong encryption is not supported"));
        }
        let name_len = usize::from(u16_at(&fixed, 28));
        let extra_len = usize::from(u16_at(&fixed, 30));
        let comment_len = usize::from(u16_at(&fixed, 32));
        let mut entry = ZipEntry {
            file_name: String::new(),
            file_name_raw: Vec::new(),
            file_comment: String::new(),
            version_made_by: u16_at(&fixed, 4),
            version_needed_to_extract: u16_at(&fixed, 6),
            general_purpose_bit_flag: flags,
            compression_method: u16_at(&fixed, 10),
            last_mod_file_time: u16_at(&fixed, 12),
            last_mod_file_date: u16_at(&fixed, 14),
            crc32: u32_at(&fixed, 16),
            compressed_size: u64::from(u32_at(&fixed, 20)),
            uncompressed_size: u64::from(u32_at(&fixed, 24)),
            internal_file_attributes: u16_at(&fixed, 36),
            external_file_attributes: u32_at(&fixed, 38),
            relative_offset_of_local_header: u64::from(u32_at(&fixed, 42)),
            extra_fields: Vec::new(),
        };
        let variable = read_exact_at(
            &mut self.reader,
            self.cursor + 46,
            name_len + extra_len + comment_len,
        )?;
        entry.file_name_raw = variable[..name_len].to_vec();
        entry.extra_fields = parse_extra_fields(&variable[name_len..name_len + extra_len])?;
        let comment_raw = &variable[name_len + extra_len..];
        entry.file_comment = if flags & FLAG_UTF8 != 0 {
            String::from_utf8_lossy(comment_raw).into_owned()
        } else {
            decode_cp437(comment_raw)
        };
        entry.file_name = decode_name(
            flags,
            &entry.file_name_raw,
            &entry.extra_fields,
            self.options.strict_file_names,
        );
        validate_file_name(&entry.file_name)?;
        self.cursor += (46 + variable.len()) as u64;
        self.entries_read += 1;
        apply_zip64_extra(&mut entry)?;
        if self.options.validate_entry_sizes && entry.compression_method == METHOD_STORED {
            let mut expected = entry.uncompressed_size;
            if entry.is_encrypted() {
                // Traditional encryption prefixes the data with a 12 byte header.
                expected += 12;
            }
            if entry.compressed_size != expected {
                return Err(ZipError::invalid(format!(
                    "compressed/uncompressed size mismatch for stored file: {} != {}",
                    entry.compressed_size, entry.uncompressed_size
                )));
            }
        }
        Ok(entry)
    }

    fn data_start(&mut self, entry: &ZipEntry) -> Result<u64, ZipError> {
        let header = read_exact_at(&mut self.reader, entry.relative_offset_of_local_header, 30)?;
        let signature = u32_at(&header, 0);
        if signature != SIG_LOCAL {
            return Err(ZipError::invalid(format!(
                "invalid local file header signature: 0x{signature:x}"
            )));
        }
        let start = entry.relative_offset_of_local_header
            + 30
            + u64::from(u16_at(&header, 26))
            + u64::from(u16_at(&header, 28));
        if start + entry.compressed_size > self.file_size {
            return Err(ZipError::invalid(format!(
                "file data overflows file bounds: {start} + {} > {}",
                entry.compressed_size, self.file_size
            )));
        }
        Ok(start)
    }

    /// Opens a reader over the uncompressed data of `entry` (`openReadStream`).
    pub fn open_entry(&mut self, entry: &ZipEntry) -> Result<EntryReader<'_, R>, ZipError> {
        if entry.is_encrypted() {
            return Err(ZipError::invalid(
                "entry is encrypted, and options.decodeFileData !== false",
            ));
        }
        if entry.compression_method != METHOD_STORED && entry.compression_method != METHOD_DEFLATED
        {
            return Err(ZipError::Unsupported(format!(
                "unsupported compression method: {}",
                entry.compression_method
            )));
        }
        let start = self.data_start(entry)?;
        self.reader.seek(SeekFrom::Start(start))?;
        let inflater = (entry.compression_method == METHOD_DEFLATED).then(|| Inflater {
            state: InflateState::new_boxed(DataFormat::Raw),
            input: vec![0u8; 32 * 1024],
            input_pos: 0,
            input_len: 0,
            stream_end: false,
        });
        Ok(EntryReader {
            reader: &mut self.reader,
            inflater,
            remaining_compressed: entry.compressed_size,
            expected: entry.uncompressed_size,
            produced: 0,
            validate_sizes: self.options.validate_entry_sizes,
            crc: self
                .options
                .verify_crc32
                .then(|| (Crc32::new(), entry.crc32)),
            finished: false,
        })
    }

    /// Reads the whole uncompressed data of `entry`, failing with
    /// [`ZipError::EntryTooLarge`] when it exceeds `max_bytes`.
    pub fn read_entry(&mut self, entry: &ZipEntry, max_bytes: u64) -> Result<Vec<u8>, ZipError> {
        self.read_entry_cancellable(entry, max_bytes, &CancelToken::new())
    }

    /// Like [`ZipArchive::read_entry`], checking `cancel` before every chunk.
    pub fn read_entry_cancellable(
        &mut self,
        entry: &ZipEntry,
        max_bytes: u64,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, ZipError> {
        let name = entry.file_name.clone();
        let mut reader = self.open_entry(entry)?;
        let capacity = entry.uncompressed_size.min(max_bytes).min(1 << 24);
        let mut out = Vec::with_capacity(capacity as usize);
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            cancel.check()?;
            let n = reader.read_chunk(&mut chunk)?;
            if n == 0 {
                return Ok(out);
            }
            if out.len() as u64 + n as u64 > max_bytes {
                return Err(ZipError::EntryTooLarge { name });
            }
            out.extend_from_slice(&chunk[..n]);
        }
    }
}

fn apply_zip64_extra(entry: &mut ZipEntry) -> Result<(), ZipError> {
    let Some(field) = entry
        .extra_fields
        .iter()
        .find(|field| field.id == EXTRA_ZIP64)
    else {
        return Ok(());
    };
    let data = field.data.clone();
    let mut index = 0;
    let mut take = |what: &str| -> Result<u64, ZipError> {
        if index + 8 > data.len() {
            return Err(ZipError::invalid(format!(
                "zip64 extended information extra field does not include {what}"
            )));
        }
        let value = u64_at(&data, index);
        index += 8;
        Ok(value)
    };
    if entry.uncompressed_size == 0xffff_ffff {
        entry.uncompressed_size = take("uncompressed size")?;
    }
    if entry.compressed_size == 0xffff_ffff {
        entry.compressed_size = take("compressed size")?;
    }
    if entry.relative_offset_of_local_header == 0xffff_ffff {
        entry.relative_offset_of_local_header = take("relative header offset")?;
    }
    Ok(())
}

struct Inflater {
    state: Box<InflateState>,
    input: Vec<u8>,
    input_pos: usize,
    input_len: usize,
    stream_end: bool,
}

/// A reader over the uncompressed data of one entry; see [`ZipArchive::open_entry`].
///
/// [`EntryReader::read_chunk`] returns [`ZipError`]s; the [`Read`] implementation reports the same
/// errors as `io::ErrorKind::InvalidData` with the same text.
pub struct EntryReader<'a, R> {
    reader: &'a mut R,
    inflater: Option<Inflater>,
    remaining_compressed: u64,
    expected: u64,
    produced: u64,
    validate_sizes: bool,
    crc: Option<(Crc32, u32)>,
    finished: bool,
}

impl<R: Read + Seek> EntryReader<'_, R> {
    /// Reads up to `out.len()` bytes; `Ok(0)` is the end of the entry (after the size and CRC
    /// checks have passed).
    pub fn read_chunk(&mut self, out: &mut [u8]) -> Result<usize, ZipError> {
        if out.is_empty() || self.finished {
            return Ok(0);
        }
        let n = match self.inflater {
            None => self.read_stored(out)?,
            Some(_) => self.read_deflated(out)?,
        };
        if n == 0 {
            self.finished = true;
            self.finish()?;
            return Ok(0);
        }
        self.produced += n as u64;
        if self.validate_sizes && self.produced > self.expected {
            return Err(ZipError::invalid(format!(
                "too many bytes in the stream. expected {}. got at least {}",
                self.expected, self.produced
            )));
        }
        if let Some((crc, _)) = &mut self.crc {
            crc.update(&out[..n]);
        }
        Ok(n)
    }

    fn finish(&mut self) -> Result<(), ZipError> {
        if self.validate_sizes && self.produced < self.expected {
            return Err(ZipError::invalid(format!(
                "not enough bytes in the stream. expected {}. got only {}",
                self.expected, self.produced
            )));
        }
        if let Some((crc, expected)) = &self.crc
            && crc.finish() != *expected
        {
            return Err(ZipError::invalid(format!(
                "crc32 mismatch: expected 0x{expected:08x}, got 0x{:08x}",
                crc.finish()
            )));
        }
        Ok(())
    }

    fn read_stored(&mut self, out: &mut [u8]) -> Result<usize, ZipError> {
        if self.remaining_compressed == 0 {
            return Ok(0);
        }
        let want = out
            .len()
            .min(usize::try_from(self.remaining_compressed).unwrap_or(usize::MAX));
        let got = loop {
            match self.reader.read(&mut out[..want]) {
                Ok(n) => break n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err.into()),
            }
        };
        if got == 0 {
            return Err(ZipError::invalid("unexpected EOF"));
        }
        self.remaining_compressed -= got as u64;
        Ok(got)
    }

    fn read_deflated(&mut self, out: &mut [u8]) -> Result<usize, ZipError> {
        loop {
            let Some(inflater) = self.inflater.as_mut() else {
                return Ok(0);
            };
            if inflater.stream_end {
                return Ok(0);
            }
            if inflater.input_pos == inflater.input_len && self.remaining_compressed > 0 {
                let want = inflater
                    .input
                    .len()
                    .min(usize::try_from(self.remaining_compressed).unwrap_or(usize::MAX));
                let got = loop {
                    match self.reader.read(&mut inflater.input[..want]) {
                        Ok(n) => break n,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(err) => return Err(err.into()),
                    }
                };
                if got == 0 {
                    return Err(ZipError::invalid("unexpected EOF"));
                }
                self.remaining_compressed -= got as u64;
                inflater.input_pos = 0;
                inflater.input_len = got;
            }
            let no_more_input = inflater.input_pos == inflater.input_len;
            // MZFlush::Finish is never used: on the first call it demands an output buffer big
            // enough for the whole entry. Truncated data shows up as a call that is out of
            // input and neither consumes nor produces anything.
            let result = inflate(
                &mut inflater.state,
                &inflater.input[inflater.input_pos..inflater.input_len],
                out,
                MZFlush::None,
            );
            inflater.input_pos += result.bytes_consumed;
            match result.status {
                Ok(MZStatus::StreamEnd) => {
                    inflater.stream_end = true;
                    return Ok(result.bytes_written);
                }
                Ok(_) | Err(MZError::Buf) => {
                    if result.bytes_written > 0 {
                        return Ok(result.bytes_written);
                    }
                    if result.bytes_consumed == 0 {
                        return Err(ZipError::invalid(if no_more_input {
                            "unexpected end of file"
                        } else {
                            "invalid deflate data"
                        }));
                    }
                }
                Err(_) => return Err(ZipError::invalid("invalid deflate data")),
            }
        }
    }
}

impl<R: Read + Seek> Read for EntryReader<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.read_chunk(out).map_err(io::Error::from)
    }
}

// ---------------------------------------------------------------------------------------------
// Safe names and extraction
// ---------------------------------------------------------------------------------------------

/// Validates an entry name for extraction (`normalizeZipRelativePath` of the plugin extractor)
/// and returns it without trailing slashes. Rejected: NUL, empty names, backslashes, absolute
/// names, drive letters, and empty, `.` or `..` segments.
pub fn normalize_entry_path(path: &str) -> Result<String, ZipError> {
    let unsafe_path = || ZipError::UnsafePath(path.to_string());
    if path.contains('\0') {
        return Err(unsafe_path());
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || path.contains('\\') || path.starts_with('/') || has_drive_prefix(path)
    {
        return Err(unsafe_path());
    }
    if trimmed
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(unsafe_path());
    }
    Ok(trimmed.to_string())
}

/// Joins a normalised entry path onto `root`, refusing anything that would leave it.
pub fn resolve_within(root: &Path, relative: &str) -> Result<PathBuf, ZipError> {
    let normalized = normalize_entry_path(relative)?;
    let mut target = root.to_path_buf();
    for segment in normalized.split('/') {
        target.push(segment);
    }
    if !target.starts_with(root) {
        return Err(ZipError::UnsafePath(relative.to_string()));
    }
    Ok(target)
}

/// Limits of [`ZipArchive::extract_to_dir`]; the defaults are those of the plugin zip source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Most entries (20,000).
    pub max_entries: usize,
    /// Largest single file in bytes (50 MiB).
    pub max_entry_bytes: u64,
    /// Most bytes over all files (500 MiB).
    pub max_total_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        ExtractLimits {
            max_entries: 20_000,
            max_entry_bytes: 50 * 1024 * 1024,
            max_total_bytes: 500 * 1024 * 1024,
        }
    }
}

/// Options of [`ZipArchive::extract_to_dir`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractOptions {
    /// Size limits.
    pub limits: ExtractLimits,
    /// Permission bits of extracted files (subject to the umask); `None` keeps the default.
    pub file_mode: Option<u32>,
    /// Replace existing files (`true`) or fail when one exists.
    pub overwrite: bool,
    /// Fail with [`ZipError::DuplicateEntry`] when two entries have the same name.
    pub reject_duplicates: bool,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        ExtractOptions {
            limits: ExtractLimits::default(),
            file_mode: None,
            overwrite: true,
            reject_duplicates: false,
        }
    }
}

/// What an extraction did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtractReport {
    /// Files written.
    pub files: usize,
    /// Directories created from directory entries.
    pub directories: usize,
    /// Bytes written.
    pub bytes: u64,
    /// The distinct first path segments of all entries, in order of first appearance.
    pub top_level_segments: Vec<String>,
}

impl<R: Read + Seek> ZipArchive<R> {
    /// Extracts every remaining entry below `dest` (created if needed), the loop of
    /// `extractZipArchive` in the plugin zip source. Entries are checked before anything of them
    /// is written; symbolic links, encrypted entries, special files and unsafe names fail the
    /// whole extraction (files already written stay).
    pub fn extract_to_dir(
        &mut self,
        dest: &Path,
        options: &ExtractOptions,
        cancel: &CancelToken,
    ) -> Result<ExtractReport, ZipError> {
        fs::create_dir_all(dest)?;
        let mut report = ExtractReport::default();
        let mut seen = std::collections::HashSet::new();
        let mut count = 0usize;
        while let Some(entry) = self.next_entry()? {
            cancel.check()?;
            count += 1;
            if count > options.limits.max_entries {
                return Err(ZipError::TooManyEntries {
                    count,
                    max: options.limits.max_entries,
                });
            }
            let normalized = normalize_entry_path(&entry.file_name)?;
            let top = normalized
                .split('/')
                .next()
                .unwrap_or(&normalized)
                .to_string();
            if !report.top_level_segments.contains(&top) {
                report.top_level_segments.push(top);
            }
            let target = resolve_within(dest, &entry.file_name)?;
            if options.reject_duplicates && !seen.insert(normalized.clone()) {
                return Err(ZipError::DuplicateEntry(normalized));
            }
            let is_directory = classify_entry(&entry)?;
            if is_directory {
                fs::create_dir_all(&target)?;
                report.directories += 1;
                continue;
            }
            if entry.uncompressed_size > options.limits.max_entry_bytes {
                return Err(ZipError::EntryTooLarge {
                    name: entry.file_name.clone(),
                });
            }
            let bytes =
                self.read_entry_cancellable(&entry, options.limits.max_entry_bytes, cancel)?;
            report.bytes += bytes.len() as u64;
            if report.bytes > options.limits.max_total_bytes {
                return Err(ZipError::TotalTooLarge {
                    bytes: report.bytes,
                    max: options.limits.max_total_bytes,
                });
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            write_extracted_file(&target, &bytes, options)?;
            report.files += 1;
        }
        Ok(report)
    }
}

/// `Ok(true)` for a directory, `Ok(false)` for a regular file (`classifyZipEntry`).
fn classify_entry(entry: &ZipEntry) -> Result<bool, ZipError> {
    if entry.is_encrypted() {
        return Err(ZipError::Encrypted(entry.file_name.clone()));
    }
    match entry.unix_file_type() {
        0o120_000 => Err(ZipError::Symlink(entry.file_name.clone())),
        0 | 0o100_000 | 0o040_000 => {
            Ok(entry.unix_file_type() == 0o040_000 || entry.is_directory())
        }
        _ => Err(ZipError::UnsupportedEntryType(entry.file_name.clone())),
    }
}

fn write_extracted_file(
    target: &Path,
    bytes: &[u8],
    options: &ExtractOptions,
) -> Result<(), ZipError> {
    let mut open = OpenOptions::new();
    open.write(true);
    if options.overwrite {
        open.create(true).truncate(true);
    } else {
        open.create_new(true);
    }
    if let Some(mode) = options.file_mode {
        open.mode(mode);
    }
    let mut file = open.open(target)?;
    file.write_all(bytes)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------------------------

const VERSION_MADE_BY: u16 = (3 << 8) | 63;
const VERSION_NEEDED_UTF8: u16 = 20;
const VERSION_NEEDED_ZIP64: u16 = 45;

/// Per-entry options of the writer (the options of `yazl`'s `addBuffer`, `addFile` and
/// `addEmptyDirectory`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryOptions {
    /// Modification time in seconds since the epoch; `None` is now.
    pub mtime_unix_secs: Option<i64>,
    /// Unix mode and file type bits (at most `0xffff`). Defaults: `0o100664` for files,
    /// `0o40775` for directories.
    pub mode: Option<u32>,
    /// `Some(false)` stores the data uncompressed (`compress: false`).
    pub compress: Option<bool>,
    /// Deflate level 0 to 9; 0 stores the data. Default 6.
    pub compression_level: Option<u8>,
    /// Omit the Info-ZIP universal timestamp field.
    pub force_dos_timestamp: bool,
    /// Write ZIP64 records for this entry even when it is small.
    pub force_zip64: bool,
    /// The entry comment (UTF-8).
    pub file_comment: Option<String>,
    /// The clock the DOS fields are written in; local time like `yazl`, or UTC.
    pub timezone: ZipTimezone,
}

/// Options of [`ZipWriter::finish_with`] (the options of `yazl`'s `end`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndOptions {
    /// Write the ZIP64 end-of-central-directory records even for a small archive.
    pub force_zip64: bool,
    /// The archive comment; encoded as CP437 (ASCII passes through).
    pub comment: Option<String>,
}

struct CentralRecord {
    name: Vec<u8>,
    dos_date: u16,
    dos_time: u16,
    mtime_secs: i64,
    force_dos_timestamp: bool,
    external_attributes: u32,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
    has_data_descriptor: bool,
    force_zip64: bool,
    comment: Vec<u8>,
}

impl CentralRecord {
    fn uses_zip64(&self) -> bool {
        self.force_zip64
            || self.uncompressed_size > 0xffff_fffe
            || self.compressed_size > 0xffff_fffe
            || self.local_offset > 0xffff_fffe
    }

    fn flags(&self) -> u16 {
        FLAG_UTF8
            | if self.has_data_descriptor {
                FLAG_DATA_DESCRIPTOR
            } else {
                0
            }
    }
}

struct CountingWriter<W> {
    inner: W,
    position: u64,
}

impl<W: Write> CountingWriter<W> {
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.inner.write_all(bytes)?;
        self.position += bytes.len() as u64;
        Ok(())
    }
}

/// Writes a ZIP archive to any [`Write`] sink, entry by entry (`yazl.ZipFile`).
pub struct ZipWriter<W: Write> {
    out: CountingWriter<W>,
    records: Vec<CentralRecord>,
}

struct Prepared {
    name: Vec<u8>,
    level: u8,
    mtime_secs: i64,
    dos_date: u16,
    dos_time: u16,
    external_attributes: u32,
    comment: Vec<u8>,
}

fn validate_metadata_path(path: &str, is_directory: bool) -> Result<String, ZipError> {
    if path.is_empty() {
        return Err(ZipError::InvalidInput("empty metadataPath".into()));
    }
    let mut name = path.replace('\\', "/");
    if name.starts_with('/') || has_drive_prefix(&name) {
        return Err(ZipError::InvalidInput(format!("absolute path: {name}")));
    }
    if name.split('/').any(|part| part == "..") {
        return Err(ZipError::InvalidInput(format!(
            "invalid relative path: {name}"
        )));
    }
    let looks_like_directory = name.ends_with('/');
    if is_directory {
        if !looks_like_directory {
            name.push('/');
        }
    } else if looks_like_directory {
        return Err(ZipError::InvalidInput(format!(
            "file path cannot end with '/': {name}"
        )));
    }
    Ok(name)
}

fn now_unix_secs() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

fn determine_level(options: &EntryOptions) -> Result<u8, ZipError> {
    if let (Some(compress), Some(level)) = (options.compress, options.compression_level)
        && compress != (level != 0)
    {
        return Err(ZipError::InvalidInput(
            "conflicting settings for compress and compressionLevel".into(),
        ));
    }
    if let Some(level) = options.compression_level {
        return Ok(level.min(9));
    }
    Ok(if options.compress == Some(false) {
        0
    } else {
        6
    })
}

fn prepare(name: &str, is_directory: bool, options: &EntryOptions) -> Result<Prepared, ZipError> {
    let name = validate_metadata_path(name, is_directory)?;
    let name = name.into_bytes();
    if name.len() > 0xffff {
        return Err(ZipError::InvalidInput(format!(
            "utf8 file name too long. {} > {}",
            name.len(),
            0xffff
        )));
    }
    let mode = options
        .mode
        .unwrap_or(if is_directory { 0o40775 } else { 0o100_664 });
    if mode & 0xffff != mode {
        return Err(ZipError::InvalidInput(format!(
            "invalid mode. expected: 0 <= {mode} <= {}",
            0xffff
        )));
    }
    let mtime_secs = options.mtime_unix_secs.unwrap_or_else(now_unix_secs);
    let (dos_date, dos_time) = dos_date_time(mtime_secs, options.timezone);
    let comment = options
        .file_comment
        .clone()
        .unwrap_or_default()
        .into_bytes();
    if comment.len() > 0xffff {
        return Err(ZipError::InvalidInput("fileComment is too large".into()));
    }
    let level = if is_directory {
        0
    } else {
        determine_level(options)?
    };
    Ok(Prepared {
        name,
        level,
        mtime_secs,
        dos_date,
        dos_time,
        external_attributes: mode << 16,
        comment,
    })
}

impl<W: Write> ZipWriter<W> {
    /// Starts an archive on `out`.
    pub fn new(out: W) -> Self {
        ZipWriter {
            out: CountingWriter {
                inner: out,
                position: 0,
            },
            records: Vec::new(),
        }
    }

    fn local_header(&mut self, record: &CentralRecord, known: bool) -> io::Result<()> {
        let mut header = Vec::with_capacity(30 + record.name.len());
        header.extend_from_slice(&SIG_LOCAL.to_le_bytes());
        header.extend_from_slice(&VERSION_NEEDED_UTF8.to_le_bytes());
        header.extend_from_slice(&record.flags().to_le_bytes());
        header.extend_from_slice(&record.method.to_le_bytes());
        header.extend_from_slice(&record.dos_time.to_le_bytes());
        header.extend_from_slice(&record.dos_date.to_le_bytes());
        let (crc, csize, usize_) = if known {
            (
                record.crc32,
                record.compressed_size as u32,
                record.uncompressed_size as u32,
            )
        } else {
            (0, 0, 0)
        };
        header.extend_from_slice(&crc.to_le_bytes());
        header.extend_from_slice(&csize.to_le_bytes());
        header.extend_from_slice(&usize_.to_le_bytes());
        header.extend_from_slice(&(record.name.len() as u16).to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes());
        header.extend_from_slice(&record.name);
        self.out.put(&header)
    }

    fn record_from(
        &self,
        prepared: &Prepared,
        options: &EntryOptions,
        known: bool,
    ) -> CentralRecord {
        CentralRecord {
            name: prepared.name.clone(),
            dos_date: prepared.dos_date,
            dos_time: prepared.dos_time,
            mtime_secs: prepared.mtime_secs,
            force_dos_timestamp: options.force_dos_timestamp,
            external_attributes: prepared.external_attributes,
            method: if prepared.level == 0 {
                METHOD_STORED
            } else {
                METHOD_DEFLATED
            },
            crc32: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            local_offset: self.out.position,
            has_data_descriptor: !known,
            force_zip64: options.force_zip64,
            comment: prepared.comment.clone(),
        }
    }

    /// Adds a file from memory (`addBuffer`); sizes and CRC go into the local header.
    pub fn add_buffer(
        &mut self,
        name: &str,
        data: &[u8],
        options: &EntryOptions,
    ) -> Result<(), ZipError> {
        if data.len() > 0x3fff_ffff {
            return Err(ZipError::InvalidInput(format!(
                "buffer too large: {} > {}",
                data.len(),
                0x3fff_ffff
            )));
        }
        let prepared = prepare(name, false, options)?;
        let mut record = self.record_from(&prepared, options, true);
        record.crc32 = crc32(data);
        record.uncompressed_size = data.len() as u64;
        let compressed;
        let payload: &[u8] = if prepared.level == 0 {
            data
        } else {
            compressed = miniz_oxide::deflate::compress_to_vec(data, prepared.level);
            &compressed
        };
        record.compressed_size = payload.len() as u64;
        self.local_header(&record, true)?;
        self.out.put(payload)?;
        self.records.push(record);
        Ok(())
    }

    /// Adds an empty directory entry (`addEmptyDirectory`); a trailing `/` is appended.
    pub fn add_empty_directory(
        &mut self,
        name: &str,
        options: &EntryOptions,
    ) -> Result<(), ZipError> {
        if options.compress.is_some() {
            return Err(ZipError::InvalidInput(
                "options.compress not allowed".into(),
            ));
        }
        if options.compression_level.is_some() {
            return Err(ZipError::InvalidInput(
                "options.compressionLevel not allowed".into(),
            ));
        }
        let prepared = prepare(name, true, options)?;
        let record = self.record_from(&prepared, options, true);
        self.local_header(&record, true)?;
        self.records.push(record);
        Ok(())
    }

    /// Adds a file whose data is streamed from `source` (`addReadStream`): the local header
    /// carries no sizes and a data descriptor follows the data. When `expected_size` is given the
    /// stream must produce exactly that many bytes.
    pub fn add_reader(
        &mut self,
        name: &str,
        source: &mut dyn Read,
        expected_size: Option<u64>,
        options: &EntryOptions,
    ) -> Result<(), ZipError> {
        let prepared = prepare(name, false, options)?;
        let mut record = self.record_from(&prepared, options, false);
        self.local_header(&record, false)?;
        let mut crc = Crc32::new();
        let mut uncompressed = 0u64;
        let data_start = self.out.position;
        let mut buffer = vec![0u8; 64 * 1024];
        let mut compressor = (prepared.level != 0).then(|| {
            Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(
                i32::from(prepared.level),
                0,
                0,
            )))
        });
        let mut scratch = vec![0u8; 64 * 1024];
        loop {
            let n = match source.read(&mut buffer) {
                Ok(n) => n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err.into()),
            };
            let finished = n == 0;
            crc.update(&buffer[..n]);
            uncompressed += n as u64;
            match compressor.as_mut() {
                None => self.out.put(&buffer[..n])?,
                Some(compressor) => {
                    let flush = if finished {
                        MZFlush::Finish
                    } else {
                        MZFlush::None
                    };
                    self.compress_into_out(compressor, &buffer[..n], flush, &mut scratch)?;
                }
            }
            if finished {
                break;
            }
        }
        if let Some(expected) = expected_size
            && expected != uncompressed
        {
            return Err(ZipError::InvalidInput(
                "file data stream has unexpected number of bytes".into(),
            ));
        }
        record.crc32 = crc.finish();
        record.uncompressed_size = uncompressed;
        record.compressed_size = self.out.position - data_start;
        let descriptor = data_descriptor(&record);
        self.out.put(&descriptor)?;
        self.records.push(record);
        Ok(())
    }

    fn compress_into_out(
        &mut self,
        compressor: &mut CompressorOxide,
        input: &[u8],
        flush: MZFlush,
        scratch: &mut [u8],
    ) -> Result<(), ZipError> {
        let mut input = input;
        loop {
            let result = deflate(compressor, input, scratch, flush);
            input = &input[result.bytes_consumed..];
            if result.bytes_written > 0 {
                self.out.put(&scratch[..result.bytes_written])?;
            }
            match result.status {
                Ok(MZStatus::StreamEnd) => return Ok(()),
                Ok(_) | Err(MZError::Buf) => {
                    if flush != MZFlush::Finish && input.is_empty() {
                        return Ok(());
                    }
                    if result.bytes_consumed == 0 && result.bytes_written == 0 {
                        return Err(ZipError::invalid("deflate made no progress"));
                    }
                }
                Err(err) => return Err(ZipError::invalid(format!("deflate failed: {err:?}"))),
            }
        }
    }

    /// Adds a file from disk (`addFile`); the mtime and mode default to the file's own.
    pub fn add_file(
        &mut self,
        real_path: &Path,
        name: &str,
        options: &EntryOptions,
    ) -> Result<(), ZipError> {
        let meta = fs::metadata(real_path)?;
        if !meta.is_file() {
            return Err(ZipError::InvalidInput(format!(
                "not a file: {}",
                real_path.display()
            )));
        }
        let mut options = options.clone();
        if options.mtime_unix_secs.is_none() {
            options.mtime_unix_secs = Some(meta.mtime());
        }
        if options.mode.is_none() {
            options.mode = Some(meta.mode() & 0xffff);
        }
        let mut file = File::open(real_path)?;
        self.add_reader(name, &mut file, Some(meta.len()), &options)
    }

    /// Finishes the archive without a comment and returns the sink.
    pub fn finish(self) -> Result<W, ZipError> {
        self.finish_with(&EndOptions::default())
    }

    /// Writes the central directory and the end records (`end`) and returns the sink.
    pub fn finish_with(mut self, options: &EndOptions) -> Result<W, ZipError> {
        let comment = match &options.comment {
            Some(text) if !text.is_empty() => encode_cp437(text)?,
            _ => Vec::new(),
        };
        if comment.len() > 0xffff {
            return Err(ZipError::InvalidInput("comment is too large".into()));
        }
        if comment
            .windows(4)
            .any(|window| window == SIG_EOCDR.to_le_bytes())
        {
            return Err(ZipError::InvalidInput(
                "comment contains end of central directory record signature".into(),
            ));
        }
        let cd_offset = self.out.position;
        let records = std::mem::take(&mut self.records);
        for record in &records {
            let central = central_record(record);
            self.out.put(&central)?;
        }
        let cd_size = self.out.position - cd_offset;
        let mut need_zip64 = options.force_zip64;
        let mut entries_field = records.len() as u64;
        if options.force_zip64 || records.len() >= 0xffff {
            entries_field = 0xffff;
            need_zip64 = true;
        }
        let mut size_field = cd_size;
        if options.force_zip64 || cd_size >= 0xffff_ffff {
            size_field = 0xffff_ffff;
            need_zip64 = true;
        }
        let mut offset_field = cd_offset;
        if options.force_zip64 || cd_offset >= 0xffff_ffff {
            offset_field = 0xffff_ffff;
            need_zip64 = true;
        }
        let zip64_record_offset = self.out.position;
        if need_zip64 {
            let mut zip64 = Vec::with_capacity(76);
            zip64.extend_from_slice(&SIG_ZIP64_EOCDR.to_le_bytes());
            zip64.extend_from_slice(&44u64.to_le_bytes());
            zip64.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
            zip64.extend_from_slice(&VERSION_NEEDED_ZIP64.to_le_bytes());
            zip64.extend_from_slice(&0u32.to_le_bytes());
            zip64.extend_from_slice(&0u32.to_le_bytes());
            zip64.extend_from_slice(&(records.len() as u64).to_le_bytes());
            zip64.extend_from_slice(&(records.len() as u64).to_le_bytes());
            zip64.extend_from_slice(&cd_size.to_le_bytes());
            zip64.extend_from_slice(&cd_offset.to_le_bytes());
            zip64.extend_from_slice(&SIG_ZIP64_LOCATOR.to_le_bytes());
            zip64.extend_from_slice(&0u32.to_le_bytes());
            zip64.extend_from_slice(&zip64_record_offset.to_le_bytes());
            zip64.extend_from_slice(&1u32.to_le_bytes());
            self.out.put(&zip64)?;
        }
        let mut eocdr = Vec::with_capacity(22 + comment.len());
        eocdr.extend_from_slice(&SIG_EOCDR.to_le_bytes());
        eocdr.extend_from_slice(&0u16.to_le_bytes());
        eocdr.extend_from_slice(&0u16.to_le_bytes());
        eocdr.extend_from_slice(&(entries_field as u16).to_le_bytes());
        eocdr.extend_from_slice(&(entries_field as u16).to_le_bytes());
        eocdr.extend_from_slice(&(size_field as u32).to_le_bytes());
        eocdr.extend_from_slice(&(offset_field as u32).to_le_bytes());
        eocdr.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        eocdr.extend_from_slice(&comment);
        self.out.put(&eocdr)?;
        self.out.inner.flush()?;
        Ok(self.out.inner)
    }
}

fn data_descriptor(record: &CentralRecord) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    out.extend_from_slice(&SIG_DATA_DESCRIPTOR.to_le_bytes());
    out.extend_from_slice(&record.crc32.to_le_bytes());
    if record.uses_zip64() {
        out.extend_from_slice(&record.compressed_size.to_le_bytes());
        out.extend_from_slice(&record.uncompressed_size.to_le_bytes());
    } else {
        out.extend_from_slice(&(record.compressed_size as u32).to_le_bytes());
        out.extend_from_slice(&(record.uncompressed_size as u32).to_le_bytes());
    }
    out
}

fn central_record(record: &CentralRecord) -> Vec<u8> {
    let mut timestamp = Vec::new();
    if !record.force_dos_timestamp {
        let stamp = record
            .mtime_secs
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        timestamp.extend_from_slice(&EXTRA_UNIX_TIME.to_le_bytes());
        timestamp.extend_from_slice(&5u16.to_le_bytes());
        // Modification and access time flags, like Info-ZIP; only the mtime is present.
        timestamp.push(0b11);
        timestamp.extend_from_slice(&stamp.to_le_bytes());
    }
    let zip64 = record.uses_zip64();
    let mut zip64_extra = Vec::new();
    let (mut csize, mut usize_, mut offset) = (
        record.compressed_size as u32,
        record.uncompressed_size as u32,
        record.local_offset as u32,
    );
    let mut needed = VERSION_NEEDED_UTF8;
    if zip64 {
        csize = 0xffff_ffff;
        usize_ = 0xffff_ffff;
        offset = 0xffff_ffff;
        needed = VERSION_NEEDED_ZIP64;
        zip64_extra.extend_from_slice(&EXTRA_ZIP64.to_le_bytes());
        zip64_extra.extend_from_slice(&24u16.to_le_bytes());
        zip64_extra.extend_from_slice(&record.uncompressed_size.to_le_bytes());
        zip64_extra.extend_from_slice(&record.compressed_size.to_le_bytes());
        zip64_extra.extend_from_slice(&record.local_offset.to_le_bytes());
    }
    let mut out = Vec::with_capacity(46 + record.name.len() + 40 + record.comment.len());
    out.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
    out.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
    out.extend_from_slice(&needed.to_le_bytes());
    out.extend_from_slice(&record.flags().to_le_bytes());
    out.extend_from_slice(&record.method.to_le_bytes());
    out.extend_from_slice(&record.dos_time.to_le_bytes());
    out.extend_from_slice(&record.dos_date.to_le_bytes());
    out.extend_from_slice(&record.crc32.to_le_bytes());
    out.extend_from_slice(&csize.to_le_bytes());
    out.extend_from_slice(&usize_.to_le_bytes());
    out.extend_from_slice(&(record.name.len() as u16).to_le_bytes());
    out.extend_from_slice(&((timestamp.len() + zip64_extra.len()) as u16).to_le_bytes());
    out.extend_from_slice(&(record.comment.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&record.external_attributes.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&record.name);
    out.extend_from_slice(&timestamp);
    out.extend_from_slice(&zip64_extra);
    out.extend_from_slice(&record.comment);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{hex_decode, hex_encode};
    use crate::fsx::scratch::Scratch;
    use std::os::unix::fs::PermissionsExt;

    /// 2020-06-15T12:30:44Z, the instant of the yazl vectors.
    const WHEN: i64 = 1_592_224_244;

    fn opts() -> EntryOptions {
        EntryOptions {
            mtime_unix_secs: Some(WHEN),
            timezone: ZipTimezone::Utc,
            ..EntryOptions::default()
        }
    }

    fn stored() -> EntryOptions {
        EntryOptions {
            compress: Some(false),
            ..opts()
        }
    }

    fn finish(writer: ZipWriter<Vec<u8>>) -> String {
        hex_encode(&writer.finish().expect("finish"))
    }

    // Every vector below was printed by lanes/f11/probe-zip.mjs (yazl, TZ=UTC).
    const YAZL_STORED: &str = "504b0304140000080000d663cf5085114a0d0b0000000b0000000900000068656c6c6f2e74787468656c6c6f20776f726c64504b0304140000080000d663cf50000000000000000000000000040000006469722f504b0304140000080000d663cf50ec4a16830a0000000a0000000b0000006469722f62c3a92e74787468c3a96c6c6f20e29c93504b0304140000080000d663cf5000000000000000000000000009000000656d7074792e747874504b01023f03140000080000d663cf5085114a0d0b0000000b000000090009000000000000000000a4810000000068656c6c6f2e7478745554050003f469e75e504b01023f03140000080000d663cf50000000000000000000000000040009000000000000000000ed41320000006469722f5554050003f469e75e504b01023f03140000080000d663cf50ec4a16830a0000000a0000000b0009000000000000000000b481540000006469722f62c3a92e7478745554050003f469e75e504b01023f03140000080000d663cf50000000000000000000000000090009000400000000000000b48187000000656d7074792e7478745554050003f469e75e6e6f7465504b0506000000000400040001010000ae00000002007a63";
    const YAZL_DOS_TS: &str = "504b0304140000080000d663cf508316dc8c0100000001000000010000006178504b01023f03140000080000d663cf508316dc8c0100000001000000010000000000000000000000b4810000000061504b050600000000010001002f000000200000000000";
    const YAZL_STREAMED: &str = "504b0304140008080000d663cf5000000000000000000000000005000000732e74787473747265616d65642064617461504b0708bdc5edb90d0000000d000000504b01023f03140008080000d663cf50bdc5edb90d0000000d000000050009000000000000000000b48100000000732e7478745554050003f469e75e504b050600000000010001003c000000400000000000";
    const YAZL_ZIP64: &str = "504b0304140000080000d663cf5049e2fbd3030000000300000005000000622e62696e626967504b01023f032d0000080000d663cf5049e2fbd3ffffffffffffffff050025000000000000000000b481ffffffff622e62696e5554050003f469e75e01001800030000000000000003000000000000000000000000000000504b06062c000000000000003f032d0000000000000000000100000000000000010000000000000058000000000000002600000000000000504b0607000000007e0000000000000001000000504b050600000000ffffffffffffffffffffffff0000";
    const YAZL_PRE_1980: &str = "504b030414000008000000002100e5d45d3f0300000003000000070000006f6c642e7478746f6c64504b01023f0314000008000000002100e5d45d3f0300000003000000070009000000000000000000b481000000006f6c642e747874555405000300536709504b050600000000010001003e000000280000000000";
    const YAZL_READ_ZIP: &str = "504b0304140000080800d663cf5058f09a5906000000c8000000050000007a2e7478744b4c1c1e0000504b0304140000080000d663cf5085114a0d0b0000000b0000000900000068656c6c6f2e74787468656c6c6f20776f726c64504b0304140000080000d663cf50000000000000000000000000040000006469722f504b01023f03140000080800d663cf5058f09a5906000000c8000000050009000000000000000000b481000000007a2e7478745554050003f469e75e504b01023f03140000080000d663cf5085114a0d0b0000000b000000090009000000000000000000a4812900000068656c6c6f2e7478745554050003f469e75e504b01023f03140000080000d663cf50000000000000000000000000040009000000000000000000ed415b0000006469722f5554050003f469e75e504b05060000000003000300b70000007d0000000000";

    #[test]
    fn writer_is_byte_identical_to_yazl_for_stored_entries() {
        let mut writer = ZipWriter::new(Vec::new());
        writer
            .add_buffer(
                "hello.txt",
                b"hello world",
                &EntryOptions {
                    mode: Some(0o100_644),
                    ..stored()
                },
            )
            .expect("hello");
        writer
            .add_empty_directory(
                "dir",
                &EntryOptions {
                    mode: Some(0o40755),
                    ..opts()
                },
            )
            .expect("dir");
        writer
            .add_buffer(
                "dir/b\u{e9}.txt",
                "h\u{e9}llo \u{2713}".as_bytes(),
                &stored(),
            )
            .expect("b");
        writer
            .add_buffer(
                "empty.txt",
                b"",
                &EntryOptions {
                    file_comment: Some("note".into()),
                    ..stored()
                },
            )
            .expect("empty");
        let bytes = writer
            .finish_with(&EndOptions {
                comment: Some("zc".into()),
                force_zip64: false,
            })
            .expect("finish");
        assert_eq!(hex_encode(&bytes), YAZL_STORED);
    }

    #[test]
    fn writer_matches_yazl_for_dos_only_timestamps_and_pre_1980_clamping() {
        let mut writer = ZipWriter::new(Vec::new());
        writer
            .add_buffer(
                "a",
                b"x",
                &EntryOptions {
                    force_dos_timestamp: true,
                    ..stored()
                },
            )
            .expect("a");
        assert_eq!(finish(writer), YAZL_DOS_TS);
        let mut writer = ZipWriter::new(Vec::new());
        // 1975-01-01T00:00:00Z, before the DOS epoch: the fields clamp to 1980-01-01 00:00:00.
        let old = EntryOptions {
            mtime_unix_secs: Some(157_766_400),
            ..stored()
        };
        writer.add_buffer("old.txt", b"old", &old).expect("old");
        assert_eq!(finish(writer), YAZL_PRE_1980);
    }

    #[test]
    fn writer_matches_yazl_for_streamed_entries_with_data_descriptors() {
        let mut writer = ZipWriter::new(Vec::new());
        let mut source: &[u8] = b"streamed data";
        writer
            .add_reader("s.txt", &mut source, None, &stored())
            .expect("stream");
        assert_eq!(finish(writer), YAZL_STREAMED);
    }

    #[test]
    fn writer_matches_yazl_for_forced_zip64_records() {
        let mut writer = ZipWriter::new(Vec::new());
        writer
            .add_buffer(
                "b.bin",
                b"big",
                &EntryOptions {
                    force_zip64: true,
                    ..stored()
                },
            )
            .expect("big");
        let bytes = writer
            .finish_with(&EndOptions {
                force_zip64: true,
                comment: None,
            })
            .expect("finish");
        assert_eq!(hex_encode(&bytes), YAZL_ZIP64);
        let mut archive = ZipArchive::from_bytes(bytes, &ZipOptions::default()).expect("reopen");
        let entry = archive.next_entry().expect("entry").expect("one entry");
        assert_eq!((entry.uncompressed_size, entry.compressed_size), (3, 3));
        assert_eq!(archive.read_entry(&entry, 100).expect("read"), b"big");
    }

    #[test]
    fn writer_rejects_the_same_bad_arguments_as_yazl() {
        let mut writer = ZipWriter::new(Vec::new());
        let message = |writer: &mut ZipWriter<Vec<u8>>, name: &str| {
            writer
                .add_buffer(name, b"x", &EntryOptions::default())
                .expect_err("rejected")
                .to_string()
        };
        assert_eq!(message(&mut writer, ""), "empty metadataPath");
        assert_eq!(message(&mut writer, "/abs"), "absolute path: /abs");
        assert_eq!(message(&mut writer, "C:x"), "absolute path: C:x");
        assert_eq!(
            message(&mut writer, "a/../b"),
            "invalid relative path: a/../b"
        );
        assert_eq!(
            message(&mut writer, "dir/"),
            "file path cannot end with '/': dir/"
        );
        let err = writer.add_empty_directory(
            "d",
            &EntryOptions {
                mode: Some(0x10000),
                ..opts()
            },
        );
        assert_eq!(
            err.expect_err("mode").to_string(),
            "invalid mode. expected: 0 <= 65536 <= 65535"
        );
        let conflict = EntryOptions {
            compress: Some(true),
            compression_level: Some(0),
            ..opts()
        };
        let err = writer
            .add_buffer("n", b"x", &conflict)
            .expect_err("conflict");
        assert_eq!(
            err.to_string(),
            "conflicting settings for compress and compressionLevel"
        );
        let err = writer.add_empty_directory(
            "d",
            &EntryOptions {
                compress: Some(false),
                ..opts()
            },
        );
        assert_eq!(
            err.expect_err("dir compress").to_string(),
            "options.compress not allowed"
        );
        let mut reader: &[u8] = b"abc";
        let err = writer
            .add_reader("s", &mut reader, Some(5), &opts())
            .expect_err("size");
        assert_eq!(
            err.to_string(),
            "file data stream has unexpected number of bytes"
        );
        let err = ZipWriter::new(Vec::new()).finish_with(&EndOptions {
            comment: Some("a PK\u{5}\u{6} b".into()),
            force_zip64: false,
        });
        assert!(
            err.is_err(),
            "the comment may not contain the end record signature"
        );
    }

    #[test]
    fn backslashes_in_writer_names_become_slashes() {
        let mut writer = ZipWriter::new(Vec::new());
        writer.add_buffer("a\\b.txt", b"x", &stored()).expect("add");
        let mut archive =
            ZipArchive::from_bytes(writer.finish().expect("finish"), &ZipOptions::default())
                .expect("open");
        assert_eq!(archive.entries().expect("entries")[0].file_name, "a/b.txt");
    }

    #[test]
    fn reader_reads_a_yazl_archive_with_a_zlib_deflated_entry() {
        let bytes = hex_decode(YAZL_READ_ZIP).expect("hex");
        let mut archive = ZipArchive::from_bytes(bytes, &ZipOptions::default()).expect("open");
        assert_eq!(archive.entry_count(), 3);
        assert_eq!(archive.comment(), "");
        let z = archive.next_entry().expect("z").expect("present");
        assert_eq!(
            (
                z.file_name.as_str(),
                z.compression_method,
                z.crc32,
                z.compressed_size,
                z.uncompressed_size
            ),
            ("z.txt", 8, 1_503_326_296, 6, 200)
        );
        assert_eq!(z.general_purpose_bit_flag, 0x800);
        assert_eq!((z.version_made_by, z.version_needed_to_extract), (831, 20));
        assert_eq!(z.external_file_attributes, 2_176_057_344);
        assert_eq!(z.unix_mode(), 0o100_664);
        assert_eq!(z.last_mod_unix_secs(ZipTimezone::Utc), WHEN);
        assert_eq!(
            z.extra_fields,
            vec![ExtraField {
                id: 0x5455,
                data: hex_decode("03f469e75e").expect("hex")
            }]
        );
        assert_eq!(
            archive.read_entry(&z, 1000).expect("inflate"),
            vec![b'a'; 200]
        );
        let hello = archive.next_entry().expect("hello").expect("present");
        assert_eq!(
            archive.read_entry(&hello, 1000).expect("read"),
            b"hello world"
        );
        assert_eq!(hello.unix_mode(), 0o100_644);
        let dir = archive.next_entry().expect("dir").expect("present");
        assert!(dir.is_directory());
        assert_eq!((dir.unix_file_type(), dir.compressed_size), (0o040_000, 0));
        assert!(archive.next_entry().expect("end").is_none());
    }

    /// Builds an archive of stored or deflated entries by hand, like the probe script does.
    struct Raw<'a> {
        name: &'a [u8],
        data: &'a [u8],
        method: u16,
        flags: u16,
        attrs: u32,
        extra: Vec<u8>,
        usize_override: Option<u32>,
        csize_override: Option<u32>,
        crc_override: Option<u32>,
    }

    impl<'a> Raw<'a> {
        fn new(name: &'a str, data: &'a str) -> Raw<'a> {
            Raw {
                name: name.as_bytes(),
                data: data.as_bytes(),
                method: 0,
                flags: 0,
                attrs: 0,
                extra: Vec::new(),
                usize_override: None,
                csize_override: None,
                crc_override: None,
            }
        }
    }

    fn raw_zip(entries: &[Raw<'_>], comment: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let payload = if entry.method == 8 {
                miniz_oxide::deflate::compress_to_vec(entry.data, 6)
            } else {
                entry.data.to_vec()
            };
            let crc = entry.crc_override.unwrap_or_else(|| crc32(entry.data));
            let csize = entry.csize_override.unwrap_or(payload.len() as u32);
            let usize_ = entry.usize_override.unwrap_or(entry.data.len() as u32);
            let offset = out.len() as u32;
            out.extend_from_slice(&SIG_LOCAL.to_le_bytes());
            for word in [20u16, entry.flags, entry.method, 0, 0x21] {
                out.extend_from_slice(&word.to_le_bytes());
            }
            for dword in [crc, csize, usize_] {
                out.extend_from_slice(&dword.to_le_bytes());
            }
            out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(entry.name);
            out.extend_from_slice(&payload);
            central.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
            for word in [(3u16 << 8) | 20, 20, entry.flags, entry.method, 0, 0x21] {
                central.extend_from_slice(&word.to_le_bytes());
            }
            for dword in [crc, csize, usize_] {
                central.extend_from_slice(&dword.to_le_bytes());
            }
            central.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&(entry.extra.len() as u16).to_le_bytes());
            for word in [0u16, 0, 0] {
                central.extend_from_slice(&word.to_le_bytes());
            }
            central.extend_from_slice(&entry.attrs.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(entry.name);
            central.extend_from_slice(&entry.extra);
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&SIG_EOCDR.to_le_bytes());
        for word in [0u16, 0, entries.len() as u16, entries.len() as u16] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        out.extend_from_slice(comment.as_bytes());
        out
    }

    /// The first thing that goes wrong, or the entries' names and data, like the probe's output.
    /// The name of each entry and its data or the error text of reading it.
    type Outcomes = Vec<(String, Result<Vec<u8>, String>)>;

    fn run(bytes: Vec<u8>, options: &ZipOptions) -> Result<Outcomes, String> {
        let mut archive = ZipArchive::from_bytes(bytes, options).map_err(|e| e.to_string())?;
        let mut seen = Vec::new();
        loop {
            match archive.next_entry() {
                Ok(Some(entry)) => {
                    let data = archive
                        .read_entry(&entry, 1 << 20)
                        .map_err(|e| e.to_string());
                    seen.push((entry.file_name.clone(), data));
                }
                Ok(None) => return Ok(seen),
                Err(err) => return Err(err.to_string()),
            }
        }
    }

    fn first_error(bytes: Vec<u8>, options: &ZipOptions) -> String {
        run(bytes, options).expect_err("expected a central directory error")
    }

    fn entry_error(bytes: Vec<u8>) -> String {
        let seen = run(bytes, &ZipOptions::default()).expect("entries parse");
        seen.into_iter()
            .find_map(|(_, data)| data.err())
            .expect("an entry error")
    }

    #[test]
    fn reader_reports_the_messages_of_yauzl_for_broken_archives() {
        // Every message below was printed by lanes/f11/probe-zip.mjs (the "errors" section).
        let not_found = "End of central directory record signature not found. Either not a zip \
                         file, or file is truncated.";
        let options = ZipOptions::default();
        assert_eq!(first_error(Vec::new(), &options), not_found);
        assert_eq!(
            first_error(
                b"this is not a zip file at all, no signature".to_vec(),
                &options
            ),
            not_found
        );
        let good = raw_zip(&[Raw::new("a.txt", "hello")], "");
        assert_eq!(
            first_error(good[..good.len() - 3].to_vec(), &options),
            not_found
        );
        let mut trailing = good.clone();
        trailing.extend_from_slice(b"junk");
        assert_eq!(
            first_error(trailing, &options),
            "Invalid comment length. Expected: 4. Found: 0. Are there extra bytes at the end of the file? \
             Or is the end of central dir signature `PK\u{263a}\u{263b}` in the comment?"
        );
        let mut bad_extra = Raw::new("x.txt", "x");
        bad_extra.extra = hex_decode("0a00ff00").expect("hex");
        assert_eq!(
            first_error(raw_zip(&[bad_extra], ""), &options),
            "extra field length exceeds extra field buffer size"
        );
        let mut strong = Raw::new("e.txt", "x");
        strong.flags = 0x40;
        assert_eq!(
            first_error(raw_zip(&[strong], ""), &options),
            "strong encryption is not supported"
        );
        let mut mismatch = Raw::new("m.txt", "hello");
        mismatch.usize_override = Some(4);
        assert_eq!(
            first_error(raw_zip(&[mismatch], ""), &options),
            "compressed/uncompressed size mismatch for stored file: 5 != 4"
        );
    }

    #[test]
    fn reader_rejects_zip_slip_names_with_the_messages_of_yauzl() {
        let options = ZipOptions::default();
        let strict = ZipOptions {
            strict_file_names: true,
            ..options
        };
        let one = |name: &str, options: &ZipOptions| {
            first_error(raw_zip(&[Raw::new(name, "x")], ""), options)
        };
        assert_eq!(
            one("../evil.txt", &options),
            "invalid relative path: ../evil.txt"
        );
        assert_eq!(
            one("a/../../evil.txt", &options),
            "invalid relative path: a/../../evil.txt"
        );
        assert_eq!(one("/etc/passwd", &options), "absolute path: /etc/passwd");
        assert_eq!(
            one("C:\\win\\x.txt", &options),
            "absolute path: C:/win/x.txt"
        );
        assert_eq!(
            one("C:\\win\\x.txt", &strict),
            "invalid characters in fileName: C:\\win\\x.txt"
        );
        assert_eq!(one("C:/x.txt", &options), "absolute path: C:/x.txt");
        assert_eq!(one("C:/x.txt", &strict), "absolute path: C:/x.txt");
        assert_eq!(
            one("a\\..\\b.txt", &options),
            "invalid relative path: a/../b.txt"
        );
        assert_eq!(
            one("a\\..\\b.txt", &strict),
            "invalid characters in fileName: a\\..\\b.txt"
        );
        assert_eq!(
            one("a\\b.txt", &strict),
            "invalid characters in fileName: a\\b.txt"
        );
        let seen = run(raw_zip(&[Raw::new("a\\b.txt", "x")], ""), &options).expect("lenient");
        assert_eq!(seen[0].0, "a/b.txt");
        // An error stops the walk.
        let mut archive = ZipArchive::from_bytes(
            raw_zip(&[Raw::new("../x", "x"), Raw::new("ok", "x")], ""),
            &options,
        )
        .expect("open");
        assert!(archive.next_entry().is_err());
        assert!(archive.next_entry().is_err());
    }

    #[test]
    fn reader_reports_entry_stream_errors_like_yauzl() {
        let mut deflated = Raw::new("d.txt", "hello hello hello hello");
        deflated.method = 8;
        let seen = run(raw_zip(&[deflated], ""), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].1.as_deref(), Ok(&b"hello hello hello hello"[..]));
        let mut too_big = Raw::new("d.txt", "hello hello hello hello");
        too_big.method = 8;
        too_big.usize_override = Some(99);
        assert_eq!(
            entry_error(raw_zip(&[too_big], "")),
            "not enough bytes in the stream. expected 99. got only 23"
        );
        let mut too_small = Raw::new("d.txt", "hello hello hello hello");
        too_small.method = 8;
        too_small.usize_override = Some(5);
        assert_eq!(
            entry_error(raw_zip(&[too_small], "")),
            "too many bytes in the stream. expected 5. got at least 23"
        );
        let mut unsupported = Raw::new("u.txt", "x");
        unsupported.method = 12;
        assert_eq!(
            entry_error(raw_zip(&[unsupported], "")),
            "unsupported compression method: 12"
        );
        let mut encrypted = Raw::new("e.txt", "x");
        encrypted.flags = 1;
        encrypted.csize_override = Some(13);
        assert_eq!(
            entry_error(raw_zip(&[encrypted], "")),
            "entry is encrypted, and options.decodeFileData !== false"
        );
        // Sizes are not checked when validateEntrySizes is off.
        let mut lenient = Raw::new("d.txt", "hello hello hello hello");
        lenient.method = 8;
        lenient.usize_override = Some(5);
        let options = ZipOptions {
            validate_entry_sizes: false,
            ..ZipOptions::default()
        };
        let seen = run(raw_zip(&[lenient], ""), &options).expect("parse");
        assert_eq!(seen[0].1.as_deref(), Ok(&b"hello hello hello hello"[..]));
    }

    #[test]
    fn crc_is_only_checked_when_asked_like_yauzl_does_not() {
        let mut entry = Raw::new("c.txt", "hello");
        entry.crc_override = Some(0x1234_5678);
        let bytes = raw_zip(&[entry], "");
        let seen = run(bytes.clone(), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].1.as_deref(), Ok(&b"hello"[..]));
        let verify = ZipOptions {
            verify_crc32: true,
            ..ZipOptions::default()
        };
        let seen = run(bytes, &verify).expect("parse");
        assert_eq!(
            seen[0].1.as_ref().expect_err("crc must be checked"),
            "crc32 mismatch: expected 0x12345678, got 0x3610a686"
        );
    }

    #[test]
    fn names_decode_like_yauzl_cp437_utf8_and_comments() {
        let mut cp437 = Raw::new("", "x");
        cp437.name = &[0x82, b'.', b't', b'x', b't'];
        let seen = run(raw_zip(&[cp437], ""), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].0, "\u{e9}.txt");
        let mut utf8 = Raw::new("caf\u{e9}.txt", "x");
        utf8.flags = 0x800;
        let seen = run(raw_zip(&[utf8], ""), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].0, "caf\u{e9}.txt");
        let archive = ZipArchive::from_bytes(
            raw_zip(&[Raw::new("a", "x")], "hi there"),
            &ZipOptions::default(),
        )
        .expect("open");
        assert_eq!(archive.comment(), "hi there");
        assert_eq!(CP437.chars().count(), 256);
        assert_eq!(
            decode_cp437(&[0x01, 0x7f, 0xe1, 0xff]),
            "\u{263a}\u{2302}\u{df}\u{a0}"
        );
        assert_eq!(encode_cp437("caf\u{e9}").expect("encodable"), b"caf\x82");
        assert!(encode_cp437("\u{2713}").is_err());
    }

    #[test]
    fn the_unicode_path_extra_field_overrides_the_name_only_when_its_crc_matches() {
        let name = b"nom.txt";
        let unicode = "n\u{f6}m.txt";
        let build = |crc: u32| {
            let mut field = vec![1u8];
            field.extend_from_slice(&crc.to_le_bytes());
            field.extend_from_slice(unicode.as_bytes());
            let mut extra = Vec::new();
            extra.extend_from_slice(&EXTRA_UNICODE_PATH.to_le_bytes());
            extra.extend_from_slice(&(field.len() as u16).to_le_bytes());
            extra.extend_from_slice(&field);
            let mut entry = Raw::new("", "x");
            entry.name = name;
            entry.extra = extra;
            raw_zip(&[entry], "")
        };
        let seen = run(build(crc32(name)), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].0, unicode);
        let seen = run(build(crc32(name) ^ 1), &ZipOptions::default()).expect("parse");
        assert_eq!(seen[0].0, "nom.txt");
    }

    #[test]
    fn dos_times_round_trip_in_utc_and_clamp() {
        let last_dos_second = days_from_civil(2107, 12, 31) * 86_400 + 23 * 3600 + 59 * 60 + 58;
        for secs in [WHEN, 315_532_800, last_dos_second, 1_000_000_000] {
            let (date, time) = dos_date_time(secs, ZipTimezone::Utc);
            let back = unix_from_dos(date, time, ZipTimezone::Utc);
            assert!(back == secs || back == secs - 1, "{secs} -> {back}");
        }
        assert_eq!(dos_date_time(0, ZipTimezone::Utc), (0x0021, 0));
        assert_eq!(
            dos_date_time(i64::MAX / 4, ZipTimezone::Utc),
            (0xff9f, 0xbf7d)
        );
        assert_eq!(dos_date_time(WHEN, ZipTimezone::Utc), (0x50cf, 0x63d6));
        assert_eq!(days_from_civil(2020, 6, 15), 18_428);
        assert_eq!(civil_from_days(18_428), (2020, 6, 15));
        // Whatever the zone of the machine, 12:30 UTC on 15 June 2020 is still in 2020.
        let (date, _) = dos_date_time(WHEN, ZipTimezone::Local);
        assert_eq!(date >> 9, 40);
    }

    #[test]
    fn deflate_round_trips_through_the_writer_and_reader_for_many_sizes() {
        let mut data = Vec::new();
        let mut state = 0x1234_5678u32;
        for index in 0..300_000u32 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            data.push(if index % 7 < 4 {
                b'a' + (state >> 28) as u8
            } else {
                (state >> 20) as u8
            });
        }
        let mut writer = ZipWriter::new(Vec::new());
        for (index, len) in [0usize, 1, 100, 65_535, 65_536, 65_537, 300_000]
            .into_iter()
            .enumerate()
        {
            let name = format!("f{index}.bin");
            writer
                .add_buffer(&name, &data[..len], &opts())
                .expect("buffer");
            let mut source = &data[..len];
            writer
                .add_reader(
                    &format!("s{index}.bin"),
                    &mut source,
                    Some(len as u64),
                    &opts(),
                )
                .expect("stream");
        }
        let bytes = writer.finish().expect("finish");
        let options = ZipOptions {
            verify_crc32: true,
            ..ZipOptions::default()
        };
        let mut archive = ZipArchive::from_bytes(bytes, &options).expect("open");
        let mut count = 0;
        while let Some(entry) = archive.next_entry().expect("entry") {
            let index: usize = entry.file_name[1..entry.file_name.find('.').expect("dot")]
                .parse()
                .expect("n");
            let len = [0usize, 1, 100, 65_535, 65_536, 65_537, 300_000][index];
            assert_eq!(
                archive.read_entry(&entry, 1 << 20).expect("read"),
                &data[..len],
                "{}",
                entry.file_name
            );
            count += 1;
        }
        assert_eq!(count, 14);
    }

    #[test]
    fn entry_reader_streams_in_small_chunks_and_enforces_limits() {
        let data = vec![b'q'; 10_000];
        let mut writer = ZipWriter::new(Vec::new());
        writer.add_buffer("q.txt", &data, &opts()).expect("add");
        let bytes = writer.finish().expect("finish");
        let mut archive = ZipArchive::from_bytes(bytes, &ZipOptions::default()).expect("open");
        let entry = archive.next_entry().expect("entry").expect("present");
        let mut reader = archive.open_entry(&entry).expect("open entry");
        let mut collected = Vec::new();
        let mut chunk = [0u8; 7];
        loop {
            let n = reader.read(&mut chunk).expect("read");
            if n == 0 {
                break;
            }
            collected.extend_from_slice(&chunk[..n]);
        }
        assert_eq!(collected, data);
        let err = archive.read_entry(&entry, 9_999).expect_err("limit");
        assert!(matches!(err, ZipError::EntryTooLarge { .. }));
        assert_eq!(
            err.to_string(),
            "Plugin zip entry exceeds single file limit: q.txt"
        );
    }

    #[test]
    fn entry_paths_are_normalised_like_the_plugin_extractor() {
        assert_eq!(normalize_entry_path("a/b/c.txt").expect("ok"), "a/b/c.txt");
        assert_eq!(normalize_entry_path("a/b/").expect("ok"), "a/b");
        assert!(normalize_entry_path("a//b//").is_err());
        for bad in [
            "",
            "/",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a/./b",
            "a//b",
            "a\\b",
            "C:/x",
            "c:",
            "a\0b",
            "./a",
        ] {
            let err = normalize_entry_path(bad).expect_err(bad);
            assert_eq!(err.to_string(), format!("Unsafe plugin zip path: {bad}"));
        }
        let root = Path::new("/rootdir/x");
        assert_eq!(
            resolve_within(root, "a/b").expect("ok"),
            Path::new("/rootdir/x/a/b")
        );
        assert!(resolve_within(root, "../b").is_err());
    }

    fn sample_archive() -> Vec<u8> {
        let mut writer = ZipWriter::new(Vec::new());
        writer.add_empty_directory("pkg", &opts()).expect("dir");
        writer
            .add_buffer("pkg/.zcode-plugin/plugin.json", b"{}", &opts())
            .expect("manifest");
        writer
            .add_buffer("pkg/src/main.rs", b"fn main() {}\n", &stored())
            .expect("main");
        writer
            .add_buffer("other.txt", b"o", &opts())
            .expect("other");
        writer.finish().expect("finish")
    }

    #[test]
    fn extraction_writes_files_and_reports_top_level_segments() {
        let scratch = Scratch::new("zip-extract");
        let dest = scratch.path().join("out");
        let mut archive =
            ZipArchive::from_bytes(sample_archive(), &ZipOptions::default()).expect("open");
        let report = archive
            .extract_to_dir(&dest, &ExtractOptions::default(), &CancelToken::new())
            .expect("extract");
        assert_eq!(
            report.top_level_segments,
            vec!["pkg".to_string(), "other.txt".to_string()]
        );
        assert_eq!((report.files, report.directories, report.bytes), (3, 1, 16));
        assert_eq!(
            fs::read(dest.join("pkg/src/main.rs")).expect("read"),
            b"fn main() {}\n"
        );
        assert_eq!(
            fs::read(dest.join("pkg/.zcode-plugin/plugin.json")).expect("read"),
            b"{}"
        );
    }

    #[test]
    fn extraction_enforces_the_limits_of_the_plugin_extractor() {
        let scratch = Scratch::new("zip-limits");
        let cancel = CancelToken::new();
        let extract = |limits: ExtractLimits, name: &str| {
            let mut archive =
                ZipArchive::from_bytes(sample_archive(), &ZipOptions::default()).expect("open");
            let options = ExtractOptions {
                limits,
                ..ExtractOptions::default()
            };
            archive.extract_to_dir(&scratch.path().join(name), &options, &cancel)
        };
        let base = ExtractLimits::default();
        let err = extract(
            ExtractLimits {
                max_entries: 2,
                ..base
            },
            "a",
        )
        .expect_err("entries");
        assert_eq!(err.to_string(), "Plugin zip has too many entries: 3/2");
        let err = extract(
            ExtractLimits {
                max_entry_bytes: 12,
                ..base
            },
            "b",
        )
        .expect_err("single");
        assert_eq!(
            err.to_string(),
            "Plugin zip entry exceeds single file limit: pkg/src/main.rs"
        );
        let err = extract(
            ExtractLimits {
                max_total_bytes: 10,
                ..base
            },
            "c",
        )
        .expect_err("total");
        assert_eq!(
            err.to_string(),
            "Plugin zip extracted content exceeds limit: 15/10"
        );
    }

    #[test]
    fn extraction_refuses_symlinks_encrypted_entries_and_special_files() {
        let scratch = Scratch::new("zip-refuse");
        let cancel = CancelToken::new();
        let run_one = |entry: Raw<'_>, name: &str| {
            let mut archive = ZipArchive::from_bytes(raw_zip(&[entry], ""), &ZipOptions::default())
                .expect("open");
            archive
                .extract_to_dir(
                    &scratch.path().join(name),
                    &ExtractOptions::default(),
                    &cancel,
                )
                .expect_err("refused")
                .to_string()
        };
        let mut link = Raw::new("l", "target");
        link.attrs = 0o120_777 << 16;
        assert_eq!(
            run_one(link, "a"),
            "Plugin zip entry symlinks are not supported: l"
        );
        let mut fifo = Raw::new("p", "");
        fifo.attrs = 0o010_644 << 16;
        assert_eq!(run_one(fifo, "b"), "Unsupported plugin zip entry type: p");
        let mut secret = Raw::new("s", "x");
        secret.flags = 1;
        secret.csize_override = Some(13);
        assert_eq!(
            run_one(secret, "c"),
            "Encrypted plugin zip entries are not supported: s"
        );
        let slip = Raw::new("a/./b", "x");
        assert_eq!(run_one(slip, "d"), "Unsafe plugin zip path: a/./b");
        let dup = raw_zip(&[Raw::new("same", "1"), Raw::new("same", "2")], "");
        let options = ExtractOptions {
            reject_duplicates: true,
            ..ExtractOptions::default()
        };
        let mut archive = ZipArchive::from_bytes(dup, &ZipOptions::default()).expect("open");
        let err = archive
            .extract_to_dir(&scratch.path().join("e"), &options, &cancel)
            .expect_err("dup");
        assert_eq!(
            err.to_string(),
            "Component archive contains duplicate entry: same"
        );
    }

    #[test]
    fn extraction_honours_cancellation_overwrite_and_file_mode() {
        let scratch = Scratch::new("zip-cancel");
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::User);
        let mut archive =
            ZipArchive::from_bytes(sample_archive(), &ZipOptions::default()).expect("open");
        let err = archive
            .extract_to_dir(
                &scratch.path().join("x"),
                &ExtractOptions::default(),
                &cancel,
            )
            .expect_err("cancelled");
        assert!(err.is_cancelled());
        let dest = scratch.path().join("y");
        let live = CancelToken::new();
        let options = ExtractOptions {
            file_mode: Some(0o600),
            ..ExtractOptions::default()
        };
        let mut archive =
            ZipArchive::from_bytes(sample_archive(), &ZipOptions::default()).expect("open");
        archive
            .extract_to_dir(&dest, &options, &live)
            .expect("first");
        assert_eq!(
            fs::metadata(dest.join("other.txt")).expect("meta").mode() & 0o777,
            0o600
        );
        let mut archive =
            ZipArchive::from_bytes(sample_archive(), &ZipOptions::default()).expect("open");
        let no_overwrite = ExtractOptions {
            overwrite: false,
            ..options
        };
        let err = archive
            .extract_to_dir(&dest, &no_overwrite, &live)
            .expect_err("exists");
        assert!(matches!(err, ZipError::Io(_)));
    }

    #[test]
    fn archives_round_trip_through_files_with_add_file() {
        let scratch = Scratch::new("zip-files");
        let source = scratch.path().join("note.txt");
        fs::write(&source, "from disk\n").expect("write");
        fs::set_permissions(&source, fs::Permissions::from_mode(0o640)).expect("chmod");
        let archive_path = scratch.path().join("out.zip");
        let mut writer = ZipWriter::new(File::create(&archive_path).expect("create"));
        writer
            .add_file(&source, "logs/note.txt", &EntryOptions::default())
            .expect("add");
        let err = writer
            .add_file(scratch.path(), "dir", &EntryOptions::default())
            .expect_err("dir");
        assert!(err.to_string().starts_with("not a file: "));
        writer.finish().expect("finish");
        let mut archive = ZipArchive::open(&archive_path, &ZipOptions::default()).expect("open");
        let entry = archive.next_entry().expect("entry").expect("present");
        assert_eq!(entry.file_name, "logs/note.txt");
        assert_eq!(entry.unix_mode() & 0o777, 0o640);
        assert_eq!(
            archive.read_entry(&entry, 100).expect("read"),
            b"from disk\n"
        );
        let from_meta = fs::metadata(&source).expect("meta").mtime();
        assert_eq!(entry.last_mod_unix_secs(ZipTimezone::Local), from_meta);
    }
}

//! Base64 (standard and URL-safe, padded and unpadded), hex and CRC-32 (IEEE 802.3).
//!
//! Replaces the parts of Node's `Buffer` (`toString("base64" | "base64url" | "hex")`,
//! `Buffer.from(text, "base64" | "base64url" | "hex")`) and of `buffer-crc32` that ZCodium uses.
//! Everything is hand-written. The lenient decoders reproduce what `Buffer.from` does with
//! malformed text (observed under bun, vectors pinned in the tests below): they never fail, skip
//! characters outside the alphabet and stop at the first `=` (base64) or at the first bad digit
//! pair (hex). The strict decoders return a [`CodecError`] instead.

use std::fmt;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

/// Which 64-character alphabet a base64 text uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alphabet {
    /// RFC 4648 section 4: `+` and `/`.
    Standard,
    /// RFC 4648 section 5: `-` and `_`.
    UrlSafe,
}

/// Whether a strict base64 decoder wants, forbids or tolerates `=` padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Padding {
    /// The text length must be a multiple of four, padded with `=`.
    Required,
    /// No `=` at all.
    Forbidden,
    /// Either form.
    Optional,
}

/// Why a strict decoder rejected its input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// A character outside the alphabet, at this byte offset.
    InvalidChar {
        /// Byte offset of the offending character.
        offset: usize,
    },
    /// The length is impossible for the encoding (one leftover base64 digit, odd hex length).
    InvalidLength,
    /// Padding is missing, present where forbidden, or malformed.
    InvalidPadding,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodecError::InvalidChar { offset } => write!(f, "invalid character at offset {offset}"),
            CodecError::InvalidLength => f.write_str("invalid length"),
            CodecError::InvalidPadding => f.write_str("invalid padding"),
        }
    }
}

impl std::error::Error for CodecError {}

const STANDARD_DIGITS: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SAFE_DIGITS: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

impl Alphabet {
    fn digits(self) -> &'static [u8; 64] {
        match self {
            Alphabet::Standard => STANDARD_DIGITS,
            Alphabet::UrlSafe => URL_SAFE_DIGITS,
        }
    }

    /// The 6-bit value of `byte` in this alphabet, or `None`.
    fn value_of(self, byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' if self == Alphabet::Standard => Some(62),
            b'/' if self == Alphabet::Standard => Some(63),
            b'-' if self == Alphabet::UrlSafe => Some(62),
            b'_' if self == Alphabet::UrlSafe => Some(63),
            _ => None,
        }
    }
}

/// Length of the padded base64 text for `byte_len` bytes: `ceil(n / 3) * 4` (the budget formula
/// of the image adapter).
pub fn base64_encoded_len(byte_len: usize) -> usize {
    byte_len.div_ceil(3) * 4
}

/// Encodes `bytes` with the given alphabet, with or without `=` padding.
pub fn base64_encode_with(bytes: &[u8], alphabet: Alphabet, padded: bool) -> String {
    let digits = alphabet.digits();
    let mut out = String::with_capacity(base64_encoded_len(bytes.len()));
    let push = |out: &mut String, index: u32| out.push(char::from(digits[(index & 63) as usize]));
    let (chunks, remainder) = bytes.as_chunks::<3>();
    for chunk in chunks {
        let n = u32::from(chunk[0]) << 16 | u32::from(chunk[1]) << 8 | u32::from(chunk[2]);
        push(&mut out, n >> 18);
        push(&mut out, n >> 12);
        push(&mut out, n >> 6);
        push(&mut out, n);
    }
    match *remainder {
        [a] => {
            let n = u32::from(a) << 16;
            push(&mut out, n >> 18);
            push(&mut out, n >> 12);
            if padded {
                out.push_str("==");
            }
        }
        [a, b] => {
            let n = u32::from(a) << 16 | u32::from(b) << 8;
            push(&mut out, n >> 18);
            push(&mut out, n >> 12);
            push(&mut out, n >> 6);
            if padded {
                out.push('=');
            }
        }
        _ => {}
    }
    out
}

/// Standard padded base64: `Buffer.toString("base64")`.
pub fn base64_encode(bytes: &[u8]) -> String {
    base64_encode_with(bytes, Alphabet::Standard, true)
}

/// URL-safe base64 without padding: `Buffer.toString("base64url")`.
pub fn base64url_encode(bytes: &[u8]) -> String {
    base64_encode_with(bytes, Alphabet::UrlSafe, false)
}

/// Decodes like `Buffer.from(text, "base64")` (and `"base64url"`, which is the same decoder):
/// both alphabets are accepted at once, characters outside them (whitespace, newlines,
/// non-ASCII) are skipped, the first `=` ends the data, and bits left over after the last
/// whole byte are dropped. Never fails.
pub fn base64_decode_lenient(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'=' => break,
            b'-' => 62,
            b'_' => 63,
            other => match Alphabet::Standard.value_of(other) {
                Some(value) => value,
                None => continue,
            },
        };
        acc = acc << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Strict RFC 4648 decoding. Rejects characters outside `alphabet`, whitespace, a length of
/// `4k + 1`, data after `=`, and padding that contradicts `padding`. Like `atob`, it does not
/// require the unused trailing bits of the last digit to be zero.
pub fn base64_decode_strict(
    text: &str,
    alphabet: Alphabet,
    padding: Padding,
) -> Result<Vec<u8>, CodecError> {
    let bytes = text.as_bytes();
    let data_len = bytes.iter().position(|&b| b == b'=').unwrap_or(bytes.len());
    let pad = &bytes[data_len..];
    if pad.iter().any(|&b| b != b'=') {
        let offset = data_len + pad.iter().position(|&b| b != b'=').unwrap_or(0);
        return Err(CodecError::InvalidChar { offset });
    }
    if let Some(offset) = bytes[..data_len]
        .iter()
        .position(|&b| alphabet.value_of(b).is_none())
    {
        return Err(CodecError::InvalidChar { offset });
    }
    if data_len % 4 == 1 {
        return Err(CodecError::InvalidLength);
    }
    let expected_pad = (4 - data_len % 4) % 4;
    match padding {
        Padding::Forbidden if !pad.is_empty() => return Err(CodecError::InvalidPadding),
        Padding::Required if pad.len() != expected_pad => return Err(CodecError::InvalidPadding),
        Padding::Optional if !pad.is_empty() && pad.len() != expected_pad => {
            return Err(CodecError::InvalidPadding);
        }
        _ => {}
    }
    let mut out = Vec::with_capacity(data_len / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for (offset, &byte) in bytes[..data_len].iter().enumerate() {
        let value = alphabet
            .value_of(byte)
            .ok_or(CodecError::InvalidChar { offset })?;
        acc = acc << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// The check ZCodium applies to a base64 payload of a data URL
/// (`/^[A-Za-z0-9+/]+={0,2}$/` and a length that is not `4k + 1`).
pub fn is_valid_base64_payload(text: &str) -> bool {
    let bytes = text.as_bytes();
    let data_len = bytes.iter().position(|&b| b == b'=').unwrap_or(bytes.len());
    let pad_len = bytes.len() - data_len;
    data_len > 0
        && pad_len <= 2
        && bytes[data_len..].iter().all(|&b| b == b'=')
        && bytes[..data_len]
            .iter()
            .all(|&b| Alphabet::Standard.value_of(b).is_some())
        && bytes.len() % 4 != 1
}

const LOWER_HEX: &[u8; 16] = b"0123456789abcdef";
const UPPER_HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Lower-case hex: `Buffer.toString("hex")`.
pub fn hex_encode(bytes: &[u8]) -> String {
    hex_with(bytes, LOWER_HEX)
}

/// Upper-case hex.
pub fn hex_encode_upper(bytes: &[u8]) -> String {
    hex_with(bytes, UPPER_HEX)
}

fn hex_with(bytes: &[u8], digits: &[u8; 16]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(digits[usize::from(byte >> 4)]));
        out.push(char::from(digits[usize::from(byte & 15)]));
    }
    out
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Strict hex decoding (either case); an odd length or a non-hex character is an error.
pub fn hex_decode(text: &str) -> Result<Vec<u8>, CodecError> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(CodecError::InvalidLength);
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let high = hex_digit(pair[0]).ok_or(CodecError::InvalidChar { offset: index * 2 })?;
        let low = hex_digit(pair[1]).ok_or(CodecError::InvalidChar {
            offset: index * 2 + 1,
        })?;
        out.push(high << 4 | low);
    }
    Ok(out)
}

/// Decodes like `Buffer.from(text, "hex")`: stops at the first pair that is not two hex digits
/// and ignores one trailing digit. Never fails.
pub fn hex_decode_lenient(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().as_chunks::<2>().0 {
        match (hex_digit(pair[0]), hex_digit(pair[1])) {
            (Some(high), Some(low)) => out.push(high << 4 | low),
            _ => break,
        }
    }
    out
}

const CRC_POLY: u32 = 0xEDB8_8320;

/// Eight 256-entry tables for slice-by-8 CRC-32, built at compile time.
const CRC_TABLES: [[u32; 256]; 8] = build_crc_tables();

const fn build_crc_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0u32; 256]; 8];
    let mut n = 0;
    while n < 256 {
        let mut crc = n as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ CRC_POLY
            } else {
                crc >> 1
            };
            bit += 1;
        }
        tables[0][n] = crc;
        n += 1;
    }
    let mut n = 0;
    while n < 256 {
        let mut crc = tables[0][n];
        let mut t = 1;
        while t < 8 {
            crc = tables[0][(crc & 0xff) as usize] ^ (crc >> 8);
            tables[t][n] = crc;
            t += 1;
        }
        n += 1;
    }
    tables
}

/// Incremental CRC-32 (IEEE 802.3, the zip and PNG checksum), identical to `buffer-crc32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crc32 {
    state: u32,
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    /// A fresh checksum (the CRC of the empty input is 0).
    pub fn new() -> Self {
        Crc32 { state: 0xFFFF_FFFF }
    }

    /// Continues from a finished checksum, so `Crc32::resume(crc32(a)).update(b)` equals
    /// `crc32(a ++ b)` (the `previous` argument of `buffer-crc32`).
    pub fn resume(previous: u32) -> Self {
        Crc32 { state: !previous }
    }

    /// Feeds bytes.
    pub fn update(&mut self, bytes: &[u8]) {
        let mut crc = self.state;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let lo = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ crc;
            let hi = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            crc = CRC_TABLES[7][(lo & 0xff) as usize]
                ^ CRC_TABLES[6][((lo >> 8) & 0xff) as usize]
                ^ CRC_TABLES[5][((lo >> 16) & 0xff) as usize]
                ^ CRC_TABLES[4][(lo >> 24) as usize]
                ^ CRC_TABLES[3][(hi & 0xff) as usize]
                ^ CRC_TABLES[2][((hi >> 8) & 0xff) as usize]
                ^ CRC_TABLES[1][((hi >> 16) & 0xff) as usize]
                ^ CRC_TABLES[0][(hi >> 24) as usize];
        }
        for &byte in remainder {
            crc = CRC_TABLES[0][((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
        }
        self.state = crc;
    }

    /// The checksum of everything fed so far (the value can keep being updated afterwards).
    pub fn finish(&self) -> u32 {
        !self.state
    }
}

/// CRC-32 of `bytes` in one call.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(bytes);
    crc.finish()
}

/// Why [`gunzip`] refused its input. No text holds a byte of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GunzipError {
    /// The input ends inside a member.
    UnexpectedEnd,
    /// A member does not begin with the two bytes of gzip.
    IncorrectHeader,
    /// A compression method other than deflate.
    UnknownMethod,
    /// A reserved bit of the header's flags is set.
    UnknownFlags,
    /// The header's own checksum is wrong.
    HeaderChecksum,
    /// The deflated data is damaged.
    InvalidData,
    /// The CRC-32 of the unpacked data is wrong.
    IncorrectChecksum,
    /// The size of the unpacked data is wrong.
    IncorrectLength,
    /// Something other than padding stands behind a zero byte after the last member.
    TrailingData,
    /// The unpacked data is larger than the caller allows.
    TooLarge {
        /// What the caller allows.
        max_output: usize,
    },
}

impl fmt::Display for GunzipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GunzipError::UnexpectedEnd => "unexpected end of file",
            GunzipError::IncorrectHeader => "incorrect header check",
            GunzipError::UnknownMethod => "unknown compression method",
            GunzipError::UnknownFlags => "unknown header flags set",
            GunzipError::HeaderChecksum => "header crc mismatch",
            GunzipError::InvalidData => "invalid deflate data",
            GunzipError::IncorrectChecksum => "incorrect data check",
            GunzipError::IncorrectLength => "incorrect length check",
            GunzipError::TrailingData => "data behind the padding of a gzip archive",
            GunzipError::TooLarge { max_output } => {
                return write!(f, "the unpacked data is larger than {max_output} bytes");
            }
        })
    }
}

impl std::error::Error for GunzipError {}

/// The first ten bytes that node writes (on Linux): deflate, no flags, no time, no level, Unix.
const GZIP_HEAD: [u8; 10] = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];

const GZIP_HEADER_CHECKSUM: u8 = 2;
const GZIP_EXTRA: u8 = 4;
const GZIP_NAME: u8 = 8;
const GZIP_COMMENT: u8 = 16;
const GZIP_RESERVED: u8 = 0xe0;

/// `zlib.gzip(bytes)` of node: one member at the default level 6. The head and the tail are
/// node's; the deflated bytes between them come from `miniz_oxide` and differ from zlib's.
///
/// Proven by the rows of lanes/t26/gzip_probe.out (node 26.15.0; 24.14.0, which the original
/// pins, is not measured), as [`gunzip`] is.
pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut packed = GZIP_HEAD.to_vec();
    packed.extend(miniz_oxide::deflate::compress_to_vec(bytes, 6));
    packed.extend(crc32(bytes).to_le_bytes());
    // The format keeps the size modulo 2 to the power of 32.
    packed.extend((bytes.len() as u32).to_le_bytes());
    packed
}

/// `zlib.gunzip(bytes, { maxOutputLength: max_output })` of node. An output of exactly
/// `max_output` bytes is allowed, and the limit holds for all members together.
///
/// The output grows as it is unpacked; the size that the input states is only compared at the end.
/// As in node, a next member is read behind the last one, and zeros there are padding.
///
/// Differences:
/// - RECORDED DEVIATION: anything but zeros behind such a zero is [`GunzipError::TrailingData`].
///   Node drops it without a word, a whole member too.
/// - Damaged deflate data has one text; zlib has several.
/// - Where the output is too large and its checksum is wrong as well, the limit is named; node can
///   name the checksum.
pub fn gunzip(bytes: &[u8], max_output: usize) -> Result<Vec<u8>, GunzipError> {
    let mut output = Vec::new();
    let mut inflater = Box::<DecompressorOxide>::default();
    let mut rest = bytes;
    loop {
        rest = &rest[gzip_head_len(rest)?..];
        let start = output.len();
        inflater.init();
        rest = &rest[inflate_onto(&mut inflater, rest, &mut output, max_output)?..];

        let (tail, behind) = rest
            .split_first_chunk::<8>()
            .ok_or(GunzipError::UnexpectedEnd)?;
        let [c0, c1, c2, c3, s0, s1, s2, s3] = *tail;
        let content = &output[start..];
        if u32::from_le_bytes([c0, c1, c2, c3]) != crc32(content) {
            return Err(GunzipError::IncorrectChecksum);
        }
        if u32::from_le_bytes([s0, s1, s2, s3]) != content.len() as u32 {
            return Err(GunzipError::IncorrectLength);
        }

        match behind.first() {
            None => return Ok(output),
            Some(0) if behind.iter().all(|byte| *byte == 0) => return Ok(output),
            Some(0) => return Err(GunzipError::TrailingData),
            Some(_) => rest = behind,
        }
    }
}

/// How many bytes the head of the member at the start of `bytes` takes.
fn gzip_head_len(bytes: &[u8]) -> Result<usize, GunzipError> {
    let end = GunzipError::UnexpectedEnd;
    if *bytes.get(..2).ok_or(end.clone())? != GZIP_HEAD[..2] {
        return Err(GunzipError::IncorrectHeader);
    }
    let [method, flags] = *bytes[2..].first_chunk::<2>().ok_or(end.clone())?;
    if method != GZIP_HEAD[2] {
        return Err(GunzipError::UnknownMethod);
    }
    if flags & GZIP_RESERVED != 0 {
        return Err(GunzipError::UnknownFlags);
    }

    let two_at = |at: usize| -> Result<u16, GunzipError> {
        let two = bytes.get(at..).and_then(|rest| rest.first_chunk::<2>());
        two.map(|two| u16::from_le_bytes(*two))
            .ok_or(GunzipError::UnexpectedEnd)
    };
    let mut at = GZIP_HEAD.len();
    if flags & GZIP_EXTRA != 0 {
        at += 2 + usize::from(two_at(at)?);
    }
    for text in [GZIP_NAME, GZIP_COMMENT] {
        if flags & text != 0 {
            let rest = bytes.get(at..).ok_or(end.clone())?;
            at += 1 + rest.iter().position(|byte| *byte == 0).ok_or(end.clone())?;
        }
    }
    if flags & GZIP_HEADER_CHECKSUM != 0 {
        // The low half of the CRC-32 of everything before it.
        if u32::from(two_at(at)?) != crc32(&bytes[..at]) & 0xffff {
            return Err(GunzipError::HeaderChecksum);
        }
        at += 2;
    }
    if at > bytes.len() {
        return Err(end);
    }
    Ok(at)
}

/// Inflates the deflate stream at the start of `input` onto `output`; answers how many bytes of
/// `input` it takes.
///
/// The stream gets the part of `output` behind what stands there, so that a copy from before its
/// own start is refused (row `distance`); miniz's stream interface lets such a copy through. That
/// part doubles as it fills, up to one byte above the limit: the byte that shows the excess.
fn inflate_onto(
    inflater: &mut DecompressorOxide,
    input: &[u8],
    output: &mut Vec<u8>,
    max_output: usize,
) -> Result<usize, GunzipError> {
    let start = output.len();
    let most = (max_output - start).saturating_add(1);
    let mut room = most.min(32 * 1024);
    let mut taken = 0;
    let mut written = 0;
    loop {
        output.resize(start + room, 0);
        let (status, consumed, produced) = decompress(
            inflater,
            &input[taken..],
            &mut output[start..],
            written,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        taken += consumed;
        written += produced;
        if written == most {
            return Err(GunzipError::TooLarge { max_output });
        }
        match status {
            TINFLStatus::Done => {
                output.truncate(start + written);
                return Ok(taken);
            }
            TINFLStatus::HasMoreOutput => room = room.saturating_mul(2).min(most),
            TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
                return Err(GunzipError::UnexpectedEnd);
            }
            _ => return Err(GunzipError::InvalidData),
        }
    }
}

#[cfg(test)]
mod gzip_tests {
    use serde_json::Value;

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../lanes/t26/gzip_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn bytes(row: &Value, member: &str) -> Vec<u8> {
        hex_decode(row[member].as_str().expect("a text")).expect("hex")
    }

    /// The port's error for a text of node; the rows in which the port answers another one are
    /// named by the test.
    fn error_of(row: &Value, max_output: usize) -> GunzipError {
        match row["error"].as_str().expect("an error") {
            "unexpected end of file" => GunzipError::UnexpectedEnd,
            "incorrect header check" => GunzipError::IncorrectHeader,
            "unknown compression method" => GunzipError::UnknownMethod,
            "unknown header flags set" => GunzipError::UnknownFlags,
            "header crc mismatch" => GunzipError::HeaderChecksum,
            "invalid block type"
            | "invalid stored block lengths"
            | "invalid distance too far back" => GunzipError::InvalidData,
            "incorrect data check" => GunzipError::IncorrectChecksum,
            "incorrect length check" => GunzipError::IncorrectLength,
            text => {
                assert_eq!(row["code"], "ERR_BUFFER_TOO_LARGE", "{text}");
                GunzipError::TooLarge { max_output }
            }
        }
    }

    /// The end of the input is as near as a caller can put it: every prefix of a member is a row.
    #[test]
    fn gunzip_answers_as_the_rows_of_node() {
        let rows = rows("gunzip");
        assert_eq!(rows.len(), 127);
        let mut wrong = Vec::new();
        for row in &rows {
            let name = row["name"].as_str().expect("a name");
            let max_output = usize::try_from(row["max"].as_u64().expect("a limit")).expect("fits");
            let answer = gunzip(&bytes(row, "input"), max_output);
            let same = match name {
                // Node drops what stands behind the zero without a word; the port refuses it.
                "behind-zero-then-text" | "behind-zero-then-member" => {
                    row["length"] == 47 && answer == Err(GunzipError::TrailingData)
                }
                // Both faults are there; node compares the checksum first, the port the limit.
                "limit-and-crc" => {
                    row["error"] == "incorrect data check"
                        && answer == Err(GunzipError::TooLarge { max_output })
                }
                _ if row["error"].is_string() => answer == Err(error_of(row, max_output)),
                _ => answer.is_ok_and(|answer| {
                    row["length"] == answer.len()
                        && row["crc"] == crc32(&answer)
                        && (row["answer"].is_null() || bytes(row, "answer") == answer)
                }),
            };
            if !same {
                wrong.push(name);
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn gzip_writes_the_head_and_the_tail_of_node() {
        let rows = rows("gzip");
        assert_eq!(rows.len(), 3);
        for row in &rows {
            let packed = gzip(&bytes(row, "content"));
            assert!(packed.starts_with(&bytes(row, "head")), "{}", row["name"]);
            assert!(packed.ends_with(&bytes(row, "tail")), "{}", row["name"]);
        }
    }

    /// What the port packs from the fixed text below, handed to node by
    /// lanes/t26/gzip_port_bytes_probe.mjs.
    const PORT_BYTES: &str = concat!(
        "1f8b08000000000000038d8ed10d42510c4257b903b8142db4fc3d634c5c5f9e13f8d596702838afeb73ae39",
        "6feb3cafd7fb71f09754ad41af304d6d797b5440d788bdae36457b9c758aa56db8168c65efd380971c0f599e",
        "9140b9b76db2319183749e54ad24b3e3a242a1049144e0e44e28e5b93691d51daec2eb366033a77e25372537",
        "1272ce7293a5fe02da73e7d101010000"
    );

    #[test]
    fn node_reads_what_gzip_writes() {
        let mut content = b"a row of the port, ".repeat(3);
        let mut state = 1_u32;
        content.extend((0..200).map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b'a' + (state >> 29) as u8
        }));
        assert_eq!(hex_encode(&gzip(&content)), PORT_BYTES);
        let record = include_str!("../../../lanes/t26/gzip_port_bytes_probe.out");
        let row: Value = serde_json::from_str(record).expect("a row");
        assert_eq!(row["input"], PORT_BYTES);
        assert_eq!(row["answer"], hex_encode(&content));
    }

    /// Sizes around the 32 KiB of a window and the 64 KiB of a stored block, data that packs well
    /// and data that does not.
    #[test]
    fn gunzip_reads_back_what_gzip_wrote() {
        for length in [
            0, 1, 2, 511, 32_767, 32_768, 32_769, 65_535, 65_536, 200_000,
        ] {
            let mut state = 1_u32;
            let mixed = (0..length).map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            });
            for content in [vec![0; length], mixed.collect::<Vec<u8>>()] {
                let packed = gzip(&content);
                assert_ne!(packed, content, "{length}");
                let same = gunzip(&packed, length).is_ok_and(|answer| answer == content);
                assert!(same, "{length}");
                if length > 0 {
                    let max_output = length - 1;
                    let refused = gunzip(&packed, max_output);
                    let too_large = refused == Err(GunzipError::TooLarge { max_output });
                    assert!(too_large, "{length}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_rfc4648_vectors() {
        let cases = [
            ("", "", ""),
            ("f", "Zg==", "Zg"),
            ("fo", "Zm8=", "Zm8"),
            ("foo", "Zm9v", "Zm9v"),
            ("foob", "Zm9vYg==", "Zm9vYg"),
            ("fooba", "Zm9vYmE=", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy", "Zm9vYmFy"),
        ];
        for (plain, padded, url) in cases {
            assert_eq!(base64_encode(plain.as_bytes()), padded, "{plain:?}");
            assert_eq!(base64url_encode(plain.as_bytes()), url, "{plain:?}");
            assert_eq!(base64_decode_lenient(padded), plain.as_bytes());
            assert_eq!(base64_decode_lenient(url), plain.as_bytes());
            let strict = base64_decode_strict(padded, Alphabet::Standard, Padding::Required);
            assert_eq!(strict.as_deref(), Ok(plain.as_bytes()));
            let strict = base64_decode_strict(url, Alphabet::UrlSafe, Padding::Forbidden);
            assert_eq!(strict.as_deref(), Ok(plain.as_bytes()));
        }
    }

    #[test]
    fn base64_alphabets_differ_on_62_and_63() {
        // Observed with bun: Buffer.from([0xfb, 0xff, 0xbf]).toString("base64") is "+/+/".
        let bytes = [0xfb, 0xff, 0xbf];
        assert_eq!(base64_encode(&bytes), "+/+/");
        assert_eq!(base64url_encode(&bytes), "-_-_");
        assert_eq!(base64_decode_lenient("+/+/"), bytes);
        assert_eq!(base64_decode_lenient("-_-_"), bytes);
        assert_eq!(base64_decode_lenient("-_+/"), bytes);
        assert!(base64_decode_strict("-_-_", Alphabet::Standard, Padding::Optional).is_err());
        assert!(base64_decode_strict("+/+/", Alphabet::UrlSafe, Padding::Optional).is_err());
    }

    #[test]
    fn base64_all_byte_values_match_the_node_output_prefix_and_round_trip() {
        let all: Vec<u8> = (0..=255u8).collect();
        let standard = base64_encode(&all);
        assert!(
            standard.starts_with(
                "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEy"
            )
        );
        assert!(standard.ends_with("/w=="));
        let url = base64url_encode(&all);
        assert!(url.contains("PD0-P0BB") && url.ends_with("_w"));
        assert_eq!(base64_decode_lenient(&standard), all);
        assert_eq!(base64_decode_lenient(&url), all);
        for len in 0..70 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            for alphabet in [Alphabet::Standard, Alphabet::UrlSafe] {
                for padded in [true, false] {
                    let text = base64_encode_with(&data, alphabet, padded);
                    let padding = if padded {
                        Padding::Required
                    } else {
                        Padding::Forbidden
                    };
                    assert_eq!(
                        base64_decode_strict(&text, alphabet, padding).as_deref(),
                        Ok(&data[..])
                    );
                    assert_eq!(
                        base64_decode_strict(&text, alphabet, Padding::Optional).as_deref(),
                        Ok(&data[..])
                    );
                    assert_eq!(base64_decode_lenient(&text), data);
                }
            }
        }
    }

    #[test]
    fn base64_lenient_decoder_matches_buffer_from_on_malformed_text() {
        // Every expected value below was printed by lanes/f11/probe-codec.mjs under bun.
        let cases: [(&str, &str); 22] = [
            ("Zm9vYg=", "666f6f62"),
            ("Zm9vYg", "666f6f62"),
            ("Zm9vYh", "666f6f62"),
            ("Zm9v\nYmFy", "666f6f626172"),
            (" Zm9v Ymf y ", "666f6f6267f2"),
            ("Zm9v=YmFy", "666f6f"),
            ("Zm9v==YmFy", "666f6f"),
            ("Zm9vYmFy=extra", "666f6f626172"),
            ("Zm9vYmFy===", "666f6f626172"),
            ("Z", ""),
            ("Zm", "66"),
            ("Zm9", "666f"),
            ("Zm9vY", "666f6f"),
            ("!!!!", ""),
            ("Zm9v!YmFy", "666f6f626172"),
            ("=", ""),
            ("====", ""),
            ("Zg==Zg==", "66"),
            ("Z===", ""),
            ("Zm9vYmFyZ", "666f6f626172"),
            ("\u{e9}\u{e9}\u{e9}\u{e9}", ""),
            ("", ""),
        ];
        for (text, expected) in cases {
            assert_eq!(
                hex_encode(&base64_decode_lenient(text)),
                expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn base64_strict_decoder_rejects_what_the_lenient_one_forgives() {
        let std = |t| base64_decode_strict(t, Alphabet::Standard, Padding::Optional);
        assert_eq!(std("Z"), Err(CodecError::InvalidLength));
        assert_eq!(std("Zm9v!YmFy"), Err(CodecError::InvalidChar { offset: 4 }));
        assert_eq!(std("Zm9v YmFy"), Err(CodecError::InvalidChar { offset: 4 }));
        assert_eq!(std("Zm9v=YmFy"), Err(CodecError::InvalidChar { offset: 5 }));
        assert_eq!(std("Zm9vYg="), Err(CodecError::InvalidPadding));
        assert_eq!(std("Zm9vYg===="), Err(CodecError::InvalidPadding));
        let required = |t| base64_decode_strict(t, Alphabet::Standard, Padding::Required);
        assert_eq!(required("Zm9vYg"), Err(CodecError::InvalidPadding));
        let forbidden = |t| base64_decode_strict(t, Alphabet::Standard, Padding::Forbidden);
        assert_eq!(forbidden("Zm9vYg=="), Err(CodecError::InvalidPadding));
        assert_eq!(std("").as_deref(), Ok(&[][..]));
    }

    #[test]
    fn base64_payload_check_and_length_formula() {
        assert!(is_valid_base64_payload("Zm9vYmFy"));
        assert!(is_valid_base64_payload("Zm9vYg=="));
        assert!(is_valid_base64_payload("Zm9vYg"));
        assert!(!is_valid_base64_payload(""));
        assert!(!is_valid_base64_payload("Z"));
        assert!(!is_valid_base64_payload("Zm9vY"));
        assert!(!is_valid_base64_payload("Zm9vYg==="));
        assert!(!is_valid_base64_payload("Zm9v Ymfy"));
        assert!(!is_valid_base64_payload("-_-_"));
        assert!(!is_valid_base64_payload("=Zg="));
        assert_eq!(base64_encoded_len(0), 0);
        assert_eq!(base64_encoded_len(1), 4);
        assert_eq!(base64_encoded_len(3), 4);
        assert_eq!(base64_encoded_len(4), 8);
        for len in 0..40 {
            assert_eq!(
                base64_encode(&vec![7u8; len]).len(),
                base64_encoded_len(len)
            );
        }
    }

    #[test]
    fn hex_vectors_and_lenient_decoding() {
        assert_eq!(hex_encode(&[0, 1, 15, 16, 255, 171]), "00010f10ffab");
        assert_eq!(hex_encode_upper(&[0, 1, 15, 16, 255, 171]), "00010F10FFAB");
        assert_eq!(hex_decode("00FF").as_deref(), Ok(&[0u8, 255][..]));
        assert_eq!(hex_decode("AbCdEf").as_deref(), Ok(&[0xab, 0xcd, 0xef][..]));
        assert_eq!(hex_decode("abc"), Err(CodecError::InvalidLength));
        assert_eq!(hex_decode("0g"), Err(CodecError::InvalidChar { offset: 1 }));
        assert_eq!(hex_decode("").as_deref(), Ok(&[][..]));
        // Printed by lanes/f11/probe-codec.mjs under bun.
        let lenient: [(&str, &str); 9] = [
            ("00ff", "00ff"),
            ("0", ""),
            ("abc", "ab"),
            ("abcd1", "abcd"),
            ("zz", ""),
            ("00zz11", "00"),
            ("0g", ""),
            ("ab cd", "ab"),
            ("AbCdEf", "abcdef"),
        ];
        for (text, expected) in lenient {
            assert_eq!(hex_encode(&hex_decode_lenient(text)), expected, "{text:?}");
        }
        let all: Vec<u8> = (0..=255u8).collect();
        assert_eq!(hex_decode(&hex_encode(&all)).as_deref(), Ok(&all[..]));
    }

    #[test]
    fn crc32_known_vectors() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
        assert_eq!(crc32(&[0u8; 32]), 0x190A_55AD);
        assert_eq!(crc32(&[0xFFu8; 32]), 0xFF6C_AB0B);
    }

    #[test]
    fn crc32_incremental_resume_and_slice_by_8_agree_with_the_bitwise_definition() {
        fn bitwise(bytes: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in bytes {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ CRC_POLY
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        let data: Vec<u8> = (0..1000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        for len in [0, 1, 7, 8, 9, 15, 16, 17, 63, 64, 65, 1000] {
            assert_eq!(crc32(&data[..len]), bitwise(&data[..len]), "len {len}");
        }
        let whole = crc32(&data);
        for split in [0, 1, 5, 8, 333, 999, 1000] {
            let mut crc = Crc32::new();
            crc.update(&data[..split]);
            crc.update(&data[split..]);
            assert_eq!(crc.finish(), whole, "split {split}");
            let mut resumed = Crc32::resume(crc32(&data[..split]));
            resumed.update(&data[split..]);
            assert_eq!(resumed.finish(), whole, "resume {split}");
        }
    }
}

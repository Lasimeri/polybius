//! Random bytes and identifiers: UUID v4 and v7, hex and base64url tokens, nanoid.
//!
//! Replaces `crypto.randomUUID`, `crypto.getRandomValues`, `randomBytes(n).toString(...)`, the
//! `uuidv7` of `packages/shared/src/uuid.ts` and the `nanoid` package. Entropy comes from the
//! operating system (`getrandom(2)` on Linux, `/dev/urandom` elsewhere); nothing here is seeded
//! from the clock.
//!
//! Where the TypeScript hides a failure of the random source behind an exception, the
//! infallible functions here panic with a message that names the invariant (the operating
//! system always has a random source); `try_*` variants return the I/O error instead.

use std::io;

use crate::codec;

/// Fills `buf` with random bytes from the operating system.
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    fill_os_random(buf)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn fill_os_random(buf: &mut [u8]) -> io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let rest = &mut buf[done..];
        // SAFETY: `rest` is a valid, writable region of `rest.len()` bytes for the whole call;
        // getrandom writes at most that many bytes into it and keeps no pointer afterwards.
        let got = unsafe { libc::getrandom(rest.as_mut_ptr().cast(), rest.len(), 0) };
        if got < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        done += got as usize;
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn fill_os_random(buf: &mut [u8]) -> io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(buf)
}

/// `n` random bytes (`crypto.randomBytes(n)`), or the I/O error of the random source.
pub fn try_random_bytes(n: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; n];
    fill_random(&mut bytes)?;
    Ok(bytes)
}

/// `n` random bytes (`crypto.randomBytes(n)`).
pub fn random_bytes(n: usize) -> Vec<u8> {
    try_random_bytes(n).expect("the operating system random source is available")
}

/// `n` random bytes as a base64url string without padding, which is
/// `randomBytes(n).toString("base64url")` (the text is longer than `n`).
pub fn random_base64url(n: usize) -> String {
    codec::base64url_encode(&random_bytes(n))
}

/// `n` random bytes as lower-case hex, which is `randomBytes(n).toString("hex")` (the text has
/// `2 * n` characters).
pub fn random_hex(n: usize) -> String {
    codec::hex_encode(&random_bytes(n))
}

/// A random `u64`.
pub fn random_u64() -> u64 {
    let mut bytes = [0u8; 8];
    fill_random(&mut bytes).expect("the operating system random source is available");
    u64::from_le_bytes(bytes)
}

const UUID_TEXT_LEN: usize = 36;

/// Formats 16 bytes as the canonical lower-case `8-4-4-4-12` UUID text.
pub fn format_uuid(bytes: &[u8; 16]) -> String {
    let hex = codec::hex_encode(bytes);
    let mut out = String::with_capacity(UUID_TEXT_LEN);
    out.push_str(&hex[0..8]);
    out.push('-');
    out.push_str(&hex[8..12]);
    out.push('-');
    out.push_str(&hex[12..16]);
    out.push('-');
    out.push_str(&hex[16..20]);
    out.push('-');
    out.push_str(&hex[20..32]);
    out
}

/// Parses the canonical UUID text (either case) into its 16 bytes.
pub fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let bytes = text.as_bytes();
    if bytes.len() != UUID_TEXT_LEN {
        return None;
    }
    let mut hex = String::with_capacity(32);
    for (index, &byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if byte != b'-' {
                return None;
            }
        } else {
            hex.push(char::from(byte));
        }
    }
    let decoded = codec::hex_decode(&hex).ok()?;
    <[u8; 16]>::try_from(decoded.as_slice()).ok()
}

fn uuid_v4_from(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes)
}

/// A random (version 4) UUID: `crypto.randomUUID()`.
pub fn uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    fill_random(&mut bytes).expect("the operating system random source is available");
    uuid_v4_from(bytes)
}

fn uuid_v7_from(mut bytes: [u8; 16], now_ms: i64) -> String {
    // The TypeScript takes `BigInt(now)` and keeps six bytes of it, so the stamp wraps modulo
    // 2^48 and a negative time wraps to the top of the range (observed under bun).
    let stamp = (now_ms as u64) & 0xFFFF_FFFF_FFFF;
    bytes[..6].copy_from_slice(&stamp.to_be_bytes()[2..]);
    bytes[6] = 0x70 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    format_uuid(&bytes)
}

/// A version 7 UUID: 48-bit Unix time in milliseconds followed by random bits, exactly the
/// layout of `uuidv7` in `packages/shared/src/uuid.ts` (no counter, so two ids of one
/// millisecond are ordered randomly).
pub fn uuid_v7(now_ms: i64) -> String {
    let mut bytes = [0u8; 16];
    fill_random(&mut bytes).expect("the operating system random source is available");
    uuid_v7_from(bytes, now_ms)
}

/// The 64-symbol alphabet of the `nanoid` package.
const NANOID_ALPHABET: &[u8; 64] =
    b"useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict";

/// The `nanoid` default length.
pub const NANOID_DEFAULT_SIZE: usize = 21;

/// A `nanoid(size)` id: `size` symbols of `A-Za-z0-9_-`, each chosen by six random bits.
pub fn nanoid(size: usize) -> String {
    random_bytes(size)
        .iter()
        .map(|&byte| char::from(NANOID_ALPHABET[usize::from(byte & 63)]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn shape(text: &str) -> String {
        text.chars()
            .map(|c| if c.is_ascii_hexdigit() { 'x' } else { c })
            .collect()
    }

    #[test]
    fn random_bytes_have_the_requested_length_and_are_not_constant() {
        assert!(random_bytes(0).is_empty());
        for n in [1, 7, 16, 255, 256, 257, 4096, 100_000] {
            assert_eq!(random_bytes(n).len(), n);
        }
        let big = random_bytes(4096);
        let distinct: HashSet<u8> = big.iter().copied().collect();
        assert!(
            distinct.len() > 200,
            "only {} distinct byte values in 4096 bytes",
            distinct.len()
        );
        assert_ne!(random_bytes(32), random_bytes(32));
        assert_ne!(random_u64(), random_u64());
    }

    #[test]
    fn token_helpers_have_the_node_lengths_and_alphabets() {
        assert_eq!(random_hex(16).len(), 32);
        assert!(
            random_hex(16)
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        for (bytes, chars) in [(24, 32), (32, 43), (16, 22), (1, 2), (0, 0)] {
            let token = random_base64url(bytes);
            assert_eq!(token.len(), chars, "{bytes} bytes");
            assert!(
                token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            );
        }
    }

    #[test]
    fn uuid_v4_layout() {
        let id = uuid_v4();
        assert_eq!(shape(&id), "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx");
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        let unique: HashSet<String> = (0..2000).map(|_| uuid_v4()).collect();
        assert_eq!(unique.len(), 2000);
        // The version and variant bits are forced even when the random input is all ones/zeros.
        assert_eq!(
            uuid_v4_from([0xff; 16]),
            "ffffffff-ffff-4fff-bfff-ffffffffffff"
        );
        assert_eq!(
            uuid_v4_from([0; 16]),
            "00000000-0000-4000-8000-000000000000"
        );
    }

    #[test]
    fn uuid_v7_layout_matches_the_typescript_helper() {
        // Prefixes printed by lanes/f11/probe-ids.mjs (the TypeScript uuidv7 run under bun).
        let prefix = |now: i64| uuid_v7(now)[..13].to_string();
        assert_eq!(prefix(0), "00000000-0000");
        assert_eq!(prefix(1), "00000000-0001");
        assert_eq!(prefix(1_700_000_000_000), "018bcfe5-6800");
        assert_eq!(prefix(281_474_976_710_655), "ffffffff-ffff");
        assert_eq!(prefix(281_474_976_710_656), "00000000-0000");
        assert_eq!(prefix(281_474_976_710_657), "00000000-0001");
        assert_eq!(prefix(-1), "ffffffff-ffff");
        let id = uuid_v7(1_700_000_000_000);
        assert_eq!(shape(&id), "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx");
        assert_eq!(id.as_bytes()[14], b'7');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(
            uuid_v7_from([0xff; 16], 0),
            "00000000-0000-7fff-bfff-ffffffffffff"
        );
        assert_eq!(
            uuid_v7_from([0; 16], 1_700_000_000_000),
            "018bcfe5-6800-7000-8000-000000000000"
        );
        let unique: HashSet<String> = (0..2000).map(|_| uuid_v7(42)).collect();
        assert_eq!(unique.len(), 2000);
    }

    #[test]
    fn uuid_text_round_trips() {
        let id = uuid_v4();
        let bytes = parse_uuid(&id).expect("a freshly generated id parses");
        assert_eq!(format_uuid(&bytes), id);
        assert_eq!(parse_uuid(&id.to_uppercase()), Some(bytes));
        assert_eq!(parse_uuid("not-a-uuid"), None);
        assert_eq!(parse_uuid("00000000-0000-4000-8000-00000000000"), None);
        assert_eq!(parse_uuid("00000000_0000-4000-8000-000000000000"), None);
        assert_eq!(parse_uuid("0000000g-0000-4000-8000-000000000000"), None);
    }

    #[test]
    fn nanoid_uses_the_package_alphabet() {
        let id = nanoid(NANOID_DEFAULT_SIZE);
        assert_eq!(id.len(), 21);
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_eq!(nanoid(0), "");
        assert_eq!(nanoid(100).len(), 100);
        assert_ne!(nanoid(21), nanoid(21));
        let mut seen = HashSet::new();
        for _ in 0..200 {
            seen.extend(nanoid(64).bytes());
        }
        assert_eq!(
            seen.len(),
            64,
            "every alphabet symbol shows up in 12800 draws"
        );
    }
}

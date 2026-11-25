//! Port of `packages/shared/src/uuid.ts`: UUID version 7 and version 4 generation.
//!
//! Both use the random source and the byte layout of `zc_libs::ids` (`uuid_v7` is the layout of
//! `uuidv7` here, `uuid_v4` is `crypto.randomUUID()`). The fallbacks of `createUuid` for
//! WebViews without `crypto.randomUUID` or `crypto.getRandomValues` do not apply: the operating
//! system random source is always there.

/// UUID version 7 (48-bit millisecond timestamp plus random bits), shared by ordinary main
/// commands and background wakes. `now` is the time in milliseconds (`Date.now()` in the
/// TypeScript default).
pub fn uuidv7(now: i64) -> String {
    zc_libs::ids::uuid_v7(now)
}

/// A random (version 4) UUID.
pub fn create_uuid() -> String {
    zc_libs::ids::uuid_v4()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_7_carries_the_timestamp_and_version_bits() {
        let id = uuidv7(0x0123_4567_89ab);
        assert_eq!(&id[..13], "01234567-89ab");
        assert_eq!(&id[14..15], "7");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_eq!(id.len(), 36);
    }

    #[test]
    fn version_4_has_version_and_variant_bits() {
        let id = create_uuid();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(create_uuid(), id);
    }
}

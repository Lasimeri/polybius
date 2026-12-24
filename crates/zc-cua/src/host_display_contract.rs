//! Port of `packages/zcode-cua/host-display-contract.js`: how the producer's app associations travel to the
//! host's display.

/// The `_meta` key of the app associations.
pub const CUA_APP_ASSOCIATIONS_META_KEY: &str = "zcode.cua/app-associations-v1";

/// The largest size of that value in bytes (16 KiB).
pub const CUA_APP_ASSOCIATIONS_MAX_META_BYTES: usize = 16 * 1024;

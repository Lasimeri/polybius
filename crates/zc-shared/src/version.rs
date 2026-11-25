//! Port of `packages/shared/src/version.ts`: the version, commit and build time of this build.
//!
//! The TypeScript reads constants each bundler injects with `define` and falls back when they are
//! absent (test runners without a bundler). Here the build injects them as the compile-time
//! environment variables `ZCODE_VERSION`, `ZCODE_COMMIT` and `ZCODE_BUILD_TIME`, with the same
//! fallbacks when they are unset.

/// The product version, `"0.0.0-dev"` outside a release build.
pub const ZCODE_VERSION: &str = match option_env!("ZCODE_VERSION") {
    Some(version) => version,
    None => "0.0.0-dev",
};

/// The source commit, `"unknown"` outside a release build.
pub const ZCODE_COMMIT: &str = match option_env!("ZCODE_COMMIT") {
    Some(commit) => commit,
    None => "unknown",
};

/// The build time, `"unknown"` outside a release build.
pub const ZCODE_BUILD_TIME: &str = match option_env!("ZCODE_BUILD_TIME") {
    Some(time) => time,
    None => "unknown",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_are_never_empty() {
        assert!(!ZCODE_VERSION.is_empty());
        assert!(!ZCODE_COMMIT.is_empty());
        assert!(!ZCODE_BUILD_TIME.is_empty());
    }
}

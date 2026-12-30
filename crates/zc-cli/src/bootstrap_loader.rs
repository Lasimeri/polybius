//! Port of `apps/zcode-cli/packages/cli/src/bootstrap-loader.ts` (8 lines): the command line's
//! access to the bootstrap module.
//!
//! The original's one function, `loadBootstrapModule`, imports `@zcode/bootstrap` when it is first
//! asked and keeps the promise. Here that module is the crate `zc_bootstrap`, which is linked into
//! the program: there is nothing to load and nothing to keep, so this file holds no item, and the
//! callers name the crate.
//!
//! Until this file took its present form, a stand-in of the app object stood here (`ZCodeApp` with
//! its own `create_zcode_app`). It is replaced by `create_zcode_app` and `ZCodeAppObject` of
//! crates/zc-bootstrap/src/app/create_app.rs, which prompt_command.rs calls.

//! Dependency anchor.
//!
//! This crate depends on every crate of the closed allowlist (see `guard/allow.txt`) and uses
//! none of them. Its only job is to make `Cargo.lock` contain the complete allowlist from the
//! first commit on, so that a lane which starts using an allowlisted crate never changes the
//! lock file. It contains no code.

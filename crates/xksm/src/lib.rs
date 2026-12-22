//! `xksm`: XKS-Memory built into polybius.
//!
//! XKS-Memory is an offline long-term memory for agent harnesses: every turn of a conversation is
//! stored with its exact time, role and session in a store on this machine (the artichoke engine of XKS-Memory 1.0.0, no SQLite), embedded with
//! a word-vector table built from the store itself, and found again by words and by meaning.
//! Its core is a C library; this crate carries that core (`c/`, compiled by the build script),
//! the bindings to it ([`ffi`]), a safe handle ([`store`]) and the harness logic of the project's
//! command line tool ([`harness`]): store a turn, recall earlier turns for a prompt, search,
//! notes, sessions, state.
//!
//! The store is the one every other harness of the user writes to (`~/XKS-memories`, or
//! `XKSM_HOME`), under this program's own harness name, so harnesses never mix unless asked.

pub mod ffi;
pub mod harness;
pub mod store;

#[cfg(test)]
mod layout;

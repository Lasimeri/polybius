//! `timingSafeEqual` of `node:crypto`: whether two byte strings of one length are equal, in a time
//! that does not depend on where they differ.
//!
//! Six files of the original use it: node-repl-browser-broker.ts of the bootstrap package,
//! node-repl-host/src/cua-broker.ts, botsBridgeServer.ts and browser-local-preview/index.ts of the
//! desktop, orcarouter/connect.ts of the services and server-core/http.ts of zcode-server-cli.
//!
//! Different from node: two strings of unequal lengths are not equal here, node throws. Every
//! caller of the original compares the lengths first, and so do the callers here.

use std::hint::black_box;

/// Whether both are equal, in a time that does not depend on where they differ. `black_box` ASKS
/// the compiler to keep every step and does not force it: this is best effort and no proof. Of
/// unequal lengths it says false; node throws there, and the original never asks it.
pub fn timing_safe_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in left.iter().zip(right) {
        difference = black_box(difference | (left ^ right));
    }
    black_box(difference) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_says_whether_all_bytes_are_equal() {
        assert!(timing_safe_equal(b"0123456789", b"0123456789"));
        assert!(!timing_safe_equal(b"0123456789", b"x123456789"));
        assert!(!timing_safe_equal(b"0123456789", b"012345678x"));
        assert!(!timing_safe_equal(b"0123456789", b"012345678"));
        assert!(timing_safe_equal(b"", b""));
    }

    /// Two differences that cancel each other in a sum or in an exclusive or of all bytes.
    #[test]
    fn differences_do_not_cancel_each_other() {
        assert!(!timing_safe_equal(b"ab", b"ba"));
        assert!(!timing_safe_equal(&[1, 1], &[0, 0]));
        assert!(!timing_safe_equal(&[0x80; 2], &[0; 2]));
    }
}

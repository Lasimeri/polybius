// Build script: runs the dependency gate (guard/lockcheck.rs) before this crate compiles.

include!("../../guard/lockcheck.rs");

fn main() {
    zc_lock_check();
}

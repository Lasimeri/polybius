Requests from lane f02 (none blocks anything):

1. crates/zc-rt/src/lib.rs (coordinator): the module table in the crate docs lists only cancel, clock and mailbox. A row each for `child` (`node:child_process`), `poll` (`poll(2)`, wake-up pipe), `signal` (signal handlers as a pipe) and `pty` (a child on a pseudo-terminal) would make the new modules findable. No re-exports are needed: callers use `zc_rt::child::run_child`, as docs/PORTING.md section 5 says.
2. crates/zc-rt/src/par.rs line 92 (lane f01): `./x clippy -p zc-rt` stops on `needless_borrows_for_generic_args` there (`.spawn_scoped(scope, &work)`), the only clippy error left in the crate.

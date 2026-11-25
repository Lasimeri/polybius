lane f02 (zc-rt, operating system side), state at the end of the lane

crates/zc-rt/src/poll.rs: done (8 tests: timeout, readiness and index order, hang-up, closed descriptor, EINTR retry for the remaining time, Waker, descriptor flags, millisecond rounding)
crates/zc-rt/src/signal.rs: done (7 tests: delivery and poll, terminal signals in order, shared signals and restore of the old disposition, invalid numbers, subscriber limit, errno kept, SIGPIPE ignore)
crates/zc-rt/src/child.rs: done (20 tests: capture, cap, stdin, cwd and env, session and group, timeouts on the system clock and on a FakeClock, cancel, SIGTERM then SIGKILL, descendants holding the pipe, survivor outside the group, process-table walk, spawn_child events, stdin, kill_tree, drop)
crates/zc-rt/src/pty.rs: done (8 tests: echo and cat, tty detection and end of output, size and resize, SIGWINCH delivery, kill of the whole tree, cwd and env and start errors, read_timeout and shared use from threads, drop kills)

Verified on this machine (Linux 7.3.1, rustc 1.99.1): `ZC_LANE=f02 ./x test -p zc-rt` runs 103 tests (all zc-rt), green in six consecutive runs; `./x mine -p zc-rt` shows no diagnostics in the four files; clippy shows none in them either (its one remaining error is par.rs:92, lane f01).

Not verified: macOS (no macOS machine here). Code that only builds there is written but never compiled: the `ps -A -o pid= -o ppid=` process table in child.rs, `pipe` plus `fcntl` instead of `pipe2` in poll.rs, `__error` in signal.rs. Windows is out of scope for now: all four files are Unix only.

Deviations from the contract in docs/FOUNDATIONS.md (none removes anything it lists):
- `ignore_sigpipe()` returns `()` (the call cannot fail), so callers need no `unwrap`.
- `Pty::read`, `write`, `resize`, `kill`, `wait` take `&self` (one `Arc<Pty>` serves a reader thread and a writer thread); `read` and `write` return `RtResult<usize>`; the end of the output reads as `Ok(0)` (the kernel's EIO is mapped).
- `RunningChild::stdin()` takes `&mut self` and returns `Option<&mut ChildStdin>`; the events are reached through `events() -> &Mailbox<ChildEvent>`; `Exit` is posted after the last output chunk.
- Field types the contract left open: `program: String`, `args: Vec<String>`, `cwd: Option<PathBuf>`.
- `new_process_group: true` means `setsid` (Node's `detached: true`): new session and group, no controlling terminal.
- `max_output_bytes` caps each stream separately.
- `run_child` returns `Ok` with the captured output after a cancel or timeout; only a token that is already cancelled before the start gives `Err(Cancelled)`. A timeout is measured on the given `Clock`; kill delays are real time.

Added items (not in the contract): `ChildSpec` builders and `Default`, `ChildOutput::{success, stdout_lossy, stderr_lossy}`, `ChildExit`, `KillPolicy` and `run_child_with` / `spawn_child_with` (short delays for tests), `signal_process_tree` (port of `signalPosixProcessTree`), `ChildKiller`, `RunningChild::{take_stdin, close_stdin, kill_now, try_wait, wait}`; poll.rs `Interest`, `Ready`, `Waker`, `pipe_cloexec`, `set_nonblocking`, `set_cloexec`; signal.rs `TERMINAL_SIGNALS`, `MAX_SUBSCRIBERS`, `signal_name`, `signal_number`; pty.rs `read_timeout`, `write_all`, `size`, `signal`, `try_wait`.

Threads: every helper thread of child.rs starts through `registry::Registry::global().try_spawn` (names `zc-child-wait`, `zc-child-out`, `zc-child-err`, `zc-child-in`, `zc-child-sup`). pty.rs starts none.

Left for integration lanes: the bash tool's output-to-file mode, progress events and the shell-init snapshot of `adapters/src/exec` (they sit above `run_child`).

# Lane f06 (zc-term kernel) status

Checked 2026-11-25 with `ZC_LANE=f06 ./x mine -p zc-term` (no diagnostics in lane files, whole build
0 errors 0 warnings), `./x clippy -p zc-term --all-targets` (no diagnostics in lane files; the
remaining clippy errors are in lane f07's layout.rs and wrap.rs), and
`ZC_LANE=f06 timeout 300 ./x test -p zc-term` (whole crate: 295 passed, 0 failed; the 131 tests of
this lane passed in 10 of 10 repeated runs, 0.27 s each).

- crates/zc-term/src/width.rs: done (253 lines, 14 tests)
- crates/zc-term/src/cell.rs: done (736 lines, 7 tests)
- crates/zc-term/src/event.rs: done (343 lines, 4 tests)
- crates/zc-term/src/grid.rs: done (560 lines, 17 tests)
- crates/zc-term/src/diff.rs: done (1327 lines, 26 tests; applied to a test-only terminal model,
  60 random seeds x 12 frames converge to the target grid; one full-screen diff of 200x50 with one
  changed line measured 248 us per frame (debug build), 45 bytes)
- crates/zc-term/src/input.rs: done (1459 lines, 30 tests; every fixture is also fed byte by byte and
  split at every position; 600 random-chunking rounds)
- crates/zc-term/src/raw.rs: done (732 lines, 9 tests on a pty)
- crates/zc-term/src/size.rs: done (106 lines, 3 tests; one on a pty)
- crates/zc-term/src/term.rs: done (919 lines, 21 tests on a pty); unverified: real terminal
  emulators (see below)

Unverified (needs a real emulator, cannot be checked from here):
- how kitty, xterm, konsole, VTE, tmux render the exact bytes of `diff` (wide emoji sequences,
  back-colour-erase with EL, synchronized output 2026), and their real key and OSC 11 replies: the
  decoder is tested with byte fixtures written from the protocol descriptions, not captured output.
- `Terminal::open` on `/dev/tty` was run once under `script` (a real controlling terminal): setup
  sequences, one frame inside `?2026h` ... `?2026l`, full teardown, exit code 0. That test is opt-in
  (`ZC_TEST_TTY=1`, see term.rs) and returns at once otherwise. The stdin/stdout fallback is untested.
- SIGWINCH delivery from a real window resize (tests raise it by hand on a pty).
- A process killed by a signal leaves the terminal raw: only drop and the panic hook restore it. The
  program should handle SIGTERM and SIGHUP (zc_rt::signal) and drop the `Terminal`. No suspend (SIGTSTP)
  support: Ctrl+Z arrives as a key.

Deviations from docs/FOUNDATIONS.md f06 (all additions or type choices):
- coordinates and sizes are `u16`; `Grid::fill(x, y, w, h, style)` (blanks); `Grid::cell` returns
  `Option<&Cell>`; `Terminal::poll_event` takes `impl Into<Option<Duration>>`.
- `KeyEvent` is exactly `{ code, mods }`: key releases from the kitty protocol are dropped, repeats are
  presses. Added `Mods::SUPER` and `KeyCode::{BackTab, F(u8), Insert}`.
- added: `Grid::put_in`, `fill_with`, `patch_style`, cursor in the grid, `ColorDepth` and colour
  downgrade (`diff_with`, `full_with`), `Decoder::has_pending` and `expect_cursor_report`,
  `RawMode::enter_split`, `Terminal::{open_with, open_fds, request_*, copy_to_clipboard (OSC 52),
  invalidate, raw_mut}`.
- one `Terminal` per process at a time is the design (`zc_rt::signal` allows 8 subscribers).

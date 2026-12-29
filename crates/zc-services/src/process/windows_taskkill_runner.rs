//! Port of `packages/services/src/process/windowsTaskkillRunner.ts` (16 lines), a file that serves
//! win32 alone. This program does not run there, so the port of the file is this header: it holds
//! no function, and nothing here starts a program.
//!
//! What the original does, by its lines (read, not probed):
//! - Lines 4 to 16, `defaultWindowsTaskkillRunner`: the default of the option
//!   `windowsTaskkillRunner`. It starts `taskkill /PID <pid> /T`, with `/F` behind it when `force`
//!   is set (line 10): the process of that id and its children.
//! - Line 11: the output is read as UTF-8, the run ends at `timeoutMs`, no window is shown.
//! - Lines 12 to 14: it never rejects. The answer holds `error` when the run failed and `stderr`
//!   when that text is not empty; the standard output is dropped.
//! - Lines 6 and 7, the original's comment: when several workspaces close, a synchronous `taskkill`
//!   would hold the host up once for each agent. This one lets the trees end side by side and hands
//!   the end of the command to the state machine that waits for them.
//!
//! In the original's directory `process` one file imports it, processTreeTerminator.ts (line 17).
//! The types of a run stand in [`super::process_tree_types`].

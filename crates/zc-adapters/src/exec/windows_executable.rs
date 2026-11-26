//! Port of `apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts` (51 lines): the
//! `PATH` and `PATHEXT` candidates of a Windows executable name.
//!
//! NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt::child` is Unix
//! only), and its only callers are the Windows branches of `execution_command` and
//! `bash_shell_provider`, which are not ported either (their module texts name them).

//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts` (67
//! lines): CMD's `rd /S` and `del` and `robocopy /MIR` or `/PURGE` for the guarded matcher.
//!
//! NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt::child` is Unix
//! only); `guarded::command::match_dangerous_command` answers `Unsupported` for the CMD dialect
//! and for `robocopy` under Git Bash.

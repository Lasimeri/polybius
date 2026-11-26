//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/cmd.ts` (117 lines): the
//! CMD command reader of the guarded matcher (double quotes and carets, `rd`/`del` targets).
//!
//! NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt::child` is Unix
//! only); `guarded::command::match_dangerous_command` answers `Unsupported` for the CMD
//! dialect instead of reading the command here.

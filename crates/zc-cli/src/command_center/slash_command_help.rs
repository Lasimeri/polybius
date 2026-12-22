//! Port of `apps/zcode-cli/packages/cli/src/command-center/slash-command-help.ts` (4 lines): the
//! help entries of the built-in slash commands under the command center's names.

pub use zc_shared::zcode_slash_command_help::{
    BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES as SLASH_COMMAND_HELP_ENTRIES,
    BuiltinZCodeSlashCommandHelpEntry as SlashCommandHelpEntry,
};

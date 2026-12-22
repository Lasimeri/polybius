//! Port of `apps/zcode-cli/packages/cli/src/command-center/slash-command-types.ts` (128 lines): a
//! parsed slash command.
//!
//! The TypeScript union repeats `{ args, rawName, type: "known" }` for every name; here the
//! shared fields are written once and [`KnownSlashCommand`] is the name (with the two extra
//! fields of `skill`).

/// The `name` of a known command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownSlashCommand {
    Compact,
    Effort,
    Expert,
    Fork,
    Help,
    Init,
    Workflow,
    Locale,
    Login,
    Logout,
    Mcp,
    Plugins,
    Mode,
    Model,
    New,
    Resume,
    Rewind,
    Skill {
        /// `skillName` (empty when none was given).
        skill_name: String,
        /// `task`.
        task: String,
    },
    Goal,
    Dwf,
}

impl KnownSlashCommand {
    /// The `name` string.
    pub fn as_str(&self) -> &'static str {
        match self {
            KnownSlashCommand::Compact => "compact",
            KnownSlashCommand::Effort => "effort",
            KnownSlashCommand::Expert => "expert",
            KnownSlashCommand::Fork => "fork",
            KnownSlashCommand::Help => "help",
            KnownSlashCommand::Init => "init",
            KnownSlashCommand::Workflow => "workflow",
            KnownSlashCommand::Locale => "locale",
            KnownSlashCommand::Login => "login",
            KnownSlashCommand::Logout => "logout",
            KnownSlashCommand::Mcp => "mcp",
            KnownSlashCommand::Plugins => "plugins",
            KnownSlashCommand::Mode => "mode",
            KnownSlashCommand::Model => "model",
            KnownSlashCommand::New => "new",
            KnownSlashCommand::Resume => "resume",
            KnownSlashCommand::Rewind => "rewind",
            KnownSlashCommand::Skill { .. } => "skill",
            KnownSlashCommand::Goal => "goal",
            KnownSlashCommand::Dwf => "dwf",
        }
    }
}

/// `SlashCommand`: `name` is `None` for `type: "unknown"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    /// `args`.
    pub args: String,
    /// `name`.
    pub name: Option<KnownSlashCommand>,
    /// `rawName`: the name as typed, in lower case.
    pub raw_name: String,
}

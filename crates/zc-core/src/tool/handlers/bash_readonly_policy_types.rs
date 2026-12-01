//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-types.ts`: the
//! shape of one read-only command policy.
//!
//! The original's `safeFlags` is a record from flag to kind; here a `FlagSet` lists the flags of
//! each kind (space separated), generated from the original's resolved records (spreads applied,
//! later keys winning) by lanes/t2/readonly_tables_gen.ts. Lookup gives the same kind for every
//! flag. `regex` holds the source of the original's regular expression (no flags in any policy).

/// What may follow a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeFlagValue {
    /// `{}`: exactly the text `{}`.
    Braces,
    /// `EOF`: exactly the text `EOF`.
    Eof,
    /// `char`: one UTF-16 unit.
    Char,
    /// `none`: no value.
    None,
    /// `number`: digits.
    Number,
    /// `optionalString`: anything, not consumed.
    OptionalString,
    /// `string`: any value.
    String,
}

/// The flags a policy allows, by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagSet {
    pub none: &'static str,
    pub string: &'static str,
    pub number: &'static str,
    pub optional_string: &'static str,
    pub char_: &'static str,
    pub braces: &'static str,
    pub eof: &'static str,
}

impl FlagSet {
    /// No flags.
    pub const EMPTY: FlagSet = FlagSet {
        none: "",
        string: "",
        number: "",
        optional_string: "",
        char_: "",
        braces: "",
        eof: "",
    };

    /// `safeFlags[flag]`.
    pub fn get(&self, flag: &str) -> Option<SafeFlagValue> {
        let groups = [
            (self.none, SafeFlagValue::None),
            (self.string, SafeFlagValue::String),
            (self.number, SafeFlagValue::Number),
            (self.optional_string, SafeFlagValue::OptionalString),
            (self.char_, SafeFlagValue::Char),
            (self.braces, SafeFlagValue::Braces),
            (self.eof, SafeFlagValue::Eof),
        ];
        groups
            .iter()
            .find(|(names, _)| names.split(' ').any(|name| name == flag))
            .map(|(_, kind)| *kind)
    }
}

/// `additionalCommandIsDangerousCallback(commandText, argsAfterPrefix)`.
pub type DangerousCommandCallback = fn(&str, &[String]) -> bool;

/// `BashReadonlyCommandPolicy`.
#[derive(Debug, Clone, Copy)]
pub struct BashReadonlyCommandPolicy {
    pub additional_command_is_dangerous_callback: Option<DangerousCommandCallback>,
    pub allow_any_args: bool,
    pub allow_compact_numeric_count_flag: bool,
    pub command_only: bool,
    pub regex: Option<&'static str>,
    /// `undefined`, `true` or `false` (only `false` changes anything).
    pub respects_double_dash: Option<bool>,
    pub safe_flags: Option<&'static FlagSet>,
}

impl BashReadonlyCommandPolicy {
    /// A policy with nothing set.
    pub const EMPTY: BashReadonlyCommandPolicy = BashReadonlyCommandPolicy {
        additional_command_is_dangerous_callback: None,
        allow_any_args: false,
        allow_compact_numeric_count_flag: false,
        command_only: false,
        regex: None,
        respects_double_dash: None,
        safe_flags: None,
    };
}

/// The short name the generated tables use.
pub(crate) type P = BashReadonlyCommandPolicy;

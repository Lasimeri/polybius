//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy.ts`: the barrel
//! of the read-only policy.

pub use super::bash_readonly_policy_argv::{
    evaluate_bash_readonly_policy, has_known_bash_write_option,
};
pub use super::bash_readonly_policy_callbacks::is_sed_in_place_option;

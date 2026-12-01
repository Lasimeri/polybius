//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-multiword-core.ts`:
//! read-only multi-word commands of docker and `gh auth`. Generated from the original's values
//! by lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_callbacks::{docker_command_is_dangerous, gh_command_is_dangerous};
use super::bash_readonly_policy_flags::{DOCKER_INSPECT_SAFE_FLAGS, DOCKER_LOGS_SAFE_FLAGS};
use super::bash_readonly_policy_types::{FlagSet, P};

pub const READONLY_MULTIWORD_POLICY_ENTRIES_CORE: &[(&str, P)] = &[
    (
        "docker inspect",
        P {
            additional_command_is_dangerous_callback: Some(docker_command_is_dangerous),
            safe_flags: Some(&DOCKER_INSPECT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "docker logs",
        P {
            additional_command_is_dangerous_callback: Some(docker_command_is_dangerous),
            safe_flags: Some(&DOCKER_LOGS_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "gh auth status",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-a --active",
                string: "-h --hostname --json",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
];

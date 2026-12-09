//! Port of `apps/zcode-cli/packages/core/src/context/index.ts` (17 lines): the context builder
//! barrel, with the section builders the original exports for its tests.

pub use super::builder::*;
pub use super::types::*;
pub use super::utils::*;

pub use super::sections::cli_prefix::build_cli_prefix_section;
pub use super::sections::current_date::build_current_date_section;
pub use super::sections::desktop::build_desktop_context_section;
pub use super::sections::env_info::{build_env_info_section, build_git_system_context_section};
pub use super::sections::identity::build_identity_section;
pub use super::sections::memory::build_memory_section;
pub use super::sections::skills::build_skills_section;
pub use super::sections::workflow_actor::build_workflow_actor_identity_section;

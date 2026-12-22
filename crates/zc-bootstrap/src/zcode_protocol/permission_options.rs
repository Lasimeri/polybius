//! Port of `apps/zcode-cli/packages/bootstrap/src/zcode-protocol/permission-options.ts` (8
//! lines): the permission options under the old protocol's name.

pub use crate::permission_options::{
    PERMISSION_DENIED_BY_USER_CONTENT, SESSION_ALLOW_PERMISSION_OPTION_KIND,
    build_permission_denied_content, build_protocol_permission_options,
    build_session_permission_updates, to_legacy_permission_options_policy,
};

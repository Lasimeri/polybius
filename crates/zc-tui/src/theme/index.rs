//! Port of `apps/zcode-cli/packages/tui/src/theme/index.ts` (19 lines): a barrel that re-exports
//! the theme modules `defaults`, `legacy-palette`, `state`, `terminal` and `types`.
//!
//! Empty on purpose: its five siblings (`theme/defaults.rs`, `legacy_palette.rs`, `state.rs`,
//! `terminal.rs`, `types.rs`) are not ported and belong to no lane yet (not in lane t16's file
//! list), so there is nothing to re-export. When they are ported this file gets one
//! `pub use super::<module>::{...};` line per export of the original.

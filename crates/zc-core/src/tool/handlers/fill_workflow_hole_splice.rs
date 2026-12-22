//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/fill-workflow-hole-splice.ts` (28
//! lines): the effective script a fill would produce, for the approval preview only. The
//! dynamic-workflow package collects the sites of the stored script and splices the body in at
//! the hole; any failure (a script that no longer parses, an unknown hole) answers `undefined`
//! and the preview is skipped.
//!
//! The site collection walks the script's syntax tree and stays JavaScript (ruling R-T14-1,
//! reached through `zc_dwf::index::hole_splice_sites`); `spliceHoleBody` itself is ported into
//! zc-dwf (ruling R-T14-2). Difference: with no script walker installed in the process the
//! preview is `None` (no preview recorded, the approval asks without a display), the original's
//! answer when the splice is not possible.

/// `spliceHoleBodyPreview(scriptText, holeSiteId, body)`.
pub fn splice_hole_body_preview(
    script_text: &str,
    hole_site_id: &str,
    body: &str,
) -> Option<String> {
    zc_dwf::index::splice_hole_body_text(script_text, hole_site_id, body)
        .ok()
        .flatten()
}

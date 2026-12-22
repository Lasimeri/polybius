//! Port of `apps/zcode-cli/packages/tui/src/app-locale.ts`: the TUI's default copy (English).

use zc_i18n::index::get_zcode_copy;
pub use zc_i18n::types::TuiCopy;

/// `DEFAULT_TUI_COPY`: the `en-US` texts of the TUI.
pub fn default_tui_copy() -> &'static TuiCopy {
    &get_zcode_copy(Some("en-US"), None).tui
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_copy_is_english() {
        let copy = default_tui_copy();
        assert_eq!(copy.sidebar.sections.todos, "Todos");
        assert_eq!((copy.sidebar.todos.more)(3), "+3 more");
    }
}

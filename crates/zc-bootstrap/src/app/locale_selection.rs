//! Port of `apps/zcode-cli/packages/bootstrap/src/app/locale-selection.ts` (10 lines).

use zc_adapters::config::config_factory::ConfigResult;

/// `getLocaleConfigPath(configResult)`: the file the interface language is written to, the
/// project's own when it sets one already.
pub fn get_locale_config_path(config_result: &ConfigResult) -> String {
    let project = &config_result.sources.project;
    match project.ui_locale_path.as_deref() {
        Some(path) if project.loaded && project.has_ui_locale && !path.is_empty() => {
            path.to_string()
        }
        _ => config_result.sources.user.path.clone(),
    }
}

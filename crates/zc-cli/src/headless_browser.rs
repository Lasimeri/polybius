//! Port of `apps/zcode-cli/packages/cli/src/headless-browser.ts` (20 lines): the browser of
//! `--browser-use=headless`.
//!
//! STAND-IN for one call: the managed browser runtime (`createManagedCdpBrowserRuntime` of the
//! adapters, with sea_playwright_runtime.rs) is not ported yet, so asking for it is an error that
//! says so. Without the option there is no browser, as in the original.

use zc_shared_types::index::{BrowserUse, GlobalOptions};

/// The error of `--browser-use=headless` in this build.
pub const HEADLESS_BROWSER_UNAVAILABLE_ERROR: &str =
    "Browser Use (--browser-use=headless) is not available in this build.";

/// `createCliHeadlessBrowserRuntime(options, deps)`: `Ok` when no browser is asked for.
pub fn create_cli_headless_browser_runtime(options: &GlobalOptions) -> Result<(), String> {
    match options.browser_use {
        Some(BrowserUse::Headless) => Err(HEADLESS_BROWSER_UNAVAILABLE_ERROR.to_string()),
        None => Ok(()),
    }
}

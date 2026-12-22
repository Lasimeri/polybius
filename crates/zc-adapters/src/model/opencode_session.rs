//! Port of `apps/zcode-cli/packages/adapters/src/model/opencode-session.ts` (18 lines). `new URL`
//! is `zc_net::url::Url::parse` (WHATWG parsing; its hostname is lower case already).

use zc_net::url::Url;

const OPENCODE_ROOT_DOMAIN: &str = "opencode.ai";
const OPENCODE_GO_PATH: &str = "/zen/go/v1";

/// `isOpenCodeGoBaseUrl`.
pub fn is_open_code_go_base_url(base_url: Option<&str>) -> bool {
    let Some(trimmed) = base_url.map(str::trim).filter(|t| !t.is_empty()) else {
        return false;
    };
    let Ok(url) = Url::parse(trimmed) else {
        return false;
    };
    let hostname = url.hostname().to_lowercase();
    let path = url.pathname().trim_end_matches('/').to_lowercase();
    (hostname == OPENCODE_ROOT_DOMAIN || hostname.ends_with(&format!(".{OPENCODE_ROOT_DOMAIN}")))
        && path == OPENCODE_GO_PATH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_go_path_on_the_domain_and_its_subdomains() {
        assert!(is_open_code_go_base_url(Some(
            " https://opencode.ai/zen/go/v1/ "
        )));
        assert!(is_open_code_go_base_url(Some(
            "https://API.opencode.ai/Zen/Go/v1"
        )));
        assert!(!is_open_code_go_base_url(Some(
            "https://opencode.ai/zen/v1"
        )));
        assert!(!is_open_code_go_base_url(Some("not a url")));
        assert!(!is_open_code_go_base_url(None));
    }
}

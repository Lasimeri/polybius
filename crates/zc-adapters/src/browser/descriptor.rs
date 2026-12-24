//! Port of `apps/zcode-cli/packages/adapters/src/browser/descriptor.ts` (33 lines): how the managed
//! headless Chromium describes itself to the browser client.

use zc_contracts::interfaces::browser_control_port::{
    BrowserBackendCapabilities, BrowserBackendDescriptor, BrowserBackendType,
};

/// The members of the client's API that this browser does not have.
const UNSUPPORTED: [&str; 9] = [
    "BrowserUser.openTabs",
    "BrowserUser.history",
    "PlaywrightAPI.waitForEvent",
    "PlaywrightDownload.path",
    "PlaywrightFileChooser.setFiles",
    "PlaywrightLocator.downloadMedia",
    "PlaywrightLocator.evaluate",
    "CUAAPI.downloadMedia",
    "DomCUAAPI.downloadMedia",
];

const METADATA: [(&str, &str); 3] = [
    ("provider", "zcode-cli"),
    ("launchMode", "managed"),
    ("headless", "true"),
];

/// The descriptor of the managed browser `browser_id` in its `generation`.
pub fn create_managed_cdp_descriptor(
    browser_id: &str,
    generation: i64,
) -> BrowserBackendDescriptor {
    let overrides = UNSUPPORTED.map(|member| (member.to_string(), false.into()));
    let metadata = METADATA.map(|(key, value)| (key.to_string(), value.into()));
    BrowserBackendDescriptor {
        id: browser_id.to_string(),
        generation,
        type_: BrowserBackendType::Cdp,
        name: "ZCode Headless Chromium".to_string(),
        capabilities: BrowserBackendCapabilities {
            browser: Some(Vec::new()),
            tab: Some(Vec::new()),
        },
        api_support_overrides: Some(overrides.into_iter().collect()),
        metadata: Some(metadata.into_iter().collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The descriptors of lanes/t18/browser_request_probe.out, key order included.
    #[test]
    fn the_descriptor_is_the_originals() {
        let mut seen = 0;
        for line in include_str!("../../../../lanes/t18/browser_request_probe.out").lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            if row["kind"] != "descriptor" {
                continue;
            }
            seen += 1;
            let (id, generation) = (row["id"].as_str(), row["generation"].as_i64());
            let found = create_managed_cdp_descriptor(id.unwrap(), generation.unwrap());
            assert_eq!(
                serde_json::to_string(&found).unwrap(),
                row["value"].to_string()
            );
        }
        assert_eq!(seen, 2);
    }
}

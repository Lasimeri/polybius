//! Port of `packages/zcode-cua/broker-helper-constants.js` (5 lines): the names of the helper
//! application, which no build of the original's open source carries.
//!
//! Proven by the `constant` rows of lanes/t26/cua_helper_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

pub const HELPER_APP_NAME: &str = "ZCode Computer Use.app";
pub const DEV_HELPER_APP_NAME: &str = "ZCode Computer Use Dev.app";
pub const HELPER_DISPLAY_NAME: &str = "ZCode Computer Use";
pub const HELPER_BUNDLE_ID: &str = "dev.zcode.cua-helper";
pub const DEV_CUA_HELPER_BUNDLE_ID: &str = "dev.zcode.cua-helper.dev";

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/cua_helper_probe.out");

    #[test]
    fn the_names_are_those_of_the_original() {
        let own = [
            ("DEV_CUA_HELPER_BUNDLE_ID", DEV_CUA_HELPER_BUNDLE_ID),
            ("DEV_HELPER_APP_NAME", DEV_HELPER_APP_NAME),
            ("HELPER_APP_NAME", HELPER_APP_NAME),
            ("HELPER_BUNDLE_ID", HELPER_BUNDLE_ID),
            ("HELPER_DISPLAY_NAME", HELPER_DISPLAY_NAME),
        ];
        let mut found = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            let Some((name, value)) = own.iter().find(|it| row["name"] == it.0) else {
                continue;
            };
            assert_eq!(row["value"], *value, "{name}");
            found += 1;
        }
        assert_eq!(found, own.len());
    }
}

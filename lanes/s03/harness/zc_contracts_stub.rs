//! Stand-in for the two `zc_contracts::config` enums that `zc-i18n` uses, copied from
//! `crates/zc-contracts/src/config/index.rs`. Only the i18n harness compiles this file.

pub mod config {
    use serde::{Deserialize, Serialize};

    /// `"en-US" | "zh-CN" | "fa-IR"`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum SupportedLocale {
        /// `"en-US"`
        #[serde(rename = "en-US")]
        EnUs,
        /// `"zh-CN"`
        #[serde(rename = "zh-CN")]
        ZhCn,
        /// `"fa-IR"`
        #[serde(rename = "fa-IR")]
        FaIr,
    }

    /// `SupportedLocale | "auto"`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub enum UiLocale {
        /// `"en-US"`
        #[serde(rename = "en-US")]
        EnUs,
        /// `"zh-CN"`
        #[serde(rename = "zh-CN")]
        ZhCn,
        /// `"fa-IR"`
        #[serde(rename = "fa-IR")]
        FaIr,
        /// `"auto"`
        #[serde(rename = "auto")]
        Auto,
    }
}

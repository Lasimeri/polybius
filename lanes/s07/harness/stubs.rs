//! Stand-ins for zc-shared files that no lane has written yet (the names are the ones
//! docs/PORTING.md section 3 predicts). Each is the TypeScript transcribed as the owning lane
//! will write it; replaced by the real file as soon as that exists.

pub mod plugin_marketplaces {
    /// `ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID` of `plugin-marketplaces.ts`.
    pub const ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID: &str = "zcode-plugins-official";
}

pub mod zcode_endpoint {
    /// `DEFAULT_ZCODE_ENDPOINT_ORIGIN` of `zcodeEndpoint.ts`.
    pub const DEFAULT_ZCODE_ENDPOINT_ORIGIN: &str = "https://zcode.z.ai";
}

pub mod cloud_content {
    use zc_schema::{Schema, enum_, object, string};

    /// `cloudButtonThemeSchema` of `cloudContent.ts`.
    pub fn cloud_button_theme_schema() -> Schema {
        object([
            (
                "variant",
                enum_(&[
                    "",
                    "default",
                    "outline",
                    "secondary",
                    "ghost",
                    "destructive",
                    "warning",
                    "link",
                ])
                .optional()
                .transform(|value| match value.as_str() {
                    Some(text) if !text.is_empty() => value.clone(),
                    _ => serde_json::Value::String("default".to_owned()),
                }),
            ),
            ("class", string().max(512).optional()),
            ("style", string().max(512).optional()),
        ])
    }
}

pub mod rewards_embedded {
    use serde::{Deserialize, Serialize};
    use zc_schema::{Schema, enum_, number, object};

    /// `rewardsContextSchema` of `rewardsEmbedded.ts`.
    pub fn rewards_context_schema() -> Schema {
        object([
            ("theme", enum_(&["zai-light", "zai-dark"])),
            ("locale", enum_(&["zh-CN", "en-US", "fa-IR"])),
            (
                "auth",
                object([
                    ("status", enum_(&["ready", "anonymous"])),
                    ("provider", enum_(&["zai", "bigmodel"]).nullable()),
                    ("revision", number().int().nonnegative()),
                ]),
            ),
        ])
    }

    /// The theme of a rewards page.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum RewardsTheme {
        /// `"zai-light"`
        #[serde(rename = "zai-light")]
        ZaiLight,
        /// `"zai-dark"`
        #[serde(rename = "zai-dark")]
        ZaiDark,
    }

    /// The locale of a rewards page.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum RewardsLocale {
        /// `"zh-CN"`
        #[serde(rename = "zh-CN")]
        ZhCn,
        /// `"en-US"`
        #[serde(rename = "en-US")]
        EnUs,
        /// `"fa-IR"`
        #[serde(rename = "fa-IR")]
        FaIr,
    }

    /// `auth.status`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum RewardsAuthStatus {
        /// `"ready"`
        Ready,
        /// `"anonymous"`
        Anonymous,
    }

    /// `auth.provider`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum RewardsAuthProvider {
        /// `"zai"`
        Zai,
        /// `"bigmodel"`
        Bigmodel,
    }

    /// `auth`.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RewardsAuth {
        /// The status.
        pub status: RewardsAuthStatus,
        /// The provider.
        pub provider: Option<RewardsAuthProvider>,
        /// The revision.
        pub revision: u64,
    }

    /// `RewardsContext`.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RewardsContext {
        /// The theme.
        pub theme: RewardsTheme,
        /// The locale.
        pub locale: RewardsLocale,
        /// The auth state.
        pub auth: RewardsAuth,
    }
}

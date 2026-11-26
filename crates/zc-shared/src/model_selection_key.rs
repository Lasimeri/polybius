//! Port of `packages/shared/src/model-selection-key.ts`: the stable keys of a model supplier
//! (`native:<provider>`, `custom:<id>`, `ghost:<provider>:<reason>:<identity>`).
//!
//! Differences from the TypeScript:
//! - `resolveSupplierKeyFromModelDisplayValue` takes `value: string | boolean | undefined`.
//!   `String(value ?? "")` of a boolean (`"true"`, `"false"`) never starts with `custom:`, so
//!   the Rust function takes `Option<&str>` and a caller holding a boolean passes its text.
//! - `fnv1a32` walks the characters of a Rust string; JavaScript would visit a lone surrogate
//!   as its own code point, but a Rust string cannot hold one (it was replaced by U+FFFD when
//!   the string was built).

use crate::custom_model_value::{decode_custom_model_value, encode_uri_component};
use crate::model_selection_types::ModelSelectionGhostReason;
use crate::zcode_task_types_core::ZCodeProvider;

/// The prefix of the key of a native supplier.
pub const NATIVE_SUPPLIER_KEY_PREFIX: &str = "native:";
/// The prefix of the key of a custom supplier.
pub const CUSTOM_SUPPLIER_KEY_PREFIX: &str = "custom:";
/// The prefix of the key of a ghost supplier.
pub const GHOST_SUPPLIER_KEY_PREFIX: &str = "ghost:";

const MAX_ENCODED_GHOST_IDENTITY_LENGTH: usize = 160;

/// FNV-1a over the code points of `value`, 32 bits.
fn fnv1a32(value: &str, seed: u32) -> u32 {
    let mut hash = seed;
    for ch in value.chars() {
        hash ^= u32::from(ch);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn hash12(value: &str) -> String {
    let high = format!("{:08x}", fnv1a32(value, 0x811c_9dc5));
    let low = format!("{:08x}", fnv1a32(value, 0x9e37_79b1));
    let mut joined = format!("{high}{low}");
    joined.truncate(12);
    joined
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
}

/// Trims a base URL and removes the slashes at its end.
pub fn normalize_supplier_base_url(base_url: &str) -> String {
    js_trim(base_url).trim_end_matches('/').to_string()
}

/// The key of the native supplier of a provider.
pub fn build_native_supplier_key(zcode_provider: ZCodeProvider) -> String {
    format!("{NATIVE_SUPPLIER_KEY_PREFIX}{}", zcode_provider.as_str())
}

/// The key of a custom supplier.
pub fn build_custom_supplier_key(provider_id: &str) -> String {
    format!("{CUSTOM_SUPPLIER_KEY_PREFIX}{}", js_trim(provider_id))
}

/// The identity part of a ghost key: the URI-encoded identity, or a stable digest when the
/// encoded form is longer than 160 characters.
pub fn build_ghost_supplier_identity(raw_identity: &str) -> String {
    let trimmed = js_trim(raw_identity);
    let encoded_identity = encode_uri_component(if trimmed.is_empty() {
        "unknown"
    } else {
        trimmed
    });
    if encoded_identity.len() <= MAX_ENCODED_GHOST_IDENTITY_LENGTH {
        return encoded_identity;
    }

    // A ghost identity may contain a long URL; appending it to the key would inflate the state
    // string and pollute logs. When it is too long it degrades to a stable digest so that
    // selectedSupplierKey does not grow without bound.
    format!("hash={}", hash12(raw_identity))
}

fn ghost_reason_text(reason: ModelSelectionGhostReason) -> &'static str {
    match reason {
        ModelSelectionGhostReason::Mismatch => "mismatch",
        ModelSelectionGhostReason::NoPreference => "no-preference",
        ModelSelectionGhostReason::ProvidersNotReady => "providers-not-ready",
        ModelSelectionGhostReason::UnresolvedConfig => "unresolved-config",
    }
}

/// The key of a ghost supplier.
pub fn build_ghost_supplier_key(
    zcode_provider: ZCodeProvider,
    reason: ModelSelectionGhostReason,
    raw_identity: &str,
) -> String {
    format!(
        "{GHOST_SUPPLIER_KEY_PREFIX}{}:{}:{}",
        zcode_provider.as_str(),
        ghost_reason_text(reason),
        build_ghost_supplier_identity(raw_identity)
    )
}

/// The supplier key of a model picker value: `custom:<provider>` for a custom model value,
/// the native key otherwise.
pub fn resolve_supplier_key_from_model_display_value(
    zcode_provider: ZCodeProvider,
    value: Option<&str>,
) -> String {
    let custom_model = decode_custom_model_value(value.unwrap_or(""));
    if let Some(custom_model) = custom_model.filter(|model| !model.provider_id.is_empty()) {
        return build_custom_supplier_key(&custom_model.provider_id);
    }

    build_native_supplier_key(zcode_provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below was printed by the original under `./x js`
    // (lanes/s09/probe_model_selection_key.ts).

    #[test]
    fn identities_are_encoded_or_digested() {
        let long = format!("https://example.com/{}", "a".repeat(200));
        let cases = [
            (
                "https://api.example.com/v1".to_string(),
                "https%3A%2F%2Fapi.example.com%2Fv1".to_string(),
            ),
            ("  spaced id  ".to_string(), "spaced%20id".to_string()),
            (String::new(), "unknown".to_string()),
            ("   ".to_string(), "unknown".to_string()),
            (
                "\u{e9}\u{4e2d}\u{1f600}".to_string(),
                "%C3%A9%E4%B8%AD%F0%9F%98%80".to_string(),
            ),
            (long, "hash=8cc1706c39cd".to_string()),
            ("x".repeat(160), "x".repeat(160)),
            ("x".repeat(161), "hash=2cd36207e216".to_string()),
            ("%".repeat(54), "hash=fd07718b2b15".to_string()),
            ("%".repeat(53), "%25".repeat(53)),
            ("\u{feff}\u{a0}abc\u{2028}".to_string(), "abc".to_string()),
            ("\u{85}abc".to_string(), "%C2%85abc".to_string()),
        ];
        for (raw, expected) in &cases {
            assert_eq!(&build_ghost_supplier_identity(raw), expected, "raw {raw:?}");
        }
    }

    #[test]
    fn ghost_keys_join_provider_reason_and_identity() {
        let long = format!("https://example.com/{}", "a".repeat(200));
        assert_eq!(
            build_ghost_supplier_key(
                ZCodeProvider::Glm,
                ModelSelectionGhostReason::Mismatch,
                "https://a.example/x?y=1"
            ),
            "ghost:glm:mismatch:https%3A%2F%2Fa.example%2Fx%3Fy%3D1"
        );
        assert_eq!(
            build_ghost_supplier_key(
                ZCodeProvider::Glm,
                ModelSelectionGhostReason::NoPreference,
                ""
            ),
            "ghost:glm:no-preference:unknown"
        );
        assert_eq!(
            build_ghost_supplier_key(
                ZCodeProvider::Glm,
                ModelSelectionGhostReason::ProvidersNotReady,
                &long
            ),
            "ghost:glm:providers-not-ready:hash=8cc1706c39cd"
        );
        assert_eq!(
            build_ghost_supplier_key(
                ZCodeProvider::Glm,
                ModelSelectionGhostReason::UnresolvedConfig,
                "a"
            ),
            "ghost:glm:unresolved-config:a"
        );
    }

    #[test]
    fn base_urls_lose_surrounding_blanks_and_trailing_slashes() {
        let cases = [
            ("https://a.example///", "https://a.example"),
            ("  https://a.example/path/  ", "https://a.example/path"),
            ("///", ""),
            ("", ""),
            ("a/b//", "a/b"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_supplier_base_url(input),
                expected,
                "input {input:?}"
            );
        }
    }

    #[test]
    fn display_values_resolve_to_custom_or_native_keys() {
        let cases = [
            (Some("custom:openai"), "custom:openai"),
            (Some("custom:openai:gpt-4"), "custom:openai"),
            (Some("custom:builtin:x:model"), "custom:builtin:x"),
            (Some("glm-5"), "native:glm"),
            (Some(""), "native:glm"),
            (None, "native:glm"),
            (Some("true"), "native:glm"),
            (Some("custom:"), "native:glm"),
        ];
        for (value, expected) in cases {
            assert_eq!(
                resolve_supplier_key_from_model_display_value(ZCodeProvider::Glm, value),
                expected,
                "value {value:?}"
            );
        }
    }

    #[test]
    fn prefixes_and_keys() {
        assert_eq!(build_native_supplier_key(ZCodeProvider::Glm), "native:glm");
        assert_eq!(
            build_custom_supplier_key("  my-provider "),
            "custom:my-provider"
        );
    }
}

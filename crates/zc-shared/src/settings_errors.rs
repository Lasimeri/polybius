//! Port of `packages/shared/src/settings-errors.ts`: the error code of a data base directory
//! inside the Windows install directory.
//!
//! Differences from the TypeScript: an `unknown` error is a JSON value (see `errors.rs`); a
//! caller holding a typed Rust error normalises it with `normalize_error_instance` and asks
//! [`is_normalized_data_base_dir_forbidden_windows_install_dir_error`].

use serde_json::Value;

use crate::errors::{NormalizedUnknownError, normalize_unknown_error};

/// The code of the error raised when the data base directory lies inside the Windows install
/// directory.
pub const DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE: &str =
    "DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR";

/// Whether a normalised error carries [`DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE`],
/// as its code or inside its message.
pub fn is_normalized_data_base_dir_forbidden_windows_install_dir_error(
    normalized: &NormalizedUnknownError,
) -> bool {
    normalized.code.as_deref() == Some(DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE)
        || normalized
            .message
            .contains(DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE)
}

/// Whether the error (any JSON-RPC error object, envelope, string, ...) is the forbidden data
/// base directory error.
pub fn is_data_base_dir_forbidden_windows_install_dir_error(error: &Value) -> bool {
    is_normalized_data_base_dir_forbidden_windows_install_dir_error(&normalize_unknown_error(error))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn recognises_the_code_directly_and_in_a_nested_envelope() {
        let code = DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE;
        assert!(is_data_base_dir_forbidden_windows_install_dir_error(
            &json!({"code": code, "message": "x"})
        ));
        assert!(is_data_base_dir_forbidden_windows_install_dir_error(
            &json!({"error": {"code": code, "message": "x"}})
        ));
    }

    #[test]
    fn recognises_the_code_inside_a_message() {
        let code = DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE;
        assert!(is_data_base_dir_forbidden_windows_install_dir_error(
            &json!(format!("failed: {code} (C:\\Program Files)"))
        ));
        assert!(is_data_base_dir_forbidden_windows_install_dir_error(
            &json!({"message": format!("{code}: nope")})
        ));
    }

    #[test]
    fn rejects_other_errors() {
        assert!(!is_data_base_dir_forbidden_windows_install_dir_error(
            &json!("boom")
        ));
        assert!(!is_data_base_dir_forbidden_windows_install_dir_error(
            &json!({"code": "ENOENT"})
        ));
        assert!(!is_data_base_dir_forbidden_windows_install_dir_error(
            &Value::Null
        ));
        assert!(!is_data_base_dir_forbidden_windows_install_dir_error(
            &json!(42)
        ));
    }

    #[test]
    fn a_typed_error_goes_through_the_normalised_form() {
        let code = DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE;
        let by_code = NormalizedUnknownError {
            message: "unrelated".to_owned(),
            code: Some(code.to_owned()),
        };
        assert!(is_normalized_data_base_dir_forbidden_windows_install_dir_error(&by_code));
        let by_message = NormalizedUnknownError {
            message: format!("[{code}]"),
            code: None,
        };
        assert!(is_normalized_data_base_dir_forbidden_windows_install_dir_error(&by_message));
    }
}

//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/paths.ts`: the default
//! location of the session database.
//!
//! `os.homedir()` throws when no home directory can be determined; here that is an `Err`.

use super::errors::StorageError;

/// `~/.polybius/cli/db/db.sqlite`.
pub fn get_default_session_db_path() -> Result<String, StorageError> {
    let home = zc_libs::fsx::home_dir().ok_or_else(|| {
        StorageError::error(
            "A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)",
        )
    })?;
    Ok(home
        .join(zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
        .join("cli")
        .join("db")
        .join("db.sqlite")
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_path_ends_in_the_cli_db_directory() {
        let path = get_default_session_db_path().expect("the test environment has a home");
        assert!(path.ends_with("/.polybius/cli/db/db.sqlite"), "{path}");
    }
}

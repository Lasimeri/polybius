//! Port of `apps/zcode-cli/packages/adapters/src/auth/credential-cipher.ts` (101 lines): the
//! AES-256-GCM cipher of the shared credential file (`enc:v1:<iv>.<tag>.<data>`, base64url
//! parts, key = SHA-256 of the secret).
//!
//! Differences:
//! - `options.env ?? process.env`: the environment record is a parameter (no process read).
//! - The fallback secret `zcode-credential-fallback:<platform>:<home>:<user>` takes the home
//!   directory, the platform and the user name from [`ZCodeCredentialCipherOptions`]; absent,
//!   the platform is the Node name of this build's OS and the user name comes from the password
//!   database (`userInfo()`), `unknown` when that fails (as in the original).
//! - The decrypt error of a key mismatch carries no `cause`.
//!
//! Probe: lanes/t22/auth_probe.ts (cipher rows: 10 of 10 equal in the tests below).

use std::collections::BTreeMap;

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use zc_libs::codec::{base64_decode_lenient, base64url_encode};

const ENCRYPTED_VALUE_PREFIX: &str = "enc:v1:";
const CREDENTIAL_CIPHER_IV_BYTES: usize = 12;
const CREDENTIAL_CIPHER_AUTH_TAG_BYTES: usize = 16;
const CREDENTIAL_SECRET_ENV_KEY: &str = "ZCODE_CREDENTIAL_SECRET";

/// The error of the cipher: the original's `Error` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialCipherError(pub String);

impl std::fmt::Display for CredentialCipherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CredentialCipherError {}

/// `ZCodeCredentialCipher`.
pub trait ZCodeCredentialCipher: Send + Sync {
    fn decrypt(&self, value: &str) -> Result<String, CredentialCipherError>;
    fn encrypt(&self, value: &str) -> Result<String, CredentialCipherError>;
}

/// `ZCodeCredentialCipherOptions`, with the process reads of the original as fields.
#[derive(Debug, Clone, Default)]
pub struct ZCodeCredentialCipherOptions {
    pub env: BTreeMap<String, String>,
    /// `homedir()`.
    pub home: String,
    /// `platform()`; `None` = this build's OS under its Node name.
    pub platform: Option<String>,
    /// `userInfo().username`; `None` = the password database entry of this process's user.
    pub username: Option<String>,
}

/// The AES-256-GCM cipher.
pub struct AesGcmCredentialCipher {
    key: LessSafeKey,
}

/// `createZCodeCredentialCipher(options)`.
pub fn create_zcode_credential_cipher(
    options: &ZCodeCredentialCipherOptions,
) -> AesGcmCredentialCipher {
    let secret = resolve_credential_secret(options);
    let digest = ring::digest::digest(&ring::digest::SHA256, secret.as_bytes());
    let unbound =
        UnboundKey::new(&AES_256_GCM, digest.as_ref()).expect("a SHA-256 digest is an AES-256 key");
    AesGcmCredentialCipher {
        key: LessSafeKey::new(unbound),
    }
}

/// `isEncryptedZCodeCredentialValue(value)`.
pub fn is_encrypted_zcode_credential_value(value: &str) -> bool {
    value.starts_with(ENCRYPTED_VALUE_PREFIX)
}

fn fail(text: &str) -> CredentialCipherError {
    CredentialCipherError(format!("Credential decrypt failed: {text}"))
}

impl ZCodeCredentialCipher for AesGcmCredentialCipher {
    fn decrypt(&self, value: &str) -> Result<String, CredentialCipherError> {
        let Some(payload) = value.strip_prefix(ENCRYPTED_VALUE_PREFIX) else {
            return Ok(value.to_string());
        };
        let parts: Vec<&str> = payload.split('.').collect();
        if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
            return Err(fail("invalid ciphertext format"));
        }
        let iv = base64_decode_lenient(parts[0]);
        let tag = base64_decode_lenient(parts[1]);
        let data = base64_decode_lenient(parts[2]);
        if iv.len() != CREDENTIAL_CIPHER_IV_BYTES {
            return Err(fail("invalid IV length"));
        }
        if tag.len() != CREDENTIAL_CIPHER_AUTH_TAG_BYTES {
            return Err(fail("invalid auth tag length"));
        }
        let mismatch = || fail("key mismatch or corrupted ciphertext");
        let nonce = Nonce::try_assume_unique_for_key(&iv).map_err(|_| mismatch())?;
        let mut in_out = data;
        in_out.extend_from_slice(&tag);
        let plain = self
            .key
            .open_in_place(nonce, Aad::empty(), &mut in_out)
            .map_err(|_| mismatch())?;
        // Buffer.toString("utf-8") replaces invalid sequences.
        Ok(String::from_utf8_lossy(plain).into_owned())
    }

    fn encrypt(&self, value: &str) -> Result<String, CredentialCipherError> {
        let mut iv = [0u8; CREDENTIAL_CIPHER_IV_BYTES];
        SystemRandom::new().fill(&mut iv).map_err(|_| {
            CredentialCipherError("Credential encrypt failed: no random bytes".into())
        })?;
        let mut in_out = value.as_bytes().to_vec();
        let tag = self
            .key
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut in_out)
            .map_err(|_| CredentialCipherError("Credential encrypt failed".into()))?;
        Ok(format!(
            "{ENCRYPTED_VALUE_PREFIX}{}.{}.{}",
            base64url_encode(&iv),
            base64url_encode(tag.as_ref()),
            base64url_encode(&in_out)
        ))
    }
}

/// The Node name of this build's OS (`process.platform`).
pub fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

#[cfg(unix)]
fn os_username() -> Option<String> {
    // SAFETY: getpwuid_r writes into the buffers given; the result pointer is checked.
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut buf = vec![0 as libc::c_char; 4096];
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(
            libc::getuid(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut result,
        );
        if rc != 0 || result.is_null() || pwd.pw_name.is_null() {
            return None;
        }
        Some(
            std::ffi::CStr::from_ptr(pwd.pw_name)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

#[cfg(not(unix))]
fn os_username() -> Option<String> {
    None
}

fn resolve_credential_secret(options: &ZCodeCredentialCipherOptions) -> String {
    if let Some(configured) = options.env.get(CREDENTIAL_SECRET_ENV_KEY) {
        let trimmed = configured.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let username = options
        .username
        .clone()
        .or_else(os_username)
        .unwrap_or_else(|| "unknown".to_string());
    let platform = options.platform.as_deref().unwrap_or(node_platform());
    format!(
        "zcode-credential-fallback:{platform}:{}:{username}",
        options.home
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher(secret: &str) -> AesGcmCredentialCipher {
        create_zcode_credential_cipher(&ZCodeCredentialCipherOptions {
            env: BTreeMap::from([(CREDENTIAL_SECRET_ENV_KEY.to_string(), secret.to_string())]),
            home: "/h".into(),
            ..Default::default()
        })
    }

    #[test]
    fn rows_of_the_probe() {
        let c = cipher("  probe-secret  ");
        let enc = c.encrypt("hello \u{e9}").unwrap();
        let lens: Vec<usize> = enc[7..].split('.').map(str::len).collect();
        assert_eq!((&enc[..7], lens), ("enc:v1:", vec![16, 22, 11]));
        assert_eq!(c.decrypt(&enc).unwrap(), "hello \u{e9}");
        assert_eq!(c.decrypt("plain").unwrap(), "plain");
        assert_eq!(
            (
                is_encrypted_zcode_credential_value(&enc),
                is_encrypted_zcode_credential_value("x")
            ),
            (true, false)
        );
        // The sample row: encrypted by the original under the same secret.
        let sample = "enc:v1:kx5qHEGaKwZ0goIV.ip_PzZYJlfg3iLj9-kekEg.oJvbxnli0Is";
        assert_eq!(c.decrypt(sample).unwrap(), "hello \u{e9}");
        let err = |v: &str| c.decrypt(v).unwrap_err().0;
        assert_eq!(
            err("enc:v1:a.b"),
            "Credential decrypt failed: invalid ciphertext format"
        );
        assert_eq!(
            err("enc:v1:AAAA.AAAAAAAAAAAAAAAAAAAAAA.AAAA"),
            "Credential decrypt failed: invalid IV length"
        );
        assert_eq!(
            err("enc:v1:AAAAAAAAAAAAAAAA.AAAA.AAAA"),
            "Credential decrypt failed: invalid auth tag length"
        );
        let mismatch = "Credential decrypt failed: key mismatch or corrupted ciphertext";
        assert_eq!(cipher("other").decrypt(sample).unwrap_err().0, mismatch);
        assert_eq!(cipher("  ").decrypt(sample).unwrap_err().0, mismatch);
    }

    #[test]
    fn fallback_secret_uses_the_options() {
        let options = ZCodeCredentialCipherOptions {
            home: "/home/u".into(),
            platform: Some("linux".into()),
            username: Some("u".into()),
            ..Default::default()
        };
        assert_eq!(
            resolve_credential_secret(&options),
            "zcode-credential-fallback:linux:/home/u:u"
        );
    }
}

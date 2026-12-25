//! Port of `packages/services/src/credential/providers/credentialCipherProvider.ts` (118 lines):
//! the AES-256-GCM cipher over the texts of the credential file.
//!
//! A stored text is `enc:v1:` + nonce + `.` + tag + `.` + cipher text, each base64url without
//! padding. The key is the SHA-256 of a secret: the variable `ZCODE_CREDENTIAL_SECRET` when it is
//! set and not empty, else `zcode-credential-fallback:<platform>:<home>:<user name>`. In this
//! process's own environment `POLYBIUS_CREDENTIAL_SECRET` is read first
//! ([`zc_shared::port_env::process_var`]).
//!
//! NOTHING HERE THAT HOLDS THE SECRET, THE KEY OR A PLAIN TEXT CAN BE PRINTED: none of these types
//! has a `Debug`, and no error names a value. A wrong key and damaged data are one reason. The
//! variable is read by `process_var` and not from `port_env::process_env`: that one panics on a
//! value that is not valid Unicode, and the text of its panic holds the value.
//!
//! Differences:
//! - The home directory, the platform and the user name can be handed in beside the environment.
//!   What is absent is this process's own, asked once when the provider is made.
//! - The error has no field for the code (`CREDENTIAL_DECRYPT_ERROR_CODE`):
//!   [`zc_shared::oauth::is_credential_decrypt_error`] knows it by the prefix of its message, the
//!   original's way for an error that lost its code.
//!
//! Read, not probed:
//! - Node's `homedir()` throws where the system knows no home directory; the port takes the empty
//!   text.
//! - The CLI's own cipher (apps/zcode-cli/packages/adapters/src/auth/credential-cipher.ts, ported in
//!   crates/zc-adapters) refuses an empty third part, which this one writes for an empty credential
//!   (lines 88 to 93), and trims the configured secret, which this one does not (lines 25 to 28): a
//!   secret with blanks at an end gives the two different keys.
//!
//! Proven by the 67 rows of lanes/t26/credential_cipher_probe.out, whose home, platform, user name
//! and secrets are invented (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::collections::BTreeMap;
use std::sync::Arc;

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::digest::{SHA256, digest};
use zc_libs::codec::{base64_decode_lenient, base64url_encode};
use zc_libs::{fsx, ids, node_os};
use zc_shared::errors::SharedError;
use zc_shared::oauth::CREDENTIAL_DECRYPT_ERROR_PREFIX;
use zc_shared::port_env;

const ENCRYPTED_VALUE_PREFIX: &str = "enc:v1:";
const CREDENTIAL_CIPHER_IV_BYTES: usize = 12;
const CREDENTIAL_CIPHER_AUTH_TAG_BYTES: usize = 16;
const CREDENTIAL_SECRET_ENV_KEY: &str = "ZCODE_CREDENTIAL_SECRET";

/// Line 92: the form of the cipher text is not legal.
const ILLEGAL_FORM: &str = "\u{5bc6}\u{6587}\u{683c}\u{5f0f}\u{975e}\u{6cd5}";
/// Line 100: the length of the nonce is not legal.
const ILLEGAL_IV_LENGTH: &str = "IV \u{957f}\u{5ea6}\u{975e}\u{6cd5}";
/// Line 104: the length of the tag is not legal.
const ILLEGAL_AUTH_TAG_LENGTH: &str = "AuthTag \u{957f}\u{5ea6}\u{975e}\u{6cd5}";
/// Line 114: the key does not fit or the cipher text is damaged.
const WRONG_KEY_OR_DAMAGED: &str =
    "\u{5bc6}\u{94a5}\u{4e0d}\u{5339}\u{914d}\u{6216}\u{5bc6}\u{6587}\u{5df2}\u{635f}\u{574f}";

/// Turns a credential into the text that is stored, and back.
pub trait CredentialCipherProvider: Send + Sync {
    fn encrypt(&self, value: &str) -> String;
    /// A text without the prefix of an encrypted one is answered as it is: an old plain value.
    fn decrypt(&self, value: &str) -> Result<String, SharedError>;
}

/// What the key is made from; an absent field is this process's own.
#[derive(Clone, Default)]
pub struct CredentialCipherProviderOptions {
    pub env: Option<BTreeMap<String, String>>,
    pub home: Option<String>,
    pub platform: Option<String>,
    pub user_name: Option<String>,
}

struct AesGcmCredentialCipher {
    key: LessSafeKey,
}

fn derive_cipher_key(secret: &str) -> LessSafeKey {
    let hash = digest(&SHA256, secret.as_bytes());
    let key = UnboundKey::new(&AES_256_GCM, hash.as_ref()).expect("a SHA-256 is an AES-256 key");
    LessSafeKey::new(key)
}

fn fallback_credential_secret(platform: &str, home: &str, user_name: Option<&str>) -> String {
    let user_name = user_name.unwrap_or("unknown");
    format!("zcode-credential-fallback:{platform}:{home}:{user_name}")
}

fn default_credential_secret(options: CredentialCipherProviderOptions) -> String {
    let configured = match options.env {
        Some(mut env) => env.remove(CREDENTIAL_SECRET_ENV_KEY),
        None => port_env::process_var(CREDENTIAL_SECRET_ENV_KEY),
    };
    if let Some(secret) = configured.filter(|secret| !secret.is_empty()) {
        return secret;
    }
    let platform = options
        .platform
        .unwrap_or_else(|| node_os::platform().to_string());
    let home = options.home.unwrap_or_else(|| {
        fsx::home_dir().map_or_else(String::new, |home| home.to_string_lossy().into_owned())
    });
    let user_name = options.user_name.or_else(node_os::user_name);
    fallback_credential_secret(&platform, &home, user_name.as_deref())
}

fn create_credential_decrypt_error(reason: &str) -> SharedError {
    SharedError::message(format!("{CREDENTIAL_DECRYPT_ERROR_PREFIX}{reason}"))
}

/// The cipher under the key that `options` give.
pub fn create_credential_cipher_provider(
    options: CredentialCipherProviderOptions,
) -> Arc<dyn CredentialCipherProvider> {
    Arc::new(AesGcmCredentialCipher {
        key: derive_cipher_key(&default_credential_secret(options)),
    })
}

impl AesGcmCredentialCipher {
    /// A nonce is used once under a key: outside the tests only `encrypt` calls this, with random
    /// bytes.
    fn encrypt_with_nonce(&self, nonce: [u8; CREDENTIAL_CIPHER_IV_BYTES], value: &str) -> String {
        let mut data = value.as_bytes().to_vec();
        let auth_tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut data,
            )
            .expect("a credential is shorter than the 64 GiB that one nonce can cover");
        format!(
            "{ENCRYPTED_VALUE_PREFIX}{}.{}.{}",
            base64url_encode(&nonce),
            base64url_encode(auth_tag.as_ref()),
            base64url_encode(&data),
        )
    }
}

impl CredentialCipherProvider for AesGcmCredentialCipher {
    fn encrypt(&self, value: &str) -> String {
        let nonce = ids::random_bytes(CREDENTIAL_CIPHER_IV_BYTES);
        let nonce = nonce.try_into().expect("as many bytes as were asked for");
        self.encrypt_with_nonce(nonce, value)
    }

    fn decrypt(&self, value: &str) -> Result<String, SharedError> {
        let Some(payload) = value.strip_prefix(ENCRYPTED_VALUE_PREFIX) else {
            return Ok(value.to_string());
        };
        // The third part may be empty: AES-GCM makes an empty cipher text of an empty text. The
        // original once took that for a missing part, and an entry without a key could then not be
        // read back, not even to undo a change.
        let parts: Vec<&str> = payload.split('.').collect();
        let [iv, auth_tag, cipher_text] = parts[..] else {
            return Err(create_credential_decrypt_error(ILLEGAL_FORM));
        };
        if iv.is_empty() || auth_tag.is_empty() {
            return Err(create_credential_decrypt_error(ILLEGAL_FORM));
        }

        let Ok(iv) = <[u8; CREDENTIAL_CIPHER_IV_BYTES]>::try_from(base64_decode_lenient(iv)) else {
            return Err(create_credential_decrypt_error(ILLEGAL_IV_LENGTH));
        };
        let auth_tag = base64_decode_lenient(auth_tag);
        if auth_tag.len() != CREDENTIAL_CIPHER_AUTH_TAG_BYTES {
            return Err(create_credential_decrypt_error(ILLEGAL_AUTH_TAG_LENGTH));
        }

        let mut data = base64_decode_lenient(cipher_text);
        data.extend_from_slice(&auth_tag);
        let plain_text = self
            .key
            .open_in_place(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut data)
            .map_err(|_| create_credential_decrypt_error(WRONG_KEY_OR_DAMAGED))?;
        Ok(String::from_utf8_lossy(plain_text).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use zc_shared::oauth::is_credential_decrypt_error;

    /// Written by the original over an invented world. Node 26.15.0; 24.14.0, which the original
    /// pins, is not measured.
    const RECORD: &str = include_str!("../../../../../lanes/t26/credential_cipher_probe.out");

    fn rows(kind: &str) -> (Value, Vec<Value>) {
        let mut rows = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"));
        let meta = rows.next().expect("the record has a first row");
        let rows = rows.filter(|row| row["kind"] == kind).collect();
        (meta["identities"].clone(), rows)
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("the field is a text")
    }

    /// The cipher of an invented identity; a user of `null` is one that the system does not know.
    fn cipher(identities: &Value, name: &Value) -> AesGcmCredentialCipher {
        let identity = &identities[text(name)];
        let field = |name: &str| identity[name].as_str().map(str::to_string);
        let env: BTreeMap<String, String> = field("secret")
            .map(|secret| (CREDENTIAL_SECRET_ENV_KEY.to_string(), secret))
            .into_iter()
            .collect();
        let secret = match (field("user"), env.is_empty()) {
            (None, true) => fallback_credential_secret(
                text(&identity["platform"]),
                text(&identity["home"]),
                None,
            ),
            (user_name, _) => default_credential_secret(CredentialCipherProviderOptions {
                env: Some(env),
                home: field("home"),
                platform: field("platform"),
                user_name,
            }),
        };
        AesGcmCredentialCipher {
            key: derive_cipher_key(&secret),
        }
    }

    #[test]
    fn a_text_is_stored_as_the_original_stores_it() {
        let (identities, rows) = rows("encrypt");
        let mut wrong = Vec::new();
        for row in &rows {
            let stored = text(&row["stored"]);
            let nonce = stored[ENCRYPTED_VALUE_PREFIX.len()..].split('.').next();
            let nonce = base64_decode_lenient(nonce.expect("a stored text has a nonce"));
            let nonce = nonce.try_into().expect("the nonce has twelve bytes");
            let ours = cipher(&identities, &row["identity"])
                .encrypt_with_nonce(nonce, text(&row["plain"]));
            if ours != stored {
                wrong.push(format!(
                    "{}: {} is stored as {ours}",
                    row["identity"], row["plain"]
                ));
            }
        }
        assert_eq!(rows.len(), 27);
        assert!(
            wrong.is_empty(),
            "{} wrong: {:?}",
            wrong.len(),
            wrong.first()
        );
    }

    #[test]
    fn a_stored_text_is_read_as_the_original_reads_it() {
        let (identities, rows) = rows("decrypt");
        let mut wrong = Vec::new();
        let mut errors = 0;
        for row in &rows {
            let ours = cipher(&identities, &row["identity"]).decrypt(text(&row["stored"]));
            let theirs = if row["error"].is_null() {
                Ok(text(&row["answer"]).to_string())
            } else {
                errors += 1;
                let message = text(&row["error"]["message"]);
                assert!(is_credential_decrypt_error(&json!({ "message": message })));
                Err(SharedError::Error {
                    name: text(&row["error"]["name"]).to_string(),
                    message: message.to_string(),
                })
            };
            if ours != theirs {
                wrong.push(format!("{}: {ours:?}", row["case"]));
            }
        }
        assert_eq!((rows.len(), errors), (40, 24));
        assert!(
            wrong.is_empty(),
            "{} wrong: {:?}",
            wrong.len(),
            wrong.first()
        );
    }

    #[test]
    fn every_text_gets_a_nonce_of_its_own_and_is_read_back() {
        let (identities, _) = rows("encrypt");
        let cipher = cipher(&identities, &json!("configured"));
        for plain in ["", "hello"] {
            let stored = cipher.encrypt(plain);
            assert_ne!(stored, cipher.encrypt(plain));
            assert_eq!(cipher.decrypt(&stored), Ok(plain.to_string()), "{stored}");
        }
    }

    /// Asks this process's own values and says only whether they are the ones that were taken.
    #[test]
    fn what_is_absent_is_this_processs_own() {
        let ours = create_credential_cipher_provider(CredentialCipherProviderOptions::default());
        let secret = port_env::process_var(CREDENTIAL_SECRET_ENV_KEY);
        let named = create_credential_cipher_provider(CredentialCipherProviderOptions {
            env: Some(
                secret
                    .map(|secret| (CREDENTIAL_SECRET_ENV_KEY.to_string(), secret))
                    .into_iter()
                    .collect(),
            ),
            home: fsx::home_dir().map(|home| home.to_string_lossy().into_owned()),
            platform: Some(node_os::platform().to_string()),
            user_name: node_os::user_name().or_else(|| Some("unknown".to_string())),
        });
        let read = named.decrypt(&ours.encrypt("hello"));
        assert!(read.is_ok_and(|text| text == "hello"), "another key");
    }
}

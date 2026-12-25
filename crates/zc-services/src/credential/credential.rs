//! Port of `packages/services/src/credential/credential.ts` (19 lines): the contract of the
//! credential service.
//!
//! Proven by credential_service.rs, which implements it.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Reads and writes credentials by key. How they are encrypted and where they lie is the
/// implementation's own affair; a caller sees neither.
pub trait ICredentialService: Send + Sync {
    /// `None` when nothing is stored under the key.
    fn load(&self, key: &str) -> Result<Option<String>, SharedError>;
    fn save(&self, key: &str, value: &str) -> Result<(), SharedError>;
    fn delete(&self, key: &str) -> Result<(), SharedError>;
}

pub const I_CREDENTIAL_SERVICE: ServiceDescriptor<dyn ICredentialService> =
    create_service_descriptor(ServiceChannels::Credential.as_str());

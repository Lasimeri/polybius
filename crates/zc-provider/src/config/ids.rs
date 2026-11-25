//! Port of `packages/provider/src/config/ids.ts`: the identifier types of the provider
//! configuration. They are plain strings; the TypeScript gives them no brand.

/// The identity of a provider (an entry of the registry, built in or personal).
pub type ProviderId = String;

/// The identity of a provider template (a built-in preset a personal provider is created from).
pub type ProviderTemplateId = String;

/// The identity of a model inside one provider.
pub type ModelId = String;

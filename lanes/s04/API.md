# Lane s04: decisions for `zc-provider::config` and `zc-provider-node` (for lanes s03 and s05)

Everything below is what the files of lane s04 define or will define. Items marked (draft) may still
move; the final state is in the files themselves.

## Ids and the crate error

- `config::ids`: `pub type ProviderId = String; ProviderTemplateId = String; ModelId = String;`
- `config::schema_validation::ProviderConfigError { Schema(zc_schema::SchemaError), Failed(String) }`
  (`Display` = `ZodError.message` or the plain message; `From<zc_schema::SchemaError>`;
  `std::error::Error`). It is the error of every throwing function of my `config/*` files
  (constructors of `ProviderConfig` / `ProviderConfigMap` / `ProviderTemplateMap`, `parse_*`,
  `ModelConfigRules::set_exact`, `to_*_json`). The TypeScript throws plain `Error` and `ZodError`;
  there is no error class in the package. s03: wrap it with a `From<ProviderConfigError>` arm.
- `validate_config_schema(schema: &Schema, value: &Value, path: &[String], option_spec: bool)
  -> Vec<ConfigValidationIssue>`; `ConfigValidationIssue` / its code enum are s03's
  (`config_overlay.rs`), I use the TypeScript fields `code`, `path`, `message`.

## Three-state fields

`x?: T | null` is `zc_json::Maybe<T>` (`Absent` = inherit, `Null` = explicit null, `Value`),
`x?: T` is `Option<T>`. `overlayValue(base, next)` is `next.or(base)` (`Maybe::or`, `Option::or`).

## Classes (provider_config.rs, model_config.rs)

A TypeScript class with `readonly` fields and `Object.freeze` is a plain struct with `pub` fields
(ownership is the freeze); `new X(input)` is `X::new(XInput)` (`Result` only where the TypeScript
constructor throws: `ProviderConfig`, `ProviderConfigMap`, `ProviderTemplateMap`). `toJSON()` is
`to_json(&self) -> XObject` (the serde struct of the inferred type, keys in the TS order, absent
fields skipped). Classes do not implement `Serialize`; call `to_json()`.
`overlay(&self, next: &Self) -> Self` and `validate_complete(&self, path: &[String]) ->
Vec<ConfigValidationIssue>` come from the `ConfigOverlay` trait of s03 (`config_overlay.rs`).

| TypeScript | Rust |
|---|---|
| `ProviderApiType`, `ProviderGroup`, `ZhipuAccountMode`, `ProviderVisibility` | enums, `serde(rename = "kebab-case value")` |
| `ApiKeyAccessConfig`, `ZhipuAccountAccessConfig` | structs; `ProviderAccessConfig { ApiKey(..), ZhipuAccount(..) }` |
| `ProviderAccessConfigObject` | `#[serde(untagged)] enum { ApiKey(ApiKeyAccessConfigObject), ZhipuAccount(..) }` |
| `ProviderApiConfig`, `ProviderConfig`, `ProviderTemplate` | structs (`provider_config.rs`) |
| `ProviderConfigObject`, `ProviderApiConfigInput`, `ProviderLogoRef` | serde structs |
| `ProviderTemplateMap`, `ProviderConfigMap` | immutable ordered maps; `get`, `has`, `keys`, `entries`, `set`, `delete`, `overlay`, ... return owned values |
| `ProviderConfigRule` | `{ provider_id, template_id: Maybe<String>, provider_name: Maybe<String>, enabled: Option<bool>, config: ProviderConfig }` |
| `ModelConfig`, `ModelPropertiesConfig`, `ModelOptionSpecsConfig`, ... | structs (`model_config.rs`); `ModelConfig::empty()`, `ModelConfig::from_data(ModelConfigObject)` |
| `ModelConfigRule` (union with in-memory `type`) | `enum ModelConfigRule { ProviderModel(..), ManualProviderModel(..), TemplateModel(..), Model(..), ModelApi(..), ProviderSite(..) }`, `rule.type_str()` |
| `ModelConfigRules` | immutable, `resolve`, `set_exact`, `delete_exact`, `rename_exact_model`, `delete_exact_for_provider`, `get_exact`, `get_exact_rule`, `to_zcode_builtin_json`, `to_personal_json` |

## Parse functions (schema.rs)

`parse_provider_config_map(&Value) -> Result<ProviderConfigMap, ProviderConfigError>`, and the same
shape for `parse_zcode_builtin_provider_config_map`, `parse_provider_template_map`,
`parse_zcode_builtin_provider_config_rules` (returns a pair struct), `parse_personal_provider_config_map`,
`parse_account_provider_config_map`, `parse_provider_config`, `parse_model_config`,
`parse_zcode_builtin_model_config_rules`, `parse_personal_model_config_rules`.

## What lane s04 assumes from s03 (provider crate) and s05 (provider-node)

(draft, to be replaced by what the files really say before s04 finishes)

- `ProviderSource<T>`: `read(&self, cancel: &CancelToken) -> Result<T, ProviderSourceError>` and
  `on_did_change(&self, listener: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription`.
- `ProviderConfigLayerSnapshot { revision, providers, provider_templates: Option<..>, models,
  provider_order: Option<Vec<String>>, default_model_selection: Option<ModelSelection> }` and
  `ProviderConfigLayerUpdate` without `revision`.

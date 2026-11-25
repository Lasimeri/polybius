# Lane q3 status

Where I am: porting zc-provider (config layer done, next sources/resolver/registry). zc-shared does
not compile yet (140 errors, lanes q1/q2), so no file below is type-checked. TS source used:
/path/to/polybius-dev/Source_Examples/ZCodium (the brief's ZCodium/ path does not exist).

## zc-provider

| file | state |
|---|---|
| config/ids.rs | unverified: crate not checkable (zc-shared) |
| owned_order.rs | unverified: crate not checkable |
| config_overlay.rs | unverified: crate not checkable |
| account_provider_state.rs | unverified: needs zc_shared::account_provider_state::AccountProviderUnavailableReason (q1) |
| config/schema_validation.rs | unverified: crate not checkable |
| config/provider_data_schema.rs | unverified: crate not checkable |
| config/manual_model_config.rs | unverified: needs zc_shared::model_config (q1) |
| config/rule_data_schema.rs | unverified: crate not checkable |
| config/provider_config.rs | unverified: crate not checkable |
| config/model_config.rs | unverified: needs zc-net dependency (REQUESTS.md 1) and zc_shared::model_config |
| model_listing.rs | unverified: needs zc-net dependency (REQUESTS.md 1) |
| config/schema.rs | unverified: crate not checkable |
| config/index.rs | unverified: crate not checkable |

## Items used from zc-shared (predicted names, lane q1)

- `account_provider_state::AccountProviderUnavailableReason` (serde enum, kebab-case values).
- `model_config::{complete_enum_option_spec_data_schema, complete_limit_option_spec_data_schema,
  complete_model_input_format_data_schema, complete_model_output_format_data_schema,
  complete_model_properties_data_schema, complete_model_option_specs_data_schema,
  complete_model_config_data_schema, model_config_data_schema}` and the types
  `EnumOptionSpecData { values: Vec<String>, map: String }`, `LimitOptionSpecData { max: i64, map: String }`,
  `ModelPropertiesData`, `ModelInputFormatData`, `ModelOutputFormatData`, `ModelOptionSpecsData`
  (serde, camelCase, `context_window: i64`).
- `config_schema::sparse_shape` (exists), `model_selection::{ModelSelection, ModelSelectionOptions,
  EffectiveModelSelectionResult, SelectionIssue}` (exist).

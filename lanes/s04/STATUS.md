# Lane s04 status

Claimed 2026-11-25. 21 files: 11 in `zc-provider` (config/*, facades, index), 10 in
`zc-provider-node`. 3,514 TypeScript lines. State per file: done / unverified: why / not ported: why.
Public decisions other lanes (s03: provider, s05: provider-node) can rely on: `lanes/s04/API.md`.

| file | state |
|---|---|
| zc-provider/src/config/ids.rs | pending |
| zc-provider-node/src/runtime_paths.rs | pending |
| zc-provider-node/src/zcode_builtin_cache_paths.rs | pending |
| zc-provider-node/src/legacy_reasoning_level_renames.rs | pending |
| zc-provider/src/config/schema_validation.rs | pending |
| zc-provider/src/config/provider_data_schema.rs | pending |
| zc-provider/src/config/manual_model_config.rs | pending |
| zc-provider/src/config/rule_data_schema.rs | pending |
| zc-provider/src/config/provider_config.rs | pending |
| zc-provider/src/config/model_config.rs | pending |
| zc-provider/src/config/schema.rs | pending |
| zc-provider/src/config/index.rs | pending |
| zc-provider/src/facades.rs | pending |
| zc-provider/src/index.rs | pending |
| zc-provider-node/src/model_selection_config_repository.rs | pending |
| zc-provider-node/src/zcode_builtin_release.rs | pending |
| zc-provider-node/src/legacy_reasoning_level.rs | pending |
| zc-provider-node/src/provider_config_file_codec.rs | pending |
| zc-provider-node/src/retired_zhipu_provider_migration.rs | pending |
| zc-provider-node/src/zcode_builtin_download.rs | pending |
| zc-provider-node/src/zcode_builtin_provider_config_source.rs | pending |

## Foreign items my files use (all one-line stubs when this lane started; unverified until checked)

- zc-shared (s06 `config_schema`, s09 `model_config`): `sparse_shape`, the `*_data_schema` functions,
  `EnumOptionSpecData`; (`official_platform_policy`, `node::private_file_persistence`: not written).
- zc-provider (s03): `config_overlay` (`ConfigOverlay`, `ConfigValidationIssue`), `sources`,
  `config_service`, `registry`, `resolver`, `registry_service`, `effective_model_selection`,
  `model_selection_config`, `account_provider_state`.
- crates without the dependency: `zc-net` (WHATWG URL) and a SHA-256 for zc-provider-node (see REQUESTS.md).

# Lane o1 requests

## 1. `zc-net` as a dependency of `zc-shared`

`crates/zc-shared/Cargo.toml`: add `zc-net = { path = "../zc-net" }`.

Reason: seven files of lane o1 call `new URL(...)` / `URLSearchParams` (WHATWG parsing, origin,
hostname, pathname, credential and hash checks, query rewriting) and stay `not ported` without it:

- `networkCapture.ts` (`sanitizeNetworkCaptureUrl`)
- `rewardsEmbedded.ts` (`isTrustedRewardsUrl`, `resolveRewardsOrigin`, `buildRewardsUrl`)
- `source-server/release.ts` (refine of `remoteRuntimeAssetSettingsSchema.baseUrl`)
- `cloudContent.ts` (refine of every URL field)
- `officialPlatformPolicy.ts` (`isOfficialPlatformUrl`, `resolveOfficialServiceForUrl`)
- `zcodeEndpoint.ts` (`normalizeZCodeEndpointOrigin` and everything built on it)
- `plugin-marketplaces.ts` (depends on officialPlatformPolicy)

`zc_net::url::Url` is that parser (2,359 lines, bun-pinned); re-implementing it inside
`zc-shared` would be a second copy. `zc-net` depends only on `zc-rt` and `zc-json`, so there is no
cycle. `custom_model_value.rs` carries crate-private `encode_uri_component` /
`decode_uri_component` (small, exact); they can switch to `zc_net::url` once the dependency exists.

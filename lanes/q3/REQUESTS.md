# Lane q3 requests

## 1. Dependencies (Cargo.toml edits, coordinator only; repeats lane s04's request 1)

- `crates/zc-provider/Cargo.toml`: add `zc-net = { path = "../zc-net" }`.
- `crates/zc-provider-node/Cargo.toml`: add `zc-net = { path = "../zc-net" }` and `ring.workspace = true`.

Why: `new URL(...)` (WHATWG, bun-pinned `zc_net::url::Url`) in
`zc-provider/src/config/model_config.rs` (`normalizeBaseURLForRuleMatch`: host case, default port,
search/hash split decide which provider-site rule matches), `zc-provider-node/src/zcode_builtin_cache_paths.rs`
(`url.origin`), `zcode_builtin_download.rs` (`new URL(path, origin)`, `searchParams.set`, protocol /
username / password of the CDN URL); `createHash("sha256")` (`ring::digest::SHA256`) in
`zcode_builtin_cache_paths.rs` and `zcode_builtin_provider_config_source.rs`. `zc-net` depends only on
`zc-rt` and `zc-json`, `ring` is already a workspace dependency (zc-shared, zc-net): no cycle, no new
crate in the lock file. Until the edit lands these files report unresolved `zc_net` / `ring` paths
and nothing else.

## 2. zc-shared items (lanes q1 / q2)

The exact items my files call are listed in `lanes/q3/STATUS.md` ("Items used from zc-shared");
`lanes/q3/harness/shared_stub.rs` is a compiling stand-in with exactly those names and shapes.
Please keep these names (or tell me): in particular
- `model_config`: `ModelPropertiesData.context_window: i64`, `LimitOptionSpecData.max: i64`,
  `ModelOptionSpecsData { reasoning_level: EnumOptionSpecData, max_output_tokens:
  LimitOptionSpecData }`, all `Clone + PartialEq + Serialize + Deserialize`, camelCase.
- `off_peak_types::OFF_PEAK_PROVIDER_IDS`: a const with `&'static str` fields `zai` and
  `bigmodel` (the TypeScript object `{ zai, bigmodel }`).
- `official_platform_policy::{OfficialServiceKey (variant ClientConfig), is_official_service_enabled(key) -> bool}`.
- `account_provider_state::AccountProviderUnavailableReason`: `Copy + Eq + Serialize + Deserialize`.

## 3. zc-regex (foundation, coordinator): negative lookahead

The user's real ZCode Built-in cache (`~/.zcode/v2/runtime/provider/linux-x86_64/3.19.1/
endpoint-78d7.../zcode-builtin.json`) contains the model rule pattern `.*glm-4\.6(?!v).*`
(modelApiRules[16].modelMatch). `zc_regex::JsRegex::new` refuses lookahead, so the pattern check
of `rule-data-schema.ts` fails and the whole release is refused (the source falls back to the
bundled release, revision 32, which has no lookaround). JavaScript accepts it. A lookahead (at
least `(?!...)` / `(?=...)` at a fixed position) in zc-regex is needed for parity; zc-provider
has no other regex engine to fall back to.
Status: GRANTED as a foundation task with its own lane (coordinator); no workaround in q3.

## 4. zc-rt (foundation): `impl Debug for CancelToken`

`zc_rt::CancelToken` (crates/zc-rt/src/cancel.rs:33) has no `Debug`. Four zc-contracts structs hold
`Option<CancelToken>` (the TS `abortSignal`) and derived `Debug`: `ModelToolExecutionContext`
(model/index.rs), `RefreshRuntimeHeadersInput`, `ModelRequestAuthSourceInput`
(model/invocation_context.rs), `ModelRequest` (model/model.rs): 4 of the 7 errors of the first
zc-contracts compile (E0277). They now carry hand-written `Debug` impls that print the token as
`Option<bool>` (absent / cancelled) via `model::index::cancel_state`. Requested: a `Debug` impl
on `CancelToken` (for example `CancelToken { cancelled: bool }`), after which the four impls can
return to `#[derive(Debug)]`. Not blocking.

## 5. zc-regex (foundation): flag `i` without `u` must use ECMA-262 Canonicalize

ECMA-262 non-unicode case-insensitive matching canonicalizes with `toUpperCase` and keeps a code
unit >= 128 whose upper case is < 128 unchanged ("if ch >= 128 and cu < 128, return ch"). So under
`/k/i` neither U+212A KELVIN SIGN nor U+017F LONG S matches `k`/`s`. zc-regex folds Unicode simply
for plain `i` (correct only for `iu`), so it accepts them. Observed: zc-contracts test
`model::image_media::tests::matches_node_on_edge_inputs` (node-pinned) failed on
`"data:image/\u{212a};base64,QQ=="` (`/^data:(image\/[a-z0-9.+_-]+);base64,([\s\S]+)$/i`): node
`null`, zc-regex `image/k`. q3 fixed its own site by spelling the ASCII case classes out
(model/image_media.rs; exact for an ASCII-only pattern). Other bare-`i` sites still exposed:
zc-contracts tools/ask_user_question.rs:30 (q3), zc-shared project_access_token_client.rs:355,
client_config.rs:53, gen_ui/tweak_protocol.rs:19, gen_ui/contract.rs:246. `iu` sites are correct.
(zc-regex backtrack.rs was mid-edit around `to_uppercase` at 2026-11-25; this may already be in
progress.)

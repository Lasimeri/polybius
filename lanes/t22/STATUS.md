# Lane t22: the MCP adapter files and the auth directory of zc-adapters

## Run 2: remote MCP servers (http, sse) with OAuth

New probes (./x js, servers of the probe on 127.0.0.1, port assigned by the system):
- auth_probe.ts (57 rows): credential-cipher, shared-credentials, localhost-callback, browser
  of the original, scratch HOME under lanes/t22/scratch, fake spawn (no browser).
- sdk_http_probe.ts (36 rows): the SDK 2.0.0 StreamableHTTPClientTransport and
  SSEClientTransport (@modelcontextprotocol/client) against a probe server.

| file | TS lines | state |
|---|---|---|
| auth/credential_cipher.rs | 101 | done (cipher rows 10 of 10 equal; the sample ciphertext of the original decrypts) |
| auth/shared_credentials.rs | 383 | done without the Z.ai account parts (store rows 28 of 28 equal) |
| auth/localhost_callback.rs | 168 | done (callback rows 10 of 10 equal) |
| auth/browser.rs | 90 | done behind the BrowserSpawner seam (browser rows 7 of 7 equal, fake spawner) |
| auth/index.rs | 7 | done (re-exports the four general files) |
| auth/bigmodel_oauth.rs, cli_oauth.rs, coding_plan_api_key.rs, zai_business_token_cache.rs | 109, 266, 233, 125 | not ported by decision (account service), header line says why |
| mcp/oauth.rs | 577 | done: default store and default listener wired, SHARED_CREDENTIAL_STORE_NOT_PORTED_TEXT removed |
| mcp/oauth_interactive.rs | 497 | done: default listener wired, CALLBACK_SERVER_NOT_PORTED_TEXT removed; whole flow tested with the shared store, the real listener and a fake opener against a test authorization server |
| mcp/http_transport.rs | (SDK) | done: streamable HTTP and SSE client transports on zc-net; rows A 9 of 9, B 18 of 21 (3 rows "no onUnauthorized" not applicable: the Rust provider trait always has on_unauthorized; 2 rows compared with the context text of the probe's provider stripped), C 6 of 6 |
| mcp/index.rs | 2525 | http and sse servers connect (OAuth provider, phase 2 once, reconnect); stdio path unchanged; public items kept, McpRemoteOptions / set_remote_options / resolve_authorization_code_oauth_config added |

## Deviations of run 2 (each also in its file header)

- credential_cipher.rs: env, home, platform, user name are options (no process read); user name from getpwuid_r when absent; the key-mismatch error has no cause.
- shared_credentials.rs: not ported (account service): clearZaiLoginCredentials, saveZaiLoginCredentials, ZaiLoginCredential* types, the account entries of SHARED_ZCODE_CREDENTIAL_KEYS and the zai provider id. Data root is this program's (zc_shared::data_root); env and home are options; blocking methods; lock wait not cancellable from outside; onDidChange listeners run on the writing thread, a panic is caught.
- localhost_callback.rs: blocking wait with timeout and cancel; error enum instead of Error with code; callback url = http://127.0.0.1 + request target as sent (WHATWG re-serialization of other targets read, not probed); denial reaches oauth_interactive as McpOAuthError::Other with the same message.
- browser.rs: BrowserSpawner seam; SystemBrowserSpawner uses Command::spawn (exec failure = error event; reason text is the Rust io::Error text, read, not probed).
- oauth.rs / oauth_interactive.rs: defaults are the shared store (process env and HOME through zc_shared::port_env) and the real listener.
- http_transport.rs: plain AuthProvider only (403 insufficient_scope = McpOAuthError::InsufficientScope, as the SDK with a plain provider); auth errors kept for take_auth_error; per-request headers, request signals, resumption tokens of send, reconnection scheduler, 2026 body-derived headers and the 400 body of modern requests not ported; Accept */* on DELETE and SSE POST (fetch runtime default, recorded under bun; undici read, not probed); SSE transport closes when its stream ends (eventsource reconnect read, not probed) and retries a 401 of the stream once; extractWWWAuthenticateParams read, not probed beyond the rows; an unreachable server is "fetch failed" (undici text, read, not probed).
- index.rs: phase 2 runs only with open_authorization_url or on_authorization_required in McpRemoteOptions (else failed, oauth_authorization_failed, with the authentication error); the connect blocks the caller for the transaction (300 s at most or until cancel), the wait budget oauthAuthorizationTimeoutMs is not ported; run-time OAuth recovery of a tool call not ported; client_credentials and official auth give no provider; the lease directory beside the credential file is created before phase 2 (the original's acquireFileLock mkdir is not recursive).

## Run 1 (unchanged)

Probes leaves (34), telemetry (20), credentials (58), sdk_auth (30), oauth (3), windows_job (7), pool (24). Deviations of run 1 are in the file headers of network.rs, oauth_errors.rs, oauth_credentials.rs, oauth_shared.rs, oauth_lease.rs, oauth_refresh.rs, resource_telemetry.rs, telemetry.rs, pool.rs, windows_job_object.rs; official_auth.rs is not ported by decision.

## Resume

- The chat screen (lane t18) does not call McpAdapter::set_remote_options yet: without an opener an OAuth server fails with oauth_authorization_failed. See REQUESTS.md.
- Not ported in index.rs: recoverToolCallAuthorization (401/403 during a tool call), the caller wait budget, resources and the rest listed in its header.

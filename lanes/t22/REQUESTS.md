# Requests of lane t22

Run 1 requests 1 and 2 (shared credential store, localhost callback) are done by this lane in
run 2. Request 3 is replaced by 1 below.

1. crates/polybius/src/chat_mcp.rs, McpSession::start (line 359, after create_mcp_adapter):
   call `adapter.set_remote_options(McpRemoteOptions { open_authorization_url: Some(opener),
   ..Default::default() })` where `opener` calls
   `zc_adapters::auth::browser::open_url_in_browser(&context.authorization_url,
   zc_adapters::auth::credential_cipher::node_platform(), &SystemBrowserSpawner)` (and/or shows
   the URL on the screen through on_authorization_required). Without it a remote server that
   asks for OAuth ends `failed` with failure kind `oauth_authorization_failed` and the text
   `MCP server <name> requires interactive OAuth authorization (no_credentials)`.
   Note: connect_server blocks for the authorization (300 s at most, or until the cancel token
   fires); the screen should connect remote servers off its input thread.
2. The sidebar text of the screen for remote servers (chat_mcp.rs) may show
   `fetch failed` for an unreachable server (the original's undici text) where it showed the
   stage-1 text `polybius connects stdio MCP servers only...` before.

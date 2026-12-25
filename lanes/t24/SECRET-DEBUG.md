# Which types of the port can hold a secret and can be printed

Made by lanes/t24/tools/secret.c (mode all) from the working tree at commit 7e669a8; verdicts from lanes/t24/tools/secret-verdicts.tsv.
No Rust was changed and nothing of the port was run. Files are relative to the repository.

## 1. Lines outside tests that let a secret, or a text that can carry one, out (`read`)

Error, log or panic texts. "Url" is a type of the port; "String" rows are plain text values, not secret-holding types.
Of the 108 Debug candidate lines read, 4 are FORMATS IT and 4 of those are plain strings: NO Debug line read formats a value of a secret-holding type.

| file | line | type | the text it reaches |
|---|---|---|---|
| crates/zc-net/src/client.rs | 503 | Url (WITH user name and password) | NetError/InvalidUrl "{url}: a request cannot be made to a URL that includes credentials": the whole href, in the branch taken only when it has a user name or password |
| crates/zc-net/src/client.rs | 509 | Url (query string) | NetError/InvalidUrl "no host" / "no port" with the whole href (user and password are refused just above) |
| crates/zc-net/src/client.rs | 513 | Url (query string) | NetError/InvalidUrl "no host" / "no port" with the whole href (user and password are refused just above) |
| crates/zc-adapters/src/plugins/github_archive_source.rs | 120 | String (source address) | PluginError detail "source is not a public GitHub HTTPS repository: ..." with input.url as written; whether requires_git redacts it was not read |
| crates/zc-adapters/src/plugins/marketplace.rs | 1078 | String (address) | PluginError "Marketplace redirect is missing Location header: ..." with the current address |
| crates/zc-adapters/src/plugins/marketplace.rs | 1101 | String (address) | PluginError "Marketplace fetch exceeded redirect limit: ..." |
| crates/zc-adapters/src/plugins/marketplace.rs | 2505 | String (configured git address) | error text "Marketplace manifest not found in git repo: ..." |
| crates/zc-adapters/src/plugins/zip_source.rs | 241 | String (address) | PluginError "download redirect is missing Location header: ..." with the current address |
| crates/zc-adapters/src/plugins/zip_source.rs | 270 | String (address) | PluginError "download exceeded redirect limit: ..." with input.url |
| crates/polybius/src/chat_client.rs | 646 | String (the endpoint address the user wrote) | error texts "cannot reach ...", "... answered HTTP", "did not answer with JSON", "lists no model" |
| crates/polybius/src/chat_client.rs | 651 | String (the endpoint address the user wrote) | error texts "cannot reach ...", "... answered HTTP", "did not answer with JSON", "lists no model" |
| crates/polybius/src/chat_client.rs | 657 | String (the endpoint address the user wrote) | error texts "cannot reach ...", "... answered HTTP", "did not answer with JSON", "lists no model" |
| crates/polybius/src/chat_client.rs | 660 | String (the endpoint address the user wrote) | error texts "cannot reach ...", "... answered HTTP", "did not answer with JSON", "lists no model" |
| crates/zc-adapters/src/browser/page_command.rs | 283 | String (address) | browser failure "Navigation URL is not allowed: ..." |
| crates/zc-net/src/http1.rs | 568 | String (request target: path and query of an address) | NetError/Protocol "invalid request target: ..." with the whole target, when it holds a space or control byte; a token in the query goes with it |
| crates/zc-net/src/proxy.rs | 855 | String (proxy target host) | NetError/InvalidUrl "invalid proxy target host: ..." (the host alone, no user or password) |
| crates/zc-net/src/proxy.rs | 929 | String (SOCKS5 target host) | NetError/InvalidUrl "invalid SOCKS5 target host: ..." (the host alone) |
| crates/polybius/src/chat.rs | 1281 | String (a whole command line argument) | usage error "unknown argument ..." on the user's own terminal echoes the argument as typed, a mistyped key flag with it |

Shown to the user or the model ON PURPOSE (a screen line, a command's output, a tool result); the coordinator decides:

| file | line | type | the text |
|---|---|---|---|
| crates/polybius/src/chat.rs | 2927 | String (endpoint base address) | --check answer line |
| crates/polybius/src/chat_mcp.rs | 488 | String (authorization address) | screen notice asking the user to open it |
| crates/polybius/src/main.rs | 101 | Url (response address) | HTTP probe command output; line 103 beside it prints response header values |
| crates/zc-core/src/tool/handlers/webfetch.rs | 130 | String (redirect addresses) | WebFetch tool result to the model |
| crates/zc-core/src/tool/handlers/webfetch.rs | 131 | String (redirect addresses) | WebFetch tool result to the model |
| crates/zc-core/src/tool/handlers/webfetch.rs | 135 | String (redirect addresses) | WebFetch tool result to the model |

NOT READ, and so NOT CLEAN. Debug candidate lines (CANDIDATES.tsv): 227. Display sites by name (DISPLAY-SITES.tsv): 52 of 87 (35 read).

| crate | Debug candidates not read | Display sites not read |
|---|---|---|
| polybius | 3 | 0 |
| zc-adapters | 12 | 7 |
| zc-aisdk | 2 | 4 |
| zc-bootstrap | 1 | 0 |
| zc-cli | 3 | 0 |
| zc-contracts | 15 | 1 |
| zc-core | 90 | 7 |
| zc-dwf | 5 | 0 |
| zc-json | 0 | 1 |
| zc-libs | 10 | 13 |
| zc-net | 2 | 1 |
| zc-option-map | 5 | 0 |
| zc-provider-node | 2 | 0 |
| zc-provider | 4 | 2 |
| zc-rt | 2 | 0 |
| zc-services | 1 | 0 |
| zc-shared | 64 | 9 |
| zc-term | 1 | 3 |
| zc-testkit | 2 | 0 |
| zc-tui | 3 | 4 |

## 2. Short list: certain by the field's name, derives Debug, nothing holds it (`tool`)

20 types can lose their derive today. 35 more are certain by name and derive Debug but are held by another type or demanded by a trait (SHORT-LIST.tsv has both, with the chain length); 15 certain ones already have no Debug.
Names counted: password, passphrase, secret, api key, private key, authorization, cookie, a singular token, on a text field; names that only point at one (.._id, .._path, .._env, credential_key and the like) are out. The wide table (section 4) stays beside this list.
By name only, not read: a field may hold the NAME of a header or of a variable rather than the value (OfficialMcpAuthHeaderNames looks like one).

### no lane: 17

| type | file:line | secret field | lines naming it |
|---|---|---|---|
| OAuthTokenSet | crates/zc-shared/src/oauth.rs:192 | access_token l.194 | 1 |
| OrcaCredential | crates/zc-shared/src/orcarouter.rs:484 | api_key l.486 | 1 |
| WebRemoteControlWindowSession | crates/zc-shared/src/web_remote_control.rs:1093 | device_token l.1097 | 1 |
| WebRemoteControlRelayV2Token | crates/zc-shared/src/web_remote_relay/contract.rs:539 | token l.541 | 1 |
| RemoteModelCatalogRequest | crates/zc-provider/src/model_listing.rs:19 | api_key l.26 | 2 |
| BotsBridgeSelectionPayload | crates/zc-shared/src/bots/bridge.rs:291 | token l.310 | 2 |
| NodeReplBrowserBrokerListRequest | crates/zc-shared/src/browser_use/node_repl_broker.rs:97 | token l.103 | 2 |
| NodeReplBrowserBrokerExecuteRequest | crates/zc-shared/src/browser_use/node_repl_broker.rs:119 | token l.125 | 2 |
| IntranetProbeServiceTarget | crates/zc-shared/src/intranet_probe.rs:42 | token l.55 | 2 |
| OfficialMcpAuthHeaderNames | crates/zc-shared/src/official_mcp_auth.rs:29 | authorization l.31 | 2 |
| ProtectTransportProviderConfig | crates/zc-adapters/src/model/request_security.rs:24 | api_key l.30 | 4 |
| WebRemoteControlRelayAuthProofVector | crates/zc-shared/src/web_remote_control.rs:526 | pass_hash l.528 | 4 |
| WebRemoteControlStatus | crates/zc-shared/src/web_remote_control.rs:988 | device_token l.1003 | 4 |
| ProjectAccessTokenMaterial | crates/zc-shared/src/project_access_token_client.rs:129 | token l.131 | 5 |
| ProjectAccessTokenInput | crates/zc-shared/src/project_access_token_client.rs:105 | login_token l.114 | 6 |
| ApiKeyAccessConfigInput | crates/zc-provider/src/config/provider_config.rs:141 | api_key l.145 | 8 |
| McpAuthorizationCodeOAuthConfig | crates/zc-adapters/src/mcp/oauth_interactive.rs:108 | client_secret l.110 | 14 |

### t18: 2

| type | file:line | secret field | lines naming it |
|---|---|---|---|
| TuiWorkspacePathSuggestionRequest | crates/zc-tui/src/types.rs:105 | token l.111 | 5 |
| NodeReplCuaBrokerConnection | crates/zc-node-repl-host/src/cua_bridge.rs:46 | token l.48 | 7 |

### t23: 1

| type | file:line | secret field | lines naming it |
|---|---|---|---|
| RefreshAuthorizationOptions | crates/zc-adapters/src/mcp/oauth_refresh.rs:620 | refresh_token l.623 | 5 |

## 3. Sums

- Rust Read calls on the port used: 81 of 120. Files of the original read: 0.
- 2530 .rs files under crates/, 9196 structs, enums, unions and type aliases, 33172 fields.
- 1265 types match a word: 1229 of the program's own code, 36 of test code.
- Own code: Debug derived 965, written by hand 17, none 247; 65 of them match only in a doc comment.
- Own code, the matched field CAN HOLD text (by rule, `tool`): 940 types: derived 711, by hand 13, none 216.
- Candidate formatting lines outside tests: 335 (162 name a value of a holding type). Read: 108 (FORMATS IT 4, DOES NOT 102, IN A TEST ONLY 2). Not read: 227.
- Candidates are EVERY formatting line outside test code (76 of them in files that name no holding type); 25430 formatting lines in test code are not candidates (by rule).
- By kind, all code: 6359 structs, 2107 enums, 0 unions, 730 type aliases.
- HOLDERS that no word names but that hold such a type and can be printed (lanes/t24/SECRET-HOLDERS.tsv): 635; t18 62, t23 85, t26 8, no lane 480.
- Verdict rows that match no line any more: 0.

| crate | types (own code) | can hold | of these derived | by hand | none |
|---|---|---|---|---|---|
| polybius | 69 | 41 | 19 | 2 | 20 |
| xksm | 3 | 1 | 0 | 0 | 1 |
| zc-adapters | 149 | 139 | 68 | 3 | 68 |
| zc-aisdk | 63 | 51 | 28 | 2 | 21 |
| zc-bootstrap | 29 | 25 | 8 | 0 | 17 |
| zc-cli | 12 | 12 | 5 | 0 | 7 |
| zc-contracts | 230 | 171 | 168 | 2 | 1 |
| zc-core | 162 | 110 | 67 | 1 | 42 |
| zc-cua | 2 | 2 | 1 | 0 | 1 |
| zc-dwf | 5 | 4 | 4 | 0 | 0 |
| zc-i18n | 8 | 6 | 6 | 0 | 0 |
| zc-libs | 22 | 10 | 8 | 0 | 2 |
| zc-net | 28 | 26 | 17 | 2 | 7 |
| zc-node-repl-host | 3 | 3 | 1 | 0 | 2 |
| zc-option-map | 8 | 3 | 2 | 0 | 1 |
| zc-provider-node | 10 | 10 | 4 | 0 | 6 |
| zc-provider | 25 | 18 | 17 | 0 | 1 |
| zc-rpc | 1 | 1 | 0 | 0 | 1 |
| zc-rt | 2 | 1 | 1 | 0 | 0 |
| zc-schema | 5 | 5 | 5 | 0 | 0 |
| zc-services | 11 | 9 | 4 | 0 | 5 |
| zc-shared-types | 2 | 2 | 1 | 1 | 0 |
| zc-shared | 345 | 258 | 254 | 0 | 4 |
| zc-term | 5 | 5 | 1 | 0 | 4 |
| zc-testkit | 1 | 0 | 0 | 0 | 0 |
| zc-tui | 29 | 27 | 22 | 0 | 5 |

| word | rule | types it catches (all code) |
|---|---|---|
| password | S | 10 |
| passphrase | S | 3 |
| secret | S | 10 |
| token | S | 330 |
| apikey | S | 34 |
| credential | S | 30 |
| authorization | S | 42 |
| cookie | S | 2 |
| privatekey | S | 4 |
| headers | S | 111 |
| appkey | S | 3 |
| passhash | S | 2 |
| env / envs | T | 103 |
| environment | T | 9 |
| header | T | 22 |
| auth / oauth | T | 38 |
| url / urls | T | 203 |
| uri / uris | T | 51 |
| endpoint / endpoints | T | 35 |
| proxy | T | 17 |
| host / hostname | E | 30 |
| args | L | 63 |
| arguments | L | 11 |
| argv | L | 10 |
| input | L | 166 |
| params | L | 9 |
| command / commands | E | 87 |

Found, own code: by field name only 844, by field type only 86 (the carrier types themselves among these), by both 299.

| carrier type or shape | types it catches (all code) |
|---|---|
| Headers | 18 |
| HeaderRecord | 11 |
| HeaderList | 10 |
| SourceHeaders | 1 |
| EnvRecord | 47 |
| PluginEnv | 3 |
| CliEnv | 2 |
| ExecutionEnvOverlay | 2 |
| Url | 8 |
| ProxyEndpoint | 4 |
| ProxyConfig | 2 |
| ModelRequestAuth | 4 |
| ModelExecutionRequestAuth | 3 |
| HelloAuth | 2 |
| HighspeedRequestAuth | 2 |
| ZCodeProviderRequestAuth | 2 |
| McpAuthorizationCodeOAuthConfig | 7 |
| McpClientCredentialsOAuthConfig | 2 |
| McpOAuthConfig | 4 |
| McpOAuthCanonicalCredentials | 2 |
| ZCodeProtocolMcpOAuth | 2 |
| McpServerAuthorization | 2 |
| ZCodeMcpServerAuthorization | 3 |
| ZCodeOfficialMcpAuthConfig | 3 |
| ZCodeOfficialMcpAuthHeadersGranted | 2 |
| ZCodeProviderRuntimeHeadersApplied | 2 |
| CredentialSnapshot | 2 |
| StoredCredentialPair | 2 |
| ProviderProvisioningCredentialEntry | 2 |
| OAuthTokens | 5 |
| OAuthClientInformationMixed | 10 |
| ApiKeyAccessConfig | 2 |
| ApiKeyAccessConfigObject | 2 |
| RewardsAuth | 0 |
| WebRemoteControlRelayAuthInit | 2 |
| WebRemoteControlRelayAuthResponse | 2 |
| ProviderOptions | 15 |
| PluginOptionValues | 6 |
| string-map | 33 |
| string-pairs | 51 |
| free-JSON | 159 |

Shapes: string-map is a map from text to text; string-pairs a Vec of text pairs; free-JSON a JSON value in a field named arguments, args, options, payload, body, params or input.

Rules: S substring of the name without underscores; T one underscore segment; L the last segment; E the whole name.
value: text (String, path, map, bytes, JSON), type (another type that holds text, or an outside or generic type), dyn, none.
"Can hold" is value text or type on a match by NAME (field, variant or tuple type name); a doc match alone is listed but not counted.

## 4. The wide table: types by owning lane: what breaks when the Debug goes (`tool`)

Own code, can hold, Debug derived; per lane: first those no trait demands, then by the length of the holder chain.
held = other types that hold it in a field and derive Debug: one level / whole chain. hand = hand-written Debug impls on that chain.

### no lane: 565 types, 274 that nothing holds and no trait demands

| type | file:line | vis | words | held | hand | demanded by | lines naming |
|---|---|---|---|---|---|---|---|
| ResolveRequestInput | crates/zc-adapters/src/model/model_execution.rs:169 | pub | auth | 0/0 | 0 | - | 1 |
| AgentToolCall | crates/zc-contracts/src/tools/agent.rs:184 | pub | input | 0/0 | 0 | - | 1 |
| ApplyPatchToolCall | crates/zc-contracts/src/tools/apply_patch.rs:117 | pub | input | 0/0 | 0 | - | 1 |
| BashToolCall | crates/zc-contracts/src/tools/bash.rs:331 | pub | input | 0/0 | 0 | - | 1 |
| CreateWorkflowSavedSource | crates/zc-contracts/src/tools/create_workflow.rs:81 | pub | args | 0/0 | 0 | - | 1 |
| EditToolCall | crates/zc-contracts/src/tools/edit.rs:205 | pub | input | 0/0 | 0 | - | 1 |
| GlobToolCall | crates/zc-contracts/src/tools/glob.rs:93 | pub | input | 0/0 | 0 | - | 1 |
| GrepToolCall | crates/zc-contracts/src/tools/grep.rs:279 | pub | input | 0/0 | 0 | - | 1 |
| ReadToolCall | crates/zc-contracts/src/tools/read.rs:634 | pub | input | 0/0 | 0 | - | 1 |
| SkillToolCall | crates/zc-contracts/src/tools/skill.rs:132 | pub | input | 0/0 | 0 | - | 1 |
| TodoWriteToolCall | crates/zc-contracts/src/tools/todo.rs:224 | pub | input | 0/0 | 0 | - | 1 |
| WebFetchToolCall | crates/zc-contracts/src/tools/webfetch.rs:138 | pub | input | 0/0 | 0 | - | 1 |
| WriteToolCall | crates/zc-contracts/src/tools/write.rs:196 | pub | input | 0/0 | 0 | - | 1 |
| BotGroupDelivery | crates/zc-shared/src/bots/bots.rs:603 | pub | authorization | 0/0 | 0 | - | 1 |
| BotProviderCallbackResult | crates/zc-shared/src/bots/bots.rs:1949 | pub |  | 0/0 | 0 | - | 1 |
| ChannelReplyHostRequest | crates/zc-shared/src/channel_mention.rs:396 | pub | authorization | 0/0 | 0 | - | 1 |
| ConversationShareContentEnvelope | crates/zc-shared/src/conversation_share_content.rs:913 | pub |  | 0/0 | 0 | - | 1 |
| HookConfig | crates/zc-shared/src/hooks.rs:169 | pub | command,args | 0/0 | 0 | - | 1 |
| ZCodeMcpServer | crates/zc-shared/src/mcp.rs:336 | pub | authorization | 0/0 | 0 | - | 1 |
| McpOAuthConfig | crates/zc-shared/src/mcp.rs:568 | pub | authorization,credential | 0/0 | 0 | - | 1 |
| McpAppsAppToolCallRequest | crates/zc-shared/src/mcp_apps/app_tools.rs:321 | pub | arguments | 0/0 | 0 | - | 1 |
| McpAppsDownloadFileItem | crates/zc-shared/src/mcp_apps/host_contract.rs:44 | pub | uri | 0/0 | 0 | - | 1 |
| McpAppsToolInputPayload | crates/zc-shared/src/mcp_apps/host_contract.rs:78 | pub | arguments | 0/0 | 0 | - | 1 |
| PluginUiToolResultNotification | crates/zc-shared/src/mcp_apps/schemas.rs:194 | pub | input | 0/0 | 0 | - | 1 |
| ModelExecution | crates/zc-shared/src/model_execution.rs:231 | pub | auth | 0/0 | 0 | - | 1 |
| OAuthStartResponse | crates/zc-shared/src/oauth.rs:101 | pub | url | 0/0 | 0 | - | 1 |
| OAuthTokenSet | crates/zc-shared/src/oauth.rs:192 | pub | token | 0/0 | 0 | - | 1 |
| OAuthUserProfile | crates/zc-shared/src/oauth.rs:355 | pub | url | 0/0 | 0 | - | 1 |
| OrcaCredential | crates/zc-shared/src/orcarouter.rs:484 | pub | apikey,credential | 0/0 | 0 | - | 1 |
| ProviderProvisioningEnvelope | crates/zc-shared/src/provider_provisioning.rs:228 | pub | credential | 0/0 | 0 | - | 1 |
| TaskOwnerCommandDelivery | crates/zc-shared/src/task_realtime.rs:357 | pub | command | 0/0 | 0 | - | 1 |
| HostAgentProcessSpawnedResponse | crates/zc-shared/src/validation.rs:1725 | pub | command,args | 0/0 | 0 | - | 1 |
| HostAgentProcessErrorResponse | crates/zc-shared/src/validation.rs:1894 | pub | command,args | 0/0 | 0 | - | 1 |
| HostAgentResourceSampleResponse | crates/zc-shared/src/validation.rs:2050 | pub | environment | 0/0 | 0 | - | 1 |
| HostMcpResourceSamplesResponse | crates/zc-shared/src/validation.rs:2162 | pub | environment | 0/0 | 0 | - | 1 |
| WebRemoteControlRelayOutgoingMessage | crates/zc-shared/src/web_remote_control.rs:493 | pub | auth | 0/0 | 0 | - | 1 |
| WebRemoteControlRelayIncomingMessage | crates/zc-shared/src/web_remote_control.rs:509 | pub | auth | 0/0 | 0 | - | 1 |
| WebRemoteControlWindowSession | crates/zc-shared/src/web_remote_control.rs:1093 | pub | token,url | 0/0 | 0 | - | 1 |
| WebRemoteControlBootstrapResult | crates/zc-shared/src/web_remote_control.rs:1113 | pub | url | 0/0 | 0 | - | 1 |
| WebRemoteControlRelayV2Token | crates/zc-shared/src/web_remote_relay/contract.rs:539 | pub | token | 0/0 | 0 | - | 1 |
| ZCodeTopicResourceReadParams | crates/zc-shared/src/zcode_protocol/index.rs:290 | pub | authorization | 0/0 | 0 | - | 1 |
| ZCodeTopicResourceRelayRequest | crates/zc-shared/src/zcode_protocol/index.rs:975 | pub | authorization | 0/0 | 0 | - | 1 |
| ZCodeMcpUiOpenInstanceParams | crates/zc-shared/src/zcode_protocol/index.rs:2468 | pub | uri | 0/0 | 0 | - | 1 |
| ZCodeMcpUiCallToolParams | crates/zc-shared/src/zcode_protocol/index.rs:2714 | pub | arguments | 0/0 | 0 | - | 1 |
| ZCodeMcpUiResourceSubscriptionParams | crates/zc-shared/src/zcode_protocol/index.rs:2918 | pub | uri | 0/0 | 0 | - | 1 |
| ZCodeModelStreamingEventPayload | crates/zc-shared/src/zcode_protocol/index.rs:4159 | pub | input | 0/0 | 0 | - | 1 |
| ZCodeSessionEvent | crates/zc-shared/src/zcode_protocol/index.rs:5103 | pub |  | 0/0 | 0 | - | 1 |
| ZCodeBrowserAmbientContext | crates/zc-shared/src/zcode_protocol/index.rs:5936 | pub | url | 0/0 | 0 | - | 1 |
| ZCodePermissionRequestParams | crates/zc-shared/src/zcode_protocol/index.rs:7406 | pub | input | 0/0 | 0 | - | 1 |
| ZCodeBrowserExecuteParams | crates/zc-shared/src/zcode_protocol/index.rs:7513 | pub | command | 0/0 | 0 | - | 1 |
| ZCodeUserInputRequestParams | crates/zc-shared/src/zcode_protocol/index.rs:7644 | pub | input | 0/0 | 0 | - | 1 |
| ZCodeProviderRuntimeHeadersRequestParams | crates/zc-shared/src/zcode_protocol/index.rs:7754 | pub | token,headers | 0/0 | 0 | - | 1 |
| ZCodeProviderRuntimeHeadersResponse | crates/zc-shared/src/zcode_protocol/index.rs:7905 | pub | headers | 0/0 | 0 | - | 1 |
| ZCodeOfficialMcpAuthHeadersResponse | crates/zc-shared/src/zcode_protocol/index.rs:8000 | pub | headers | 0/0 | 0 | - | 1 |
| ZCodeWorkflowsForRunResult | crates/zc-shared/src/zcode_protocol/index.rs:9814 | pub | args | 0/0 | 0 | - | 1 |
| CommandsQueryParams | crates/zc-shared/src/zcode_protocol_v4/command.rs:875 | pub | command | 0/0 | 0 | - | 1 |
| HelloMessage | crates/zc-shared/src/zcode_protocol_v4/transport.rs:228 | pub | auth | 0/0 | 0 | - | 1 |
| ZCodeEnqueueTaskCommandResult | crates/zc-shared/src/zcode_task_types.rs:259 | pub | command | 0/0 | 0 | - | 1 |
| LocalProviderConfigurationErrorIdentity | crates/zc-adapters/src/model/errors.rs:34 | pub | env | 0/0 | 0 | - | 2 |
| WorkspaceHookSchemaFields | crates/zc-contracts/src/hooks/workspace_hook_trust.rs:42 | pub | command | 0/0 | 0 | - | 2 |
| McpServerNotification | crates/zc-contracts/src/interfaces/mcp_port.rs:593 | pub | uri | 0/0 | 0 | - | 2 |
| WorkflowStartRequest | crates/zc-contracts/src/interfaces/workflow_port.rs:22 | pub | input | 0/0 | 0 | - | 2 |
| StartSavedWorkflowRunInput | crates/zc-core/src/runtime/methods/dynamic_workflow_run_start.rs:139 | pub | args | 0/0 | 0 | - | 2 |
| LegacyExploreSystemPromptOptions | crates/zc-core/src/subagent/explore.rs:19 | pub | env | 0/0 | 0 | - | 2 |
| RemoteModelCatalogRequest | crates/zc-provider/src/model_listing.rs:19 | pub | url,apikey,headers | 0/0 | 0 | - | 2 |
| BotsBridgeSelectionPayload | crates/zc-shared/src/bots/bridge.rs:291 | pub | token | 0/0 | 0 | - | 2 |
| BotsBridgeCommandFrame | crates/zc-shared/src/bots/bridge.rs:783 | pub | command | 0/0 | 0 | - | 2 |
| NodeReplBrowserBrokerListRequest | crates/zc-shared/src/browser_use/node_repl_broker.rs:97 | pub | token | 0/0 | 0 | - | 2 |
| NodeReplBrowserBrokerExecuteRequest | crates/zc-shared/src/browser_use/node_repl_broker.rs:119 | pub | token,command | 0/0 | 0 | - | 2 |
| CloudContentOpenExternalAction | crates/zc-shared/src/cloud_content.rs:544 | pub | url | 0/0 | 0 | - | 2 |
| IntranetProbeTcpTarget | crates/zc-shared/src/intranet_probe.rs:22 | pub | host | 0/0 | 0 | - | 2 |
| IntranetProbeServiceTarget | crates/zc-shared/src/intranet_probe.rs:42 | pub | url,token | 0/0 | 0 | - | 2 |
| IntranetProbeTcpTargetResult | crates/zc-shared/src/intranet_probe.rs:89 | pub | host | 0/0 | 0 | - | 2 |
| IntranetProbeServiceTargetResult | crates/zc-shared/src/intranet_probe.rs:113 | pub | url | 0/0 | 0 | - | 2 |
| ShouldShowModelProviderFamilyForActiveOAuthOptions | crates/zc-shared/src/model_provider_family.rs:167 | pub | auth | 0/0 | 0 | - | 2 |
| ShouldShowBuiltinModelProviderForActiveOAuthOptions | crates/zc-shared/src/model_provider_family.rs:212 | pub | auth | 0/0 | 0 | - | 2 |
| OffPeakReplaceTicketParams | crates/zc-shared/src/off_peak_execution.rs:294 | pub | auth | 0/0 | 0 | - | 2 |
| OfficialMcpAuthHeaderNames | crates/zc-shared/src/official_mcp_auth.rs:29 | pub | authorization | 0/0 | 0 | - | 2 |
| OrcaAuthorizeUrlInput | crates/zc-shared/src/orcarouter.rs:166 | pub | auth,url | 0/0 | 0 | - | 2 |
| ServerRemoteTargetSnapshot | crates/zc-shared/src/protocol.rs:385 | pub | url,token,credential | 0/0 | 0 | - | 2 |
| AppSettings | crates/zc-shared/src/protocol.rs:766 | pub | proxy,credential,secret,endpoint | 0/0 | 0 | - | 2 |
| RewardsCredentials | crates/zc-shared/src/rewards_bridge.rs:17 | pub | auth | 0/0 | 0 | - | 2 |
| ToolCallSummarySource | crates/zc-shared/src/tool_call_summary.rs:41 | pub | input | 0/0 | 0 | - | 2 |
| PlanToolInput | crates/zc-shared/src/tool_plan_adapter.rs:173 | pub | input | 0/0 | 0 | - | 2 |
| BuildWebRemoteControlExternalQrUrlOptions | crates/zc-shared/src/web_remote_control.rs:578 | pub | url,params | 0/0 | 0 | - | 2 |
| WebRemoteControlRelayV2OutgoingData | crates/zc-shared/src/web_remote_relay/contract.rs:208 | pub |  | 0/0 | 0 | - | 2 |
| WebRemoteControlRelayV2IncomingData | crates/zc-shared/src/web_remote_relay/contract.rs:326 | pub |  | 0/0 | 0 | - | 2 |
| ResolveWebRemoteControlRelayWsUrlOptions | crates/zc-shared/src/zcode_endpoint.rs:372 | pub | endpoint,url | 0/0 | 0 | - | 2 |
| ZCodeTaskNetworkDebugStatusParams | crates/zc-shared/src/zcode_network_debug_status.rs:16 | pub |  | 0/0 | 0 | - | 2 |
| ZCodeProtocolNotifications | crates/zc-shared/src/zcode_protocol/index.rs:1190 | pub | headers | 0/0 | 0 | - | 2 |
| ZCodeMcpReadResourceParams | crates/zc-shared/src/zcode_protocol/index.rs:2540 | pub | uri | 0/0 | 0 | - | 2 |
| UserInputRequestPayload | crates/zc-shared/src/zcode_protocol_v4/snapshot.rs:1057 | pub | password,input | 0/0 | 0 | - | 2 |
| BuildZCodeSourceHeadersFromContextOptions | crates/zc-shared/src/zcode_source_headers.rs:19 | pub | endpoint | 0/0 | 0 | - | 2 |
| ZCodeWorkspaceSlashCommandsUpdate | crates/zc-shared/src/zcode_task_types.rs:314 | pub | command | 0/0 | 0 | - | 2 |
| ZCodeContextCompactionTimelineMeta | crates/zc-shared/src/zcode_task_types_core.rs:1455 | pub | command,token | 0/0 | 0 | - | 2 |
| ZCodeToolCall | crates/zc-shared/src/zcode_task_types_core.rs:1606 | pub | input | 0/0 | 0 | - | 2 |
| ZCodeToolCallUpdate | crates/zc-shared/src/zcode_task_types_core.rs:1669 | pub | input | 0/0 | 0 | - | 2 |
| ZCodeAvailableCommandsUpdate | crates/zc-shared/src/zcode_task_types_core.rs:2399 | pub | command | 0/0 | 0 | - | 2 |
| BrowserOpenResult | crates/zc-adapters/src/auth/browser.rs:35 | pub | command | 0/0 | 0 | - | 3 |
| McpNetworkEnvOptions | crates/zc-adapters/src/mcp/network.rs:26 | pub | env | 0/0 | 0 | - | 3 |
| PublishedCanonicalCredentials | crates/zc-adapters/src/mcp/oauth_credentials.rs:245 | pub | token | 0/0 | 0 | - | 3 |
| SdkAuthOptions | crates/zc-adapters/src/mcp/oauth_interactive.rs:803 | pub | url,authorization | 0/0 | 0 | - | 3 |
| ExchangeAuthorizationOptions | crates/zc-adapters/src/mcp/oauth_interactive.rs:1019 | pub | authorization,uri | 0/0 | 0 | - | 3 |
| StartAuthorizationOptions | crates/zc-adapters/src/mcp/oauth_interactive.rs:1057 | pub | url | 0/0 | 0 | - | 3 |
| StartedAuthorization | crates/zc-adapters/src/mcp/oauth_interactive.rs:1068 | pub | authorization,url | 0/0 | 0 | - | 3 |
| McpReleasedSubscription | crates/zc-adapters/src/mcp/resource_subscriptions.rs:29 | pub | uri | 0/0 | 0 | - | 3 |
| BoundedDynamicWorkflowRunEventPayload | crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs:616 | pub |  | 0/0 | 0 | - | 3 |
| ParsedImageDataUrl | crates/zc-contracts/src/model/image_media.rs:45 | pub | url | 0/0 | 0 | - | 3 |
| SkillRuntimeInput | crates/zc-contracts/src/tools/skill.rs:72 | pub | args | 0/0 | 0 | - | 3 |
| TaskStopOutput | crates/zc-contracts/src/tools/task_stop.rs:63 | pub | command | 0/0 | 0 | - | 3 |
| ZCodeBuiltinDownloadRequest | crates/zc-provider-node/src/zcode_builtin_download.rs:62 | pub | url | 0/0 | 0 | - | 3 |
| ClientConfigSnapshot | crates/zc-shared/src/client_config.rs:33 | pub | url | 0/0 | 0 | - | 3 |
| DynamicWorkflowResolveInput | crates/zc-shared/src/dynamic_workflow_feature.rs:173 | pub | env | 0/0 | 0 | - | 3 |
| OrcaOrigins | crates/zc-shared/src/orcarouter.rs:79 | pub | auth | 0/0 | 0 | - | 3 |
| PermissionRequestPreview | crates/zc-shared/src/permission_request_preview.rs:32 | pub | command | 0/0 | 0 | - | 3 |
| BrowserViewResidencyReportPayload | crates/zc-shared/src/platform.rs:142 | pub | url | 0/0 | 0 | - | 3 |
| BrowserViewRestoredTabShell | crates/zc-shared/src/platform.rs:384 | pub | url | 0/0 | 0 | - | 3 |
| EditorInfo | crates/zc-shared/src/platform.rs:582 | pub | url | 0/0 | 0 | - | 3 |
| FileApplicationInfo | crates/zc-shared/src/platform.rs:595 | pub | url | 0/0 | 0 | - | 3 |
| ApplicationIconInfo | crates/zc-shared/src/platform.rs:636 | pub | url | 0/0 | 0 | - | 3 |
| SaveFileRequest | crates/zc-shared/src/platform.rs:786 | pub | url | 0/0 | 0 | - | 3 |
| EmbeddedBrowserOpenUrlRequest | crates/zc-shared/src/platform.rs:1237 | pub | url | 0/0 | 0 | - | 3 |
| WebRemoteControlRelayV2HttpRoutes | crates/zc-shared/src/web_remote_relay/contract.rs:389 | pub | token | 0/0 | 0 | - | 3 |
| RuntimeProductEndpointConfig | crates/zc-shared/src/zcode_endpoint.rs:167 | pub | env,endpoint,url,auth | 0/0 | 0 | - | 3 |
| ResolveZCodeEndpointOriginOptions | crates/zc-shared/src/zcode_endpoint.rs:267 | pub | env | 0/0 | 0 | - | 3 |
| CommandEnvelope | crates/zc-shared/src/zcode_protocol_v4/command.rs:561 | pub |  | 0/0 | 0 | - | 3 |
| PluginUiAppToolCallDelta | crates/zc-shared/src/zcode_protocol_v4/delta.rs:777 | pub | arguments | 0/0 | 0 | - | 3 |
| LocalhostOAuthCallback | crates/zc-adapters/src/auth/localhost_callback.rs:69 | pub | url | 0/0 | 0 | - | 4 |
| BuildExecutionEnvOptions | crates/zc-adapters/src/exec/execution_command.rs:58 | pub | env | 0/0 | 0 | - | 4 |
| ProtectTransportProviderConfig | crates/zc-adapters/src/model/request_security.rs:24 | pub | url,apikey,headers | 0/0 | 0 | - | 4 |
| DynamicWorkflowRunWorkspaceNode | crates/zc-contracts/src/interfaces/dynamic_workflow_run_workspace_port.rs:78 | pub | args | 0/0 | 0 | - | 4 |
| TopicResourceReadRequest | crates/zc-contracts/src/interfaces/topic_resource_port.rs:20 | pub | authorization | 0/0 | 0 | - | 4 |
| RefreshRuntimeHeadersInput | crates/zc-contracts/src/model/invocation_context.rs:34 | pub | token | 0/0 | 0 | - | 4 |
| RefreshRuntimeHeadersResult | crates/zc-contracts/src/model/invocation_context.rs:57 | pub | headers,auth | 0/0 | 1 | - | 4 |
| DeferredToolCallInput | crates/zc-contracts/src/tools/deferred_tool_call.rs:30 | pub | input | 0/0 | 0 | - | 4 |
| InlineAttachmentContent | crates/zc-core/src/runtime/helpers/attachment_artifacts.rs:44 | pub | uri,url | 0/0 | 0 | - | 4 |
| SuspiciousEmptyDiagnosticsInput | crates/zc-core/src/runtime/helpers/model_errors.rs:192 | pub | header | 0/0 | 0 | - | 4 |
| AnnounceSessionShellEnvironmentNoticeAfterResumeOptions | crates/zc-core/src/runtime/methods/session_shell_environment.rs:244 | pub | env | 0/0 | 0 | - | 4 |
| SubagentEnvironmentContextOptions | crates/zc-core/src/subagent/system_prompt.rs:13 | pub | env | 0/0 | 0 | - | 4 |
| FillPreview | crates/zc-core/src/tool/handlers/fill_workflow_hole_resolve.rs:117 | pub |  | 0/0 | 0 | - | 4 |
| RequestHead | crates/zc-net/src/server.rs:438 | priv | headers | 0/0 | 0 | - | 4 |
| ZCodeBuiltinCachePathOptions | crates/zc-provider-node/src/zcode_builtin_cache_paths.rs:61 | pub | environment,endpoint | 0/0 | 0 | - | 4 |
| MaterializeZCodeBuiltinProviderConfigOptions | crates/zc-provider-node/src/zcode_builtin_provider_config_materializer.rs:23 | pub | environment | 0/0 | 0 | - | 4 |
| RemoteModelListRequest | crates/zc-provider/src/model_listing.rs:36 | pub | url,headers | 0/0 | 0 | - | 4 |
| ApiErrorOptions | crates/zc-shared/src/api.rs:48 | pub | url,headers | 0/0 | 0 | - | 4 |
| KeyLocation | crates/zc-shared/src/project_access_token_client.rs:150 | priv | apikey | 0/0 | 0 | - | 4 |
| WebRemoteControlRelayAuthProofVector | crates/zc-shared/src/web_remote_control.rs:526 | pub | passhash | 0/0 | 0 | - | 4 |
| WebRemoteControlStatus | crates/zc-shared/src/web_remote_control.rs:988 | pub | token,url | 0/0 | 0 | - | 4 |
| ZCodeAgentRuntimeDescriptor | crates/zc-shared/src/zcode_agent_runtime.rs:18 | pub | env,args | 0/0 | 0 | - | 4 |
| PluginUiResourceUpdatedDelta | crates/zc-shared/src/zcode_protocol_v4/delta.rs:733 | pub | uri | 0/0 | 0 | - | 4 |
| CwdCapturePlan | crates/zc-adapters/src/exec/cwd_capture.rs:20 | pub | command | 0/0 | 0 | - | 5 |
| StoredCredentialPair | crates/zc-adapters/src/mcp/oauth.rs:67 | priv | token | 0/0 | 0 | - | 5 |
| CanonicalCredentialSnapshot | crates/zc-adapters/src/mcp/oauth_credentials.rs:98 | pub | token | 0/0 | 0 | - | 5 |
| McpOAuthCallback | crates/zc-adapters/src/mcp/oauth_interactive.rs:63 | pub | url | 0/0 | 0 | - | 5 |
| TrackedConnection | crates/zc-adapters/src/mcp/telemetry.rs:93 | priv |  | 0/0 | 0 | - | 5 |
| BindModelInput | crates/zc-adapters/src/model/model_execution.rs:417 | pub | token | 0/0 | 0 | - | 5 |
| IncomingResponse | crates/zc-adapters/src/network/incoming_response.rs:33 | pub | headers | 0/0 | 0 | - | 5 |
| DwfEventPageFilter | crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_pages.rs:44 | pub | params | 0/0 | 0 | - | 5 |
| ProviderEndpointRoutingDecision | crates/zc-contracts/src/interfaces/provider_endpoint_routing_port.rs:14 | pub | headers,url | 0/0 | 0 | - | 5 |
| ToolArtifactStatRequest | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:117 | pub | uri | 0/0 | 0 | - | 5 |
| ImageAttachmentPathPrimeRequest | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:142 | pub | uri | 0/0 | 0 | - | 5 |
| PersistedAttachmentResource | crates/zc-core/src/runtime/helpers/attachment_artifacts.rs:35 | pub | url | 0/0 | 0 | - | 5 |
| SettingsTurn | crates/zc-core/src/runtime/methods/dynamic_workflow_run_settings_turn.rs:37 | pub | input | 0/0 | 0 | - | 5 |
| MirrorSubagentToolEventContext | crates/zc-core/src/subagent/tool_event_mirror.rs:52 | pub |  | 0/0 | 0 | - | 5 |
| RuntimeInfo | crates/zc-shared-types/src/index.rs:262 | pub |  | 0/0 | 0 | - | 5 |
| ChannelReplyRequest | crates/zc-shared/src/channel_mention.rs:285 | pub | authorization | 0/0 | 0 | - | 5 |
| IntranetEnv | crates/zc-shared/src/intranet_defaults.rs:19 | pub | url | 0/0 | 0 | - | 5 |
| ModelProviderFamilySpec | crates/zc-shared/src/model_provider_family.rs:34 | pub | auth,url | 0/0 | 0 | - | 5 |
| ProjectAccessTokenMaterial | crates/zc-shared/src/project_access_token_client.rs:129 | pub | token,apikey | 0/0 | 0 | - | 5 |
| UserConfigSyncPayload | crates/zc-shared/src/remote_sync.rs:356 | pub | command | 0/0 | 0 | - | 5 |
| ZCodeStreamingToolInputPreview | crates/zc-shared/src/streaming_tool_input_preview.rs:40 | pub | input | 0/0 | 0 | - | 5 |
| ZCodeTaskNetworkDebugStatus | crates/zc-shared/src/zcode_task_types_core.rs:2236 | pub | url,headers | 0/0 | 0 | - | 5 |
| ZCodeToolProjectionMetadata | crates/zc-shared/src/zcode_tool_projection_memory.rs:28 | pub | input | 0/0 | 0 | - | 5 |
| ZCodeCredentialCipherOptions | crates/zc-adapters/src/auth/credential_cipher.rs:46 | pub | env,password | 0/0 | 0 | - | 6 |
| WwwAuthenticateParams | crates/zc-adapters/src/mcp/http_transport.rs:136 | pub | url | 0/0 | 0 | - | 6 |
| InteractiveAuthorizationTrigger | crates/zc-adapters/src/mcp/oauth_errors.rs:192 | pub | url | 0/0 | 0 | - | 6 |
| PendingAuthorizationRecord | crates/zc-adapters/src/mcp/oauth_lease.rs:115 | pub | authorization,url | 0/0 | 0 | - | 6 |
| McpOAuthAuthorizationContext | crates/zc-adapters/src/mcp/oauth_shared.rs:29 | pub | authorization,url | 0/0 | 0 | - | 6 |
| StdioServerParameters | crates/zc-adapters/src/mcp/stdio_transport.rs:34 | pub | command,args,env | 0/0 | 0 | - | 6 |
| DynamicWorkflowRunSubmitRequest | crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs:42 | pub | args | 0/0 | 0 | - | 6 |
| McpReadResourceRequest | crates/zc-contracts/src/interfaces/mcp_port.rs:443 | pub | uri | 0/0 | 0 | - | 6 |
| ProviderEndpointRoutingResolveOptions | crates/zc-contracts/src/interfaces/provider_endpoint_routing_port.rs:25 | pub | apikey | 0/0 | 0 | - | 6 |
| ToolBinaryArtifactReadResult | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:108 | pub | uri | 0/0 | 0 | - | 6 |
| ToolArtifactStatResult | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:126 | pub | uri | 0/0 | 0 | - | 6 |
| MediaAttachmentPathPrimeRequest | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:150 | pub | uri | 0/0 | 0 | - | 6 |
| SaveWorkflowInput | crates/zc-contracts/src/tools/save_workflow.rs:115 | pub | args | 0/0 | 0 | - | 6 |
| CreateScriptWorkflowRunInput | crates/zc-contracts/src/workflow/script.rs:606 | pub | args | 0/0 | 0 | - | 6 |
| AppendScriptWorkflowEventInput | crates/zc-contracts/src/workflow/script.rs:729 | pub |  | 0/0 | 0 | - | 6 |
| ControlOnlyTurnRuntimeCommand | crates/zc-core/src/runtime/command_queue.rs:216 | pub | input | 0/0 | 0 | - | 6 |
| ForkIdentityMap | crates/zc-core/src/runtime/methods/session_fork.rs:1009 | pub |  | 0/0 | 0 | - | 6 |
| ToolResultPart | crates/zc-core/src/runtime/methods/tool_result_settlement.rs:373 | pub | input | 0/0 | 0 | - | 6 |
| SubagentSteerInput | crates/zc-core/src/subagent/message_steering.rs:38 | pub | input | 0/0 | 0 | - | 6 |
| PreparedInitialToolExecutionInput | crates/zc-core/src/tool/input_normalization.rs:76 | pub | input | 0/0 | 0 | - | 6 |
| BackgroundTaskControlStopResult | crates/zc-core/src/tool/types.rs:224 | pub | command | 0/0 | 0 | - | 6 |
| ProjectAccessTokenScope | crates/zc-shared/src/project_access_token.rs:83 | pub | apikey,token | 0/0 | 0 | - | 6 |
| ProjectAccessTokenInput | crates/zc-shared/src/project_access_token_client.rs:105 | pub | token | 0/0 | 0 | - | 6 |
| ShellInitSnapshotRequest | crates/zc-adapters/src/exec/shell_init_snapshot.rs:79 | pub | env | 0/0 | 0 | - | 7 |
| NetworkTlsOptions | crates/zc-adapters/src/network/http_config.rs:27 | pub | env | 0/0 | 0 | - | 7 |
| MediaAttachmentPathEnsureRequest | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:159 | pub | uri | 0/0 | 0 | - | 7 |
| ChunkDecoder | crates/zc-net/src/http1.rs:892 | pub |  | 0/0 | 0 | - | 7 |
| WsOptions | crates/zc-net/src/ws.rs:525 | pub | headers | 0/0 | 0 | - | 7 |
| ProjectAccessTokenRequestInit | crates/zc-shared/src/project_access_token_client.rs:158 | pub | headers | 0/0 | 0 | - | 7 |
| RuntimeToolRuntimeDescriptor | crates/zc-shared/src/runtime_tool_runtime.rs:23 | pub | env | 0/0 | 0 | - | 7 |
| PublishCanonicalCredentialsInput | crates/zc-adapters/src/mcp/oauth_credentials.rs:234 | pub | token | 0/0 | 0 | - | 8 |
| StreamResponseInfo | crates/zc-aisdk/src/types.rs:1077 | pub | headers | 0/0 | 1 | - | 8 |
| McpResourceSubscriptionRequest | crates/zc-contracts/src/interfaces/mcp_port.rs:540 | pub | uri | 0/0 | 0 | - | 8 |
| OfficialMcpAuthHeadersResult | crates/zc-contracts/src/interfaces/mcp_port.rs:748 | pub | headers | 0/0 | 0 | - | 8 |
| ToolArtifactReadResult | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:88 | pub | uri | 0/0 | 0 | - | 8 |
| RegisterMcpToolsOptions | crates/zc-core/src/mcp/index.rs:212 | pub |  | 0/0 | 0 | - | 8 |
| ModelOptionMapSpecs | crates/zc-option-map/src/option_maps.rs:30 | pub | token | 0/0 | 0 | - | 8 |
| ApiKeyAccessConfigInput | crates/zc-provider/src/config/provider_config.rs:141 | pub | apikey,url | 0/0 | 0 | - | 8 |
| HelpAppConfig | crates/zc-shared/src/help_app_config.rs:75 | pub | url | 0/0 | 0 | - | 8 |
| ZCodeToolProjectionMemory | crates/zc-shared/src/zcode_tool_projection_memory.rs:17 | pub |  | 0/0 | 0 | - | 8 |
| CredentialSnapshot | crates/zc-adapters/src/mcp/oauth.rs:62 | priv |  | 0/0 | 0 | - | 9 |
| InteractiveAuthorizationRequiredInput | crates/zc-adapters/src/mcp/oauth_errors.rs:141 | pub | url | 0/0 | 0 | - | 9 |
| NetworkEgressEnvOptions | crates/zc-adapters/src/network/subprocess_env.rs:25 | pub | env | 0/0 | 0 | - | 9 |
| SessionRow | crates/zc-adapters/src/storage/session_store/rows.rs:51 | pub | url | 0/0 | 0 | - | 9 |
| ContextSourceRequest | crates/zc-contracts/src/interfaces/context_source_port.rs:165 | pub | env | 0/0 | 0 | - | 9 |
| CreateWorkflowInput | crates/zc-contracts/src/tools/create_workflow.rs:215 | pub | args | 0/0 | 0 | - | 9 |
| PermissionInputAdjustmentOutcome | crates/zc-core/src/tool/executor/permission_input_adjustments.rs:30 | pub | input | 0/0 | 0 | - | 9 |
| LocaleDetectionInput | crates/zc-i18n/src/locale.rs:37 | pub | env | 0/0 | 0 | - | 9 |
| PoolKey | crates/zc-net/src/client.rs:263 | priv | host | 0/0 | 0 | - | 9 |
| RefreshControl | crates/zc-provider-node/src/zcode_builtin_remote_synchronizer.rs:140 | priv | endpoint | 0/0 | 0 | - | 9 |
| ModelConfigRuleResolutionInput | crates/zc-provider/src/config/model_config.rs:715 | pub | url | 0/0 | 0 | - | 9 |
| CatchCtx | crates/zc-schema/src/parse.rs:286 | pub | input | 0/0 | 0 | - | 9 |
| Hook | crates/zc-shared/src/hooks.rs:105 | pub | command,args | 0/0 | 0 | - | 9 |
| OrcaModelRecord | crates/zc-shared/src/orcarouter.rs:319 | pub | endpoint | 0/0 | 0 | - | 9 |
| LocalhostCallbackError | crates/zc-adapters/src/auth/localhost_callback.rs:41 | pub | auth | 0/0 | 0 | - | 10 |
| AiSdkNetworkConfig | crates/zc-adapters/src/model/model_execution.rs:135 | pub | proxy | 0/0 | 0 | - | 10 |
| ProviderBusinessErrorOptions | crates/zc-adapters/src/model/model_execution.rs:250 | pub | headers | 0/0 | 0 | - | 10 |
| NetworkProxyOptions | crates/zc-adapters/src/network/http_config.rs:19 | pub | env,proxy | 0/0 | 0 | - | 10 |
| HttpClientResponse | crates/zc-contracts/src/interfaces/http_client_port.rs:184 | pub | url,headers | 0/0 | 0 | - | 10 |
| ToolArtifactWriteResult | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:65 | pub | uri | 0/0 | 0 | - | 10 |
| BackgroundTaskControlStopResult | crates/zc-core/src/tool/handlers/task_stop.rs:82 | pub | command | 0/0 | 0 | - | 10 |
| ToolKind | crates/zc-aisdk/src/tools.rs:40 | pub | args | 0/0 | 1 | - | 11 |
| BrowserControlExecuteInput | crates/zc-contracts/src/interfaces/browser_control_port.rs:1356 | pub | command | 0/0 | 0 | - | 11 |
| BackgroundTask | crates/zc-contracts/src/tools/bash.rs:378 | pub | command | 0/0 | 0 | - | 11 |
| ToolNameMapping | crates/zc-aisdk/src/anthropic_tools.rs:131 | pub |  | 0/0 | 0 | - | 12 |
| Canned | crates/zc-aisdk/src/fetch.rs:251 | pub | headers | 0/0 | 0 | - | 12 |
| HttpClientRequest | crates/zc-contracts/src/interfaces/http_client_port.rs:155 | pub | url,headers | 0/0 | 0 | - | 12 |
| ToolInputAdjustmentResult | crates/zc-core/src/tool/types.rs:829 | pub | input | 0/0 | 1 | - | 12 |
| CompiledModelOptionMaps | crates/zc-option-map/src/option_maps.rs:48 | pub | token | 0/0 | 0 | - | 12 |
| AiSdkMessageTransformOptions | crates/zc-adapters/src/model/transform.rs:35 | pub |  | 0/0 | 0 | - | 13 |
| CustomCommandLoadOutcome | crates/zc-contracts/src/commands/index.rs:143 | pub | command | 0/0 | 0 | - | 13 |
| ScriptWorkflowEventRecord | crates/zc-contracts/src/workflow/script.rs:539 | pub |  | 0/0 | 0 | - | 13 |
| ProxyDecision | crates/zc-net/src/proxy.rs:580 | pub | proxy,endpoint | 0/0 | 0 | - | 13 |
| McpAuthorizationCodeOAuthConfig | crates/zc-adapters/src/mcp/oauth_interactive.rs:108 | pub | secret | 0/0 | 0 | - | 14 |
| McpCallToolRequest | crates/zc-contracts/src/interfaces/mcp_port.rs:659 | pub | arguments | 0/0 | 0 | - | 14 |
| WorkflowArgsValidation | crates/zc-core/src/tool/handlers/saved_workflows/args.rs:17 | pub | args | 0/0 | 0 | - | 14 |
| ResponseHead | crates/zc-net/src/http1.rs:613 | pub | headers | 0/0 | 0 | - | 14 |
| NetworkProxyResolution | crates/zc-adapters/src/network/http_config.rs:34 | pub | proxy,url | 0/0 | 0 | - | 15 |
| HistoricalToolPart | crates/zc-core/src/agent/read_file_state_hydrator.rs:39 | pub | input | 0/0 | 0 | - | 15 |
| FetchResponse | crates/zc-net/src/fetch.rs:134 | pub | headers,url | 0/0 | 1 | - | 15 |
| CredentialPairSnapshot | crates/zc-adapters/src/mcp/oauth_credentials.rs:411 | pub | token | 0/0 | 0 | - | 16 |
| WorkflowRunProgressEnvelope | crates/zc-shared/src/zcode_protocol_v4/workflow_runs_reducer.rs:108 | pub |  | 0/0 | 0 | - | 16 |
| HttpClientErrorDetails | crates/zc-contracts/src/interfaces/http_client_port.rs:84 | pub | url | 0/0 | 0 | - | 17 |
| McpInteractiveAuthorizationOutcome | crates/zc-adapters/src/mcp/oauth_interactive.rs:91 | pub | authorization,url | 0/0 | 0 | - | 18 |
| ScriptWorkflowRunRecord | crates/zc-contracts/src/workflow/script.rs:447 | pub | args | 0/0 | 0 | - | 19 |
| Response | crates/zc-net/src/client.rs:202 | pub | headers,url | 0/0 | 0 | - | 19 |
| ContextSourceSnapshot | crates/zc-contracts/src/interfaces/context_source_port.rs:193 | pub | env | 0/0 | 0 | - | 21 |
| WorkflowEvent | crates/zc-contracts/src/workflow/index.rs:1349 | pub |  | 0/0 | 0 | - | 21 |
| PermissionResponseTransition | crates/zc-core/src/tool/executor/permission_response.rs:43 | pub | input | 0/0 | 0 | - | 22 |
| PermissionResponseTransition | crates/zc-core/src/tool/executor/permission_response.rs:250 | pub | input | 0/0 | 0 | - | 22 |
| ProxyConfig | crates/zc-net/src/proxy.rs:602 | pub | proxy | 0/0 | 1 | - | 22 |
| CallOptions | crates/zc-aisdk/src/types.rs:415 | pub | token,headers | 0/0 | 0 | - | 23 |
| PermissionContext | crates/zc-core/src/permission/service.rs:49 | pub | input | 0/0 | 0 | - | 24 |
| Patch | crates/zc-libs/src/diff.rs:846 | pub | header | 0/0 | 0 | - | 25 |
| ToolArtifactReadRequest | crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs:79 | pub | uri | 0/0 | 0 | - | 27 |
| SteerInputArg | crates/zc-core/src/runtime/internal_methods.rs:178 | pub | input | 0/0 | 0 | - | 27 |
| RuntimeBackgroundStopResult | crates/zc-core/src/runtime/methods/background_stop_types.rs:99 | pub | command | 0/0 | 0 | - | 30 |
| FetchRequest | crates/zc-aisdk/src/fetch.rs:29 | pub | url,headers | 0/0 | 0 | - | 31 |
| Request | crates/zc-net/src/client.rs:136 | pub | url,headers | 0/0 | 0 | - | 31 |
| FetchRequest | crates/zc-net/src/fetch.rs:67 | pub | url,headers | 0/0 | 0 | - | 33 |
| HookRunResult | crates/zc-core/src/hooks/types.rs:159 | pub | input | 0/0 | 0 | - | 38 |
| HttpTransportError | crates/zc-adapters/src/mcp/http_transport.rs:79 | pub | auth | 0/0 | 0 | - | 42 |
| RefineParams | crates/zc-schema/src/parse.rs:295 | pub | params | 0/0 | 0 | - | 42 |
| ExecutionRequest | crates/zc-contracts/src/interfaces/execution_port.rs:313 | pub | command,env | 0/0 | 0 | - | 56 |
| ToolInputResolutionResult | crates/zc-core/src/tool/types.rs:747 | pub | input | 0/0 | 1 | - | 68 |
| Shape | crates/zc-schema/src/describe.rs:100 | pub | input | 0/0 | 0 | - | 74 |
| HookInput | crates/zc-contracts/src/hooks/index.rs:246 | pub | input | 0/0 | 0 | - | 83 |
| EmitEventOptions | crates/zc-core/src/workflow/scheduler/events.rs:25 | pub |  | 0/0 | 0 | - | 94 |
| NetworkRuntimeConfigPatch | crates/zc-contracts/src/config/index.rs:386 | pub | proxy | 1/1 (RuntimeConfigPatch (zc-contracts)) | 0 | - | 2 |
| PluginConfigPatch | crates/zc-contracts/src/config/index.rs:431 | pub |  | 1/1 (RuntimeConfigPatch (zc-contracts)) | 0 | - | 2 |
| DynamicWorkflowRunEvent | crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs:579 | pub |  | 1/1 (DynamicWorkflowRunEventsResult (zc-contracts)) | 0 | - | 2 |
| McpResourceContent | crates/zc-contracts/src/interfaces/mcp_port.rs:453 | pub | uri | 1/1 (McpReadResourceResult (zc-contracts)) | 0 | - | 2 |
| McpResourceDescriptor | crates/zc-contracts/src/interfaces/mcp_port.rs:485 | pub | uri | 1/1 (McpListResourcesResult (zc-contracts)) | 0 | - | 2 |
| McpResourceTemplateDescriptor | crates/zc-contracts/src/interfaces/mcp_port.rs:511 | pub | uri | 1/1 (McpListResourceTemplatesResult (zc-contracts)) | 0 | - | 2 |
| CreateWorkflowResolvedSavedSource | crates/zc-contracts/src/tools/create_workflow.rs:106 | pub | args | 1/1 (CreateWorkflowInput (zc-contracts)) | 0 | - | 2 |
| SkillInput | crates/zc-contracts/src/tools/skill.rs:62 | pub | args | 1/1 (SkillToolCall (zc-contracts)) | 0 | - | 2 |
| WorldRunCommands | crates/zc-dwf/src/index.rs:1802 | pub | command | 1/1 (SnippetWorldRunScan (zc-dwf)) | 0 | - | 2 |
| ProviderSiteMatchConfigRuleData | crates/zc-provider/src/config/rule_data_schema.rs:343 | pub | url | 1/1 (BuiltinModelConfigRulesData (zc-provider)) | 0 | - | 2 |
| BotConfig | crates/zc-shared/src/bots/bots.rs:288 | pub | credential,secret,url,header,auth | 1/1 (BotsConfigFile (zc-shared)) | 0 | - | 2 |
| BotGroupSession | crates/zc-shared/src/bots/bots.rs:886 | pub | url,authorization | 1/1 (BotState (zc-shared)) | 0 | - | 2 |
| BotActor | crates/zc-shared/src/bots/bots.rs:1335 | pub | url,token | 1/1 (BotInboundMessage (zc-shared)) | 0 | - | 2 |
| BotInboundAttachment | crates/zc-shared/src/bots/bots.rs:1394 | pub | url | 1/1 (BotInboundMessage (zc-shared)) | 0 | - | 2 |
| BotOutboundMessage | crates/zc-shared/src/bots/bots.rs:1715 | pub | token | 1/1 (BotProviderCallbackResult (zc-shared)) | 0 | - | 2 |
| BotsBridgeCommand | crates/zc-shared/src/bots/bridge.rs:477 | pub | token | 1/1 (BotsBridgeCommandFrame (zc-shared)) | 0 | - | 2 |
| ConversationShareRecord | crates/zc-shared/src/conversation_share.rs:504 | pub | url | 1/1 (ConversationSharePreparationConfirmed (zc-shared)) | 0 | - | 2 |
| FeedbackTicketEvent | crates/zc-shared/src/feedback.rs:322 | pub |  | 1/1 (FeedbackTicketDetail (zc-shared)) | 0 | - | 2 |
| HighspeedTurnExecution | crates/zc-shared/src/highspeed.rs:359 | pub | auth | 1/1 (HighspeedPrepareTurnResult (zc-shared)) | 0 | - | 2 |
| McpClientCredentialsOAuthConfig | crates/zc-shared/src/mcp.rs:531 | pub | secret | 1/1 (McpOAuthConfig (zc-shared)) | 0 | - | 2 |
| McpAuthorizationCodeOAuthConfig | crates/zc-shared/src/mcp.rs:547 | pub | secret | 1/1 (McpOAuthConfig (zc-shared)) | 0 | - | 2 |
| McpAppsDownloadFileResource | crates/zc-shared/src/mcp_apps/host_contract.rs:22 | pub | uri | 1/1 (McpAppsDownloadFileItem (zc-shared)) | 0 | - | 2 |
| NetworkCaptureSnapshotRecord | crates/zc-shared/src/network_capture.rs:100 | pub | url | 1/1 (NetworkCaptureSnapshot (zc-shared)) | 0 | - | 2 |
| WebRemoteControlRelayV2Device | crates/zc-shared/src/protocol.rs:732 | pub | endpoint | 1/1 (AppSettings (zc-shared)) | 0 | - | 2 |
| ProviderProvisioningCredentialEntry | crates/zc-shared/src/provider_provisioning.rs:177 | pub | credential | 1/1 (ProviderProvisioningEnvelope (zc-shared)) | 0 | - | 2 |
| ServerRemoteIdentity | crates/zc-shared/src/server_remote.rs:158 | pub | host | 1/1 (ServerRemoteInfo (zc-shared)) | 0 | - | 2 |
| SessionDebugRound | crates/zc-shared/src/session_debug.rs:199 | pub | token | 1/1 (SessionDebugSnapshot (zc-shared)) | 0 | - | 2 |
| SessionDebugNetworkEntry | crates/zc-shared/src/session_debug.rs:248 | pub | url,headers | 1/1 (SessionDebugSnapshot (zc-shared)) | 0 | - | 2 |
| SourceServerReleaseArchive | crates/zc-shared/src/source_server/release.rs:126 | pub | url | 1/1 (SourceServerReleaseDescriptor (zc-shared)) | 0 | - | 2 |
| WebRemoteControlRelayDeviceRegisterInit | crates/zc-shared/src/web_remote_control.rs:360 | pub | passhash | 1/1 (WebRemoteControlRelayOutgoingMessage (zc-shared)) | 0 | - | 2 |
| WebRemoteControlRelayAuthInit | crates/zc-shared/src/web_remote_control.rs:386 | pub |  | 1/1 (WebRemoteControlRelayOutgoingMessage (zc-shared)) | 0 | - | 2 |
| WebRemoteControlRelayAuthResponse | crates/zc-shared/src/web_remote_control.rs:412 | pub |  | 1/1 (WebRemoteControlRelayOutgoingMessage (zc-shared)) | 0 | - | 2 |
| WebRemoteControlPlatformRequest | crates/zc-shared/src/web_remote_control.rs:1215 | pub | args | 1/1 (RelayDesktopControlEvent (zc-shared)) | 0 | - | 2 |
| ZCodeProtocolRequest | crates/zc-shared/src/zcode_protocol/index.rs:1063 | pub | params | 1/1 (ZCodeProtocolMessage (zc-shared)) | 0 | - | 2 |
| ZCodeProtocolNotification | crates/zc-shared/src/zcode_protocol/index.rs:1090 | pub | params | 1/1 (ZCodeProtocolMessage (zc-shared)) | 0 | - | 2 |
| ZCodeMcpServerStatusSnapshot | crates/zc-shared/src/zcode_protocol/index.rs:2367 | pub | authorization | 1/1 (ZCodeMcpListResult (zc-shared)) | 0 | - | 2 |
| ZCodeMcpResourceContent | crates/zc-shared/src/zcode_protocol/index.rs:2565 | pub | uri | 1/1 (ZCodeMcpReadResourceResult (zc-shared)) | 0 | - | 2 |
| ZCodeMcpUiResourceContent | crates/zc-shared/src/zcode_protocol/index.rs:2620 | pub | uri | 1/1 (ZCodeMcpUiReadResourceResult (zc-shared)) | 0 | - | 2 |
| ZCodeMcpUiResourceDescriptor | crates/zc-shared/src/zcode_protocol/index.rs:2802 | pub | uri | 1/1 (ZCodeMcpUiListResourcesResult (zc-shared)) | 0 | - | 2 |
| ZCodeMcpUiResourceTemplate | crates/zc-shared/src/zcode_protocol/index.rs:2873 | pub | uri | 1/1 (ZCodeMcpUiListResourceTemplatesResult (zc-shared)) | 0 | - | 2 |
| ZCodeBackgroundTaskInfo | crates/zc-shared/src/zcode_protocol/index.rs:6406 | pub | command | 1/1 (ZCodeSessionCancelBackgroundTaskResult (zc-shared)) | 0 | - | 2 |
| ZCodeProviderRuntimeHeadersApplied | crates/zc-shared/src/zcode_protocol/index.rs:7880 | pub | headers,auth | 1/1 (ZCodeProviderRuntimeHeadersResponse (zc-shared)) | 0 | - | 2 |
| ZCodeOfficialMcpAuthHeadersGranted | crates/zc-shared/src/zcode_protocol/index.rs:7981 | pub | headers | 1/1 (ZCodeOfficialMcpAuthHeadersResponse (zc-shared)) | 0 | - | 2 |
| ZCodeSavedWorkflowRun | crates/zc-shared/src/zcode_protocol/index.rs:9399 | pub | token,args | 1/1 (ZCodeWorkflowsRunsResult (zc-shared)) | 0 | - | 2 |
| ZCodePluginManifestMetadata | crates/zc-shared/src/zcode_protocol/index.rs:10814 | pub | url | 1/1 (ZCodePluginsDescribeResult (zc-shared)) | 0 | - | 2 |
| UserInputQuestionPayload | crates/zc-shared/src/zcode_protocol_v4/snapshot.rs:997 | pub | header | 1/1 (UserInputRequestPayload (zc-shared)) | 0 | - | 2 |
| HelloAuth | crates/zc-shared/src/zcode_protocol_v4/transport.rs:199 | pub |  | 1/1 (HelloMessage (zc-shared)) | 0 | - | 2 |
| V4WorkflowRunEvent | crates/zc-shared/src/zcode_protocol_v4/transport.rs:1609 | pub |  | 1/1 (V4ConversationWorkflowRunEventsResult (zc-shared)) | 0 | - | 2 |
| WorkflowRunWorkspaceNode | crates/zc-shared/src/zcode_protocol_v4/workflow_workspace.rs:183 | pub | args | 1/1 (V4ConversationWorkflowRunWorkspaceResult (zc-shared)) | 0 | - | 2 |
| CloudContentBundle | crates/zc-shared/src/cloud_content.rs:328 | pub | url | 1/1 (CloudContentInteractiveBundleHero (zc-shared)) | 0 | - | 3 |
| ZCodeAgentMcpStdioServer | crates/zc-shared/src/mcp.rs:465 | pub | command,args,env | 1/1 (ZCodeAgentMcpServer (zc-shared)) | 0 | - | 3 |
| ZCodeAgentMcpRemoteServer | crates/zc-shared/src/mcp.rs:491 | pub | url,headers,auth | 1/1 (ZCodeAgentMcpServer (zc-shared)) | 0 | - | 3 |
| EmbeddedBrowserPermissionScreenOption | crates/zc-shared/src/platform.rs:1296 | pub | url | 1/1 (EmbeddedBrowserPermissionPromptEvent (zc-shared)) | 0 | - | 3 |
| RemoteRuntimeAssetSettings | crates/zc-shared/src/source_server/release.rs:242 | pub | url | 1/1 (AppSettings (zc-shared)) | 0 | - | 3 |
| SSHConfigAliasOption | crates/zc-shared/src/platform.rs:894 | pub | host,privatekey | 1/1 (WebRemoteControlPlatformMethodResult (zc-shared)) | 0 | - | 4 |
| SSHRemoteTargetSnapshot | crates/zc-shared/src/protocol.rs:328 | pub | host,privatekey,password,credential,passphrase | 1/1 (SshRemoteHostKeyTarget (zc-shared)) | 0 | - | 4 |
| ToolCallRow | crates/zc-shared/src/zcode_protocol_v4/rows.rs:795 | pub | input | 1/1 (V4ConversationPlansResult (zc-shared)) | 0 | - | 4 |
| NetworkRuntimeConfig | crates/zc-contracts/src/config/index.rs:263 | pub | proxy | 1/1 (RuntimeConfig (zc-contracts)) | 0 | - | 5 |
| PersistedAttachmentResourceMetadata | crates/zc-core/src/runtime/helpers/attachment_artifacts.rs:24 | pub | uri | 1/1 (PersistedAttachmentResource (zc-core)) | 0 | - | 5 |
| BrowserAmbientContext | crates/zc-core/src/runtime/helpers/conversation.rs:178 | pub | url | 1/1 (BuildRuntimeUserEntriesFromTurnOptions (zc-core)) | 0 | - | 5 |
| PluginSandboxHandle | crates/zc-shared/src/mcp_apps/contract.rs:660 | pub | url | 1/1 (PluginSandboxRegisterResultPayload (zc-shared)) | 0 | - | 5 |
| NetworkRequestRecord | crates/zc-shared/src/network_capture.rs:72 | pub | url | 1/1 (NetworkCaptureBatch (zc-shared)) | 0 | - | 5 |
| RemoteRuntimeToolDescriptor | crates/zc-shared/src/runtime_tool_runtime.rs:34 | pub | env | 1/1 (ResolvedRemoteRuntimeTool (zc-shared)) | 0 | - | 5 |
| ZCodeEndpointUrls | crates/zc-shared/src/zcode_endpoint.rs:127 | pub | url | 1/1 (RuntimeProductEndpointConfig (zc-shared)) | 0 | - | 5 |
| ZCodeToolExecResource | crates/zc-shared/src/zcode_protocol/index.rs:1831 | pub | token | 1/1 (HostToolExecResourceResponse (zc-shared)) | 0 | - | 5 |
| ZCodeUserInputQuestion | crates/zc-shared/src/zcode_protocol/index.rs:7604 | pub | header | 1/1 (ZCodeUserInputRequestParams (zc-shared)) | 0 | - | 5 |
| McpOAuthCanonicalCredentials | crates/zc-adapters/src/mcp/oauth_credentials.rs:71 | pub | credential,token | 1/1 (PublishedCanonicalCredentials (zc-adapters)) | 0 | - | 6 |
| RedirectFetchContent | crates/zc-core/src/tool/handlers/webfetch_types.rs:33 | pub | url | 1/1 (FetchAndExtractContentResult (zc-core)) | 0 | - | 6 |
| WebFetchInput | crates/zc-contracts/src/tools/webfetch.rs:36 | pub | url | 1/1 (WebFetchToolCall (zc-contracts)) | 0 | - | 7 |
| HttpErrorFetchContent | crates/zc-core/src/tool/handlers/webfetch_types.rs:48 | pub | url | 1/1 (FetchAndExtractContentResult (zc-core)) | 0 | - | 7 |
| FeedbackAttachment | crates/zc-shared/src/feedback.rs:343 | pub | url | 1/1 (FeedbackTicketDetail (zc-shared)) | 0 | - | 7 |
| ZCodeMcpResourceSample | crates/zc-shared/src/zcode_protocol/index.rs:1734 | pub | token | 1/1 (HostMcpResourceSamplesResponse (zc-shared)) | 0 | - | 7 |
| AiSdkProviderConfig | crates/zc-adapters/src/model/model_execution.rs:98 | priv | apikey,url,headers | 1/1 (AiSdkModelSnapshot (zc-adapters)) | 0 | - | 8 |
| GenerateResponseInfo | crates/zc-aisdk/src/types.rs:751 | pub | headers | 1/1 (GenerateResult (zc-aisdk)) | 0 | - | 8 |
| ProviderNativeToolSpec | crates/zc-contracts/src/tools/contract.rs:182 | pub | args | 1/1 (ToolContractDeclaration (zc-contracts)) | 2 | - | 8 |
| WebSearchResultItem | crates/zc-contracts/src/tools/websearch.rs:153 | pub | url | 1/1 (WebSearchOutput (zc-contracts)) | 0 | - | 8 |
| MemoryFileTargetInput | crates/zc-core/src/tool/executor/memory_file_permission.rs:21 | pub | input | 1/1 (MemoryFilePermissionInput (zc-core)) | 0 | - | 8 |
| ZCodeStreamingToolInputState | crates/zc-shared/src/streaming_tool_input_preview.rs:23 | pub | input | 1/1 (ZCodeToolProjectionMemory (zc-shared)) | 0 | - | 8 |
| WebFetchOutput | crates/zc-contracts/src/tools/webfetch.rs:66 | pub | url,uri | 1/1 (WebFetchToolResult (zc-contracts)) | 0 | - | 9 |
| Layer | crates/zc-net/src/proxy.rs:542 | priv | endpoint | 1/1 (ProxyConfig (zc-net)) | 1 | - | 10 |
| BashCommandAnalysis | crates/zc-core/src/tool/handlers/bash_command_parser.rs:110 | pub | command | 1/1 (OriginalAnalysis (zc-core)) | 0 | - | 11 |
| CachedFetchContent | crates/zc-core/src/tool/handlers/webfetch_types.rs:8 | pub | uri,url | 1/1 (FetchAndExtractContentResult (zc-core)) | 0 | - | 11 |
| ExecutionEnvOverlay | crates/zc-contracts/src/interfaces/execution_port.rs:180 | pub |  | 1/1 (ExecutionRequest (zc-contracts)) | 0 | - | 12 |
| WorkflowGraphOpRecord | crates/zc-contracts/src/workflow/index.rs:1484 | pub |  | 1/1 (WorkflowGraphRecord (zc-contracts)) | 0 | - | 12 |
| RecalledMemory | crates/zc-core/src/memory/recall/types.rs:76 | pub | header | 1/1 (PrefetchedMemory (zc-core)) | 1 | - | 12 |
| RunRecord | crates/zc-dwf/src/index.rs:616 | pub | args,token | 1/1 (DwfRunListItem (zc-adapters)) | 0 | - | 14 |
| BashInput | crates/zc-contracts/src/tools/bash.rs:66 | pub | command | 1/1 (BashToolCall (zc-contracts)) | 0 | - | 15 |
| WebSearchSource | crates/zc-contracts/src/tools/websearch.rs:135 | pub | url | 1/1 (WebSearchOutput (zc-contracts)) | 0 | - | 15 |
| FetchBody | crates/zc-net/src/fetch.rs:56 | pub | headers | 1/1 (FetchRequest (zc-net)) | 0 | - | 18 |
| ResolvedSpawnCommand | crates/zc-adapters/src/exec/execution_command.rs:41 | pub | args,env | 1/1 (PreparedChildSpawn (zc-adapters)) | 0 | - | 20 |
| NodeRecord | crates/zc-dwf/src/index.rs:729 | pub | input | 1/1 (DwfWorldNodeRow (zc-adapters)) | 0 | - | 21 |
| TurnSteerInput | crates/zc-contracts/src/interfaces/session_port.rs:834 | pub | credential,input | 1/1 (SteerInputArg (zc-core)) | 0 | - | 23 |
| BrowserCommand | crates/zc-contracts/src/interfaces/browser_control_port.rs:643 | pub | url | 1/1 (BrowserControlExecuteInput (zc-contracts)) | 0 | - | 38 |
| Tool | crates/zc-aisdk/src/types.rs:332 | pub | args | 1/1 (CallOptions (zc-aisdk)) | 0 | - | 107 |
| Message | crates/zc-aisdk/src/types.rs:263 | pub |  | 1/1 (CallOptions (zc-aisdk)) | 0 | - | 137 |
| ExecutableToolCall | crates/zc-core/src/tool/types.rs:1190 | pub | input | 1/1 (ResolvedDeferredToolCall (zc-core)) | 0 | - | 139 |
| SelectionPrompt | crates/zc-shared/src/bots/bots.rs:1628 | pub | token | 1/2 (BotOutboundMessage (zc-shared)) | 0 | - | 2 |
| FeedbackCommentAttachment | crates/zc-shared/src/feedback.rs:374 | pub | url | 1/2 (FeedbackComment (zc-shared)) | 0 | - | 2 |
| HighspeedRequestAuth | crates/zc-shared/src/highspeed.rs:348 | pub | apikey,headers | 1/2 (HighspeedTurnExecution (zc-shared)) | 0 | - | 2 |
| PluginHookDetail | crates/zc-shared/src/plugin_types.rs:74 | pub | args,command | 1/2 (InstalledPluginSummary (zc-shared)) | 0 | - | 2 |
| SSHUpdateTarget | crates/zc-shared/src/source_server/contracts.rs:262 | pub | host | 1/2 (SourceServerUpdateTarget (zc-shared)) | 0 | - | 2 |
| CodingPlanActivitySummary | crates/zc-shared/src/usage_stats.rs:844 | pub | token | 1/2 (CodingPlanActivitySnapshot (zc-shared)) | 0 | - | 2 |
| WebRemoteControlWorkspaceBridgeRequest | crates/zc-shared/src/web_remote_control.rs:2507 | pub | token | 1/2 (WebRemoteControlWindowControlRequest (zc-shared)) | 0 | - | 2 |
| ZCodeSharedContextProvenance | crates/zc-shared/src/zcode_protocol/index.rs:3263 | pub | url | 1/2 (ZCodeSessionImportHistory (zc-shared)) | 0 | - | 2 |
| ZCodeProviderRequestAuth | crates/zc-shared/src/zcode_protocol/index.rs:7862 | pub | apikey,headers | 1/2 (ZCodeProviderRuntimeHeadersApplied (zc-shared)) | 0 | - | 2 |
| WorkflowRunArtifactVersion | crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs:180 | pub | uri | 1/2 (WorkflowRunArtifact (zc-shared)) | 0 | - | 2 |
| ConversationSharePreviewArtifact | crates/zc-shared/src/conversation_share.rs:798 | pub | url | 2/2 (ConversationSharePreviewWire (zc-shared), ConversationSharePreview (zc-shared)) | 0 | - | 3 |
| ConversationShareContinuationArtifact | crates/zc-shared/src/conversation_share.rs:898 | pub | url | 2/2 (ConversationShareContinuationWire (zc-shared), ConversationShareContinuation (zc-shared)) | 0 | - | 3 |
| HookShell | crates/zc-shared/src/hooks.rs:57 | pub | command | 2/2 (Hook (zc-shared), HookConfig (zc-shared)) | 0 | - | 3 |
| ZCodeProcessResourceSample | crates/zc-shared/src/zcode_protocol/index.rs:1907 | pub | token | 1/2 (AgentLaneResourceSample (zc-shared)) | 0 | - | 3 |
| ZCodePluginInfo | crates/zc-shared/src/zcode_protocol/index.rs:8379 | pub | url | 2/2 (ZCodePluginsListResult (zc-shared), ZCodePluginsSetEnabledResult (zc-shared)) | 0 | - | 3 |
| ZCodeSavedWorkflowEntry | crates/zc-shared/src/zcode_protocol/index.rs:8932 | pub | args | 2/2 (ZCodeWorkflowsListResult (zc-shared), ZCodeWorkflowsForRunResult (zc-shared)) | 0 | - | 3 |
| PendingPermission | crates/zc-contracts/src/interfaces/session_port.rs:458 | pub | input | 1/2 (SessionProjection (zc-contracts)) | 1 | - | 4 |
| WorldReadInput | crates/zc-dwf/src/index.rs:468 | pub | args | 1/2 (NodeRecord (zc-dwf)) | 0 | - | 4 |
| PipeDef | crates/zc-schema/src/schema.rs:219 | pub | input | 1/2 (Kind (zc-schema)) | 1 | - | 4 |
| ModelExecutionRequestAuth | crates/zc-shared/src/model_execution.rs:159 | pub | apikey,headers | 2/2 (ModelExecution (zc-shared), OffPeakReplaceTicketParams (zc-shared)) | 0 | - | 4 |
| EnabledValue | crates/zc-shared/src/project_access_token.rs:307 | priv | token | 1/2 (EntryState (zc-shared)) | 1 | - | 4 |
| BrowserCommand | crates/zc-shared/src/browser_use/commands.rs:1266 | pub | url | 2/2 (NodeReplBrowserBrokerExecuteRequest (zc-shared), ZCodeBrowserExecuteParams (zc-shared)) | 0 | - | 5 |
| FeedbackDeviceInfo | crates/zc-shared/src/feedback.rs:144 | pub | host | 2/2 (CreateFeedbackTicketInput (zc-shared), FeedbackTicketDetail (zc-shared)) | 0 | - | 5 |
| SavedWorkflowEntry | crates/zc-contracts/src/tools/saved_workflow.rs:290 | pub | args | 2/2 (ListSavedWorkflowsOutput (zc-contracts), SavedWorkflowListResult (zc-core)) | 0 | - | 7 |
| OpenInEditorRemoteTarget | crates/zc-shared/src/platform.rs:676 | pub | host | 2/2 (FileApplicationTarget (zc-shared), OpenInEditorOptions (zc-shared)) | 0 | - | 8 |
| SubagentContextBuilderConfig | crates/zc-core/src/subagent/context_builder.rs:41 | pub | env | 1/2 (SubagentContextBuilder (zc-core)) | 0 | - | 9 |
| BrowserPlaywrightAction | crates/zc-contracts/src/interfaces/browser_control_port.rs:341 | pub | url | 1/2 (BrowserCommand (zc-contracts)) | 0 | - | 10 |
| ModelRequestAuth | crates/zc-contracts/src/model/invocation_context.rs:136 | pub | apikey,headers | 2/2 (ResolveRequestInput (zc-adapters), RefreshRuntimeHeadersResult (zc-contracts)) | 1 | - | 10 |
| PendingSteerInputInfo | crates/zc-contracts/src/interfaces/session_port.rs:498 | pub | input | 1/2 (SessionProjection (zc-contracts)) | 1 | - | 11 |
| CanonicalWorkspaceHookEntryData | crates/zc-shared/src/workspace_hook_digest.rs:44 | pub | command,args | 1/2 (WorkspaceHookBundleSnapshotData (zc-shared)) | 0 | - | 13 |
| ContextBuilderConfig | crates/zc-core/src/context/types.rs:225 | pub | env | 1/2 (ContextBuilder (zc-core)) | 0 | - | 15 |
| BashCommandInvocation | crates/zc-core/src/tool/handlers/bash_command_parser.rs:85 | pub | argv,env | 1/2 (BashCommandAnalysis (zc-core)) | 0 | - | 24 |
| ExecutionCommand | crates/zc-contracts/src/interfaces/execution_port.rs:67 | pub | args,command | 2/2 (CwdCapturePlan (zc-adapters), ExecutionRequest (zc-contracts)) | 0 | - | 27 |
| PermissionDecisionResult | crates/zc-core/src/permission/service.rs:145 | pub | input | 2/2 (MemoryFilePermissionInput (zc-core), PermissionHookInputRecheckResult (zc-core)) | 0 | - | 31 |
| PermissionFlowResult | crates/zc-core/src/tool/executor/permission_response.rs:27 | pub | input | 2/2 (PermissionResponseTransition (zc-core), PermissionResponseTransition (zc-core)) | 0 | - | 37 |
| PermissionFlowResult | crates/zc-core/src/tool/executor/permission_response.rs:234 | pub | input | 2/2 (PermissionResponseTransition (zc-core), PermissionResponseTransition (zc-core)) | 0 | - | 37 |
| TurnState | crates/zc-core/src/agent/turn_state.rs:102 | pub | input | 2/2 (DrainedTurnPendingInputs (zc-core), TurnMachineImpl (zc-core)) | 0 | - | 38 |
| Url | crates/zc-net/src/url.rs:100 | pub | password,host | 2/2 (Request (zc-net), Response (zc-net)) | 0 | - | 225 |
| DynamicWorkflowRunArtifactVersion | crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs:356 | pub | uri | 1/3 (DynamicWorkflowRunArtifact (zc-contracts)) | 0 | - | 2 |
| BrowserPlaywrightAction | crates/zc-shared/src/browser_use/commands.rs:748 | pub | url | 1/3 (BrowserCommand (zc-shared)) | 0 | - | 2 |
| BrowserUserTabInfo | crates/zc-shared/src/browser_use/result.rs:92 | pub | url | 1/3 (BrowserCommandResult (zc-shared)) | 0 | - | 2 |
| BrowserResponseMeta | crates/zc-shared/src/browser_use/result.rs:186 | pub | url | 1/3 (BrowserCommandResult (zc-shared)) | 0 | - | 2 |
| SettingsSyncSourceRootSummary | crates/zc-shared/src/settings_sync.rs:250 | pub | command | 1/3 (SettingsSyncCategorySummary (zc-shared)) | 0 | - | 2 |
| WebRemoteControlSessionCreateResponse | crates/zc-shared/src/web_remote_control.rs:1066 | pub | token | 1/3 (WebRemoteControlWorkspaceSwitchSuccessResponse (zc-shared)) | 0 | - | 2 |
| WebRemoteControlPlatformRequestPayload | crates/zc-shared/src/web_remote_control.rs:1626 | pub | args | 1/3 (WebRemoteControlAppPayload (zc-shared)) | 0 | - | 2 |
| ZCodeProtocolMcpStdioServer | crates/zc-shared/src/zcode_protocol/index.rs:2156 | pub | command,args,env | 1/3 (ZCodeProtocolMcpServer (zc-shared)) | 0 | - | 2 |
| ZCodeProtocolMcpRemoteServer | crates/zc-shared/src/zcode_protocol/index.rs:2182 | pub | url,headers,auth | 1/3 (ZCodeProtocolMcpServer (zc-shared)) | 0 | - | 2 |
| AskUserQuestion | crates/zc-contracts/src/tools/ask_user_question.rs:156 | pub | header | 2/3 (AskUserQuestionInput (zc-contracts), AskUserQuestionOutput (zc-contracts)) | 1 | - | 3 |
| BotGroupCard | crates/zc-shared/src/bots/bots.rs:670 | pub | authorization | 2/3 (BotInboundMessage (zc-shared), BotOutboundMessage (zc-shared)) | 0 | - | 3 |
| BrowserTabSummary | crates/zc-shared/src/browser_use/result.rs:59 | pub | url | 1/3 (BrowserCommandResult (zc-shared)) | 0 | - | 3 |
| BrowserSnapshot | crates/zc-shared/src/browser_use/snapshot.rs:187 | pub | url | 1/3 (BrowserCommandResult (zc-shared)) | 0 | - | 3 |
| UserInfo | crates/zc-shared/src/oauth.rs:209 | pub | url | 2/3 (OAuthSessionCallbackResult (zc-shared), OAuthCachedSessionRestoreResult (zc-shared)) | 0 | - | 3 |
| ZCodeWorkspaceModelToolCall | crates/zc-shared/src/zcode_protocol/index.rs:6782 | pub | input | 2/3 (ZCodeWorkspaceModelMessage (zc-shared), ZCodeWorkspaceGenerateTextResult (zc-shared)) | 0 | - | 3 |
| ToolCallState | crates/zc-core/src/agent/turn_state.rs:205 | pub | input | 1/3 (TurnState (zc-core)) | 0 | - | 4 |
| PermissionResultState | crates/zc-core/src/agent/turn_state.rs:305 | pub | input | 1/3 (TurnState (zc-core)) | 0 | - | 4 |
| BrowserBackendDescriptor | crates/zc-shared/src/browser_use/backend.rs:99 | pub |  | 2/3 (BrowserBackendListResult (zc-shared), NodeReplBrowserBrokerSuccess (zc-shared)) | 0 | - | 4 |
| BrowserPageState | crates/zc-shared/src/browser_use/command_metadata.rs:424 | pub | url | 1/3 (BrowserCommandResult (zc-shared)) | 0 | - | 4 |
| ZCodeMcpServerAuthorization | crates/zc-shared/src/zcode_protocol/index.rs:2357 | pub | authorization,url | 2/3 (ZCodeMcpServer (zc-shared), ZCodeMcpServerStatusSnapshot (zc-shared)) | 0 | - | 4 |
| ZCodeElicitationRequest | crates/zc-shared/src/zcode_task_types_core.rs:1861 | pub | header | 2/3 (BotTaskBroadcastPayload (zc-shared), ZCodeSessionRuntimeSnapshot (zc-shared)) | 0 | - | 5 |
| ZCodeAssistantPresentationToolCall | crates/zc-shared/src/assistant_presentation.rs:20 | pub | input | 2/3 (ZCodeAssistantPresentationBlock (zc-shared), BuildZCodeAssistantPresentationOptions (zc-shared)) | 0 | - | 6 |
| SourceServerRecord | crates/zc-shared/src/source_server/contracts.rs:563 | pub | host | 3/3 (ProjectMigrationSettings (zc-services), AppSettings (zc-shared), SourceServerManagementSnapshot (zc-shared)) | 0 | - | 6 |
| HttpClientEgressInfo | crates/zc-contracts/src/interfaces/http_client_port.rs:170 | pub | proxy | 2/3 (NetworkRequestStatusPayload (zc-contracts), HttpClientResponse (zc-contracts)) | 0 | - | 7 |
| Refine | crates/zc-schema/src/schema.rs:123 | pub | params | 1/3 (CheckKind (zc-schema)) | 1 | - | 8 |
| CompactToolCall | crates/zc-core/src/compact/manual.rs:30 | pub | input | 1/3 (CompactModelMessage (zc-core)) | 0 | - | 11 |
| ProjectAccessTokenResult | crates/zc-shared/src/project_access_token.rs:108 | pub | token | 1/3 (Pending (zc-shared)) | 1 | - | 15 |
| NetworkEgressEnvPolicy | crates/zc-adapters/src/network/subprocess_env.rs:17 | pub | proxy | 3/3 (BuildExecutionEnvOptions (zc-adapters), McpNetworkEnvOptions (zc-adapters), NetworkEgressEnvOptions (zc-adapters)) | 1 | - | 16 |
| ZCodeBackgroundTaskControlItem | crates/zc-shared/src/background_task_controls.rs:48 | pub | command | 2/3 (ZCodeBackgroundTaskControlItemsUpdate (zc-shared), ZCodeSessionRuntimeSnapshot (zc-shared)) | 0 | - | 21 |
| HookSpecificOutput | crates/zc-contracts/src/hooks/index.rs:430 | pub | input | 1/3 (HookJsonOutput (zc-contracts)) | 0 | - | 32 |
| ToolCall | crates/zc-aisdk/src/types.rs:638 | pub | input | 2/3 (Content (zc-aisdk), StreamPart (zc-aisdk)) | 0 | - | 58 |
| McpServerStatus | crates/zc-contracts/src/interfaces/mcp_port.rs:301 | pub | authorization | 2/3 (McpConnectionSnapshot (zc-contracts), McpSidebarState (zc-tui)) | 0 | - | 62 |
| McpServerAuthorization | crates/zc-contracts/src/interfaces/mcp_port.rs:291 | pub | authorization,url | 1/4 (McpServerStatus (zc-contracts)) | 0 | - | 2 |
| WebRemoteControlLocalWorkspaceBridge | crates/zc-shared/src/web_remote_control.rs:2116 | pub | token,url | 1/4 (WebRemoteControlWorkspaceBridge (zc-shared)) | 0 | - | 2 |
| WebRemoteControlRemoteWorkspaceBridge | crates/zc-shared/src/web_remote_control.rs:2137 | pub | token,url | 1/4 (WebRemoteControlWorkspaceBridge (zc-shared)) | 0 | - | 2 |
| ZCodeProtocolMcpOAuth | crates/zc-shared/src/zcode_protocol/index.rs:2064 | pub | secret | 1/4 (ZCodeProtocolMcpRemoteServer (zc-shared)) | 0 | - | 2 |
| TaskStopDisplay | crates/zc-shared/src/zcode_protocol_v4/tool_display.rs:311 | pub | command | 1/4 (ToolResultDisplay (zc-shared)) | 0 | - | 2 |
| CuaDisplay | crates/zc-shared/src/zcode_protocol_v4/tool_display.rs:422 | pub | input | 1/4 (ToolResultDisplay (zc-shared)) | 0 | - | 2 |
| MarketingVisual | crates/zc-shared/src/marketing_touch.rs:531 | pub | args | 2/4 (MarketingPopup (zc-shared), MarketingBanner (zc-shared)) | 0 | - | 3 |
| ZCodePluginUiSurface | crates/zc-shared/src/zcode_protocol/index.rs:8287 | pub | uri | 2/4 (ZCodePluginInfo (zc-shared), ZCodePluginsListUiSurfacesResult (zc-shared)) | 0 | - | 3 |
| ZCodeSavedWorkflowMeta | crates/zc-shared/src/zcode_protocol/index.rs:8882 | pub | args | 3/4 (ZCodeSavedWorkflowRead (zc-shared), ZCodeWorkflowsUpdateMetaParams (zc-shared), ZCodeWorkflowsSaveParams (zc-shared)) | 0 | - | 4 |
| ZCodePersistedToolCall | crates/zc-shared/src/zcode_task_types_core.rs:3207 | pub | input | 2/4 (ZCodeTaskSnapshotToolCallsSlice (zc-shared), ZCodePersistedMessage (zc-shared)) | 0 | - | 4 |
| FilePart | crates/zc-aisdk/src/types.rs:106 | pub |  | 2/4 (UserPart (zc-aisdk), AssistantPart (zc-aisdk)) | 0 | - | 10 |
| WorkflowLaunchMeta | crates/zc-shared/src/zcode_protocol_v4/workflow_row_meta.rs:610 | pub | args | 4/4 (ControlOnlyTurnRuntimeCommand (zc-core), SettingsTurn (zc-core), TurnHeaderRow (zc-shared)) | 0 | - | 18 |
| TuiCopy | crates/zc-i18n/src/types.rs:49 | pub | input | 4/4 (ZCodeCopy (zc-i18n), ContentPaneProps (zc-tui), MessageRowProps (zc-tui)) | 0 | - | 102 |
| ZCodePendingPermission | crates/zc-shared/src/zcode_protocol/index.rs:3907 | pub | input | 1/5 (ZCodeSessionProjection (zc-shared)) | 0 | - | 2 |
| CuaMedia | crates/zc-shared/src/zcode_protocol_v4/tool_display.rs:408 | pub | uri | 1/5 (CuaDisplay (zc-shared)) | 0 | - | 2 |
| SSHProfileTarget | crates/zc-shared/src/source_server/contracts.rs:166 | pub | host,privatekey,password,credential,passphrase | 2/5 (SourceServerProfileTarget (zc-shared), ConnectionProfile (zc-shared)) | 0 | - | 3 |
| WebRemoteControlStartResult | crates/zc-shared/src/web_remote_control.rs:922 | pub | token,url | 2/5 (WebRemoteControlStartOperationResult (zc-shared), WebRemoteControlSessionCreateResponse (zc-shared)) | 0 | - | 3 |
| StepResponse | crates/zc-aisdk/src/generate_text.rs:84 | pub | headers | 2/5 (StepResult (zc-aisdk), TextStreamPart (zc-aisdk)) | 0 | - | 8 |
| TuiInputCopy | crates/zc-i18n/src/types.rs:95 | pub | input | 1/5 (TuiCopy (zc-i18n)) | 0 | - | 8 |
| TuiLoginSetupCopy | crates/zc-i18n/src/types.rs:122 | pub | input | 1/5 (TuiCopy (zc-i18n)) | 0 | - | 8 |
| McpToolUiDescriptor | crates/zc-shared/src/mcp_apps/contract.rs:311 | pub | uri | 2/5 (McpToolDescriptor (zc-contracts), ToolMetadataMcpPresentation (zc-core)) | 1 | - | 9 |
| PermissionRequestHookDecision | crates/zc-contracts/src/hooks/index.rs:401 | pub | input | 2/5 (HookSpecificOutput (zc-contracts), HookRunResult (zc-core)) | 0 | - | 11 |
| BackgroundTaskInfo | crates/zc-contracts/src/interfaces/session_port.rs:614 | pub | command | 3/5 (SessionProjection (zc-contracts), BackgroundTaskCancelResult (zc-contracts), RuntimeBackgroundStopTarget (zc-core)) | 1 | - | 34 |
| EmbeddedSearchBackend | crates/zc-contracts/src/interfaces/execution_port.rs:195 | pub | command,args,env | 3/5 (ExecutionEmbeddedSearchPrelude (zc-contracts), AgentRuntimeConfig (zc-core), ToolEmbeddedSearchContext (zc-core)) | 1 | - | 35 |
| MarketingAction | crates/zc-shared/src/marketing_touch.rs:440 | pub | args | 2/6 (MarketingButton (zc-shared), MarketingBannerButton (zc-shared)) | 0 | - | 3 |
| TuiLoginSetupOptionsCopy | crates/zc-i18n/src/types.rs:135 | pub | apikey,auth | 1/6 (TuiLoginSetupCopy (zc-i18n)) | 0 | - | 8 |
| TuiSidebarContextCopy | crates/zc-i18n/src/types.rs:293 | pub | token | 1/6 (TuiSidebarCopy (zc-i18n)) | 0 | - | 8 |
| ZCodeMessagePart | crates/zc-shared/src/zcode_protocol_legacy_types.rs:1563 | pub | url,token,command | 1/6 (ZCodeMessageWithParts (zc-shared)) | 0 | - | 10 |
| SavedWorkflowMeta | crates/zc-contracts/src/tools/saved_workflow.rs:265 | pub | args | 4/6 (SavedWorkflowParseResult (zc-core), ResolvedSavedWorkflow (zc-core), SaveSavedWorkflowOptions (zc-core)) | 0 | - | 13 |
| TypedToolOutput | crates/zc-aisdk/src/tools.rs:216 | pub | input | 2/6 (StepContent (zc-aisdk), TextStreamPart (zc-aisdk)) | 0 | - | 16 |
| TypedToolCall | crates/zc-aisdk/src/tools.rs:160 | pub | input | 2/6 (StepContent (zc-aisdk), TextStreamPart (zc-aisdk)) | 0 | - | 17 |
| RequestInfo | crates/zc-aisdk/src/types.rs:744 | pub |  | 3/6 (StepResult (zc-aisdk), TextStreamPart (zc-aisdk), GenerateResult (zc-aisdk)) | 1 | - | 22 |
| MarketingOpenUrlArgs | crates/zc-shared/src/marketing_touch.rs:418 | pub | url | 1/7 (MarketingAction (zc-shared)) | 0 | - | 2 |
| ZCodePluginHookDetail | crates/zc-shared/src/zcode_protocol/index.rs:8085 | pub | command,args | 2/7 (ZCodePluginInfo (zc-shared), ZCodeInstalledPluginSummary (zc-shared)) | 0 | - | 3 |
| ServerConnectOptions | crates/zc-shared/src/remote_target.rs:63 | pub | url,token | 1/7 (RemoteTarget (zc-shared)) | 0 | - | 6 |
| ZCodePluginStoreListing | crates/zc-shared/src/zcode_protocol/index.rs:10022 | pub | url | 4/7 (PluginDisplayNameInput (zc-shared), ZCodePluginsResolveSuggestedReferenceResult (zc-shared), ZCodeAvailablePluginSummary (zc-shared)) | 0 | - | 8 |
| ZCodeToolState | crates/zc-shared/src/zcode_protocol_legacy_types.rs:1136 | pub | input | 1/7 (ZCodeMessagePart (zc-shared)) | 0 | - | 9 |
| SharedContextImportV2State | crates/zc-shared/src/zcode_protocol_v4/shared_context_import.rs:86 | pub | url | 1/8 (SharedContextImportState (zc-shared)) | 0 | - | 2 |
| SSHConnectOptions | crates/zc-shared/src/remote_target.rs:14 | pub | host,password,privatekey,passphrase | 2/8 (SshRemoteHostKeyTarget (zc-shared), RemoteTarget (zc-shared)) | 0 | - | 8 |
| NodeReplCuaAppDisplay | crates/zc-shared/src/zcode_protocol_v4/tool_display.rs:697 | pub | appkey | 1/9 (NodeReplImagesDisplay (zc-shared)) | 0 | - | 2 |
| ZCodeElicitationQuestion | crates/zc-shared/src/zcode_task_types_core.rs:1907 | pub | header | 3/9 (BotPendingElicitation (zc-shared), BotOutboundElicitationRequest (zc-shared), ZCodeElicitationRequest (zc-shared)) | 0 | - | 5 |
| ProviderApiConfigInput | crates/zc-provider/src/config/provider_config.rs:467 | pub | url,headers | 1/9 (ProviderConfigObject (zc-provider)) | 0 | - | 8 |
| ProviderAccessConfigObject | crates/zc-provider/src/config/provider_config.rs:390 | pub | apikey | 1/9 (ProviderConfigObject (zc-provider)) | 0 | - | 13 |
| PendingTurnInput | crates/zc-contracts/src/interfaces/session_port.rs:1447 | pub | input | 3/9 (DrainedTurnPendingInputs (zc-core), TurnState (zc-core), ActiveTurnSteeringState (zc-core)) | 0 | - | 16 |
| Source | crates/zc-aisdk/src/types.rs:602 | pub | url | 4/9 (StepContent (zc-aisdk), TextStreamPart (zc-aisdk), Content (zc-aisdk)) | 0 | - | 32 |
| ToolCall | crates/polybius/src/chat_parts.rs:41 | pub | input | 2/9 (PartKind (polybius), PartChange (polybius)) | 0 | - | 38 |
| Headers | crates/zc-net/src/headers.rs:17 | pub |  | 9/9 (IncomingResponse (zc-adapters), Request (zc-net), Response (zc-net)) | 2 | - | 73 |
| ProviderSiteMatchConfigRule | crates/zc-provider/src/config/model_config.rs:602 | pub | url | 1/10 (ModelConfigRule (zc-provider)) | 0 | - | 4 |
| ApiKeyAccessConfigObject | crates/zc-provider/src/config/provider_config.rs:153 | pub | apikey,url | 1/10 (ProviderAccessConfigObject (zc-provider)) | 0 | - | 6 |
| HookConfig | crates/zc-contracts/src/hooks/index.rs:744 | pub | command | 1/10 (HookMatcherConfig (zc-contracts)) | 0 | - | 46 |
| ToolExecutionResult | crates/zc-core/src/tool/types.rs:1114 | pub | input | 8/10 (ToolOutcome (polybius), EmitFileMutationCheckpointOptions (zc-core), ExecuteToolsResult (zc-core)) | 0 | - | 101 |
| RegistryProviderApiObject | crates/zc-provider/src/resolver.rs:84 | pub | url,headers | 1/11 (RegistryProviderConfigObject (zc-provider)) | 0 | - | 3 |
| HookCommandConfig | crates/zc-contracts/src/hooks/index.rs:682 | pub | command | 1/11 (HookConfig (zc-contracts)) | 0 | - | 4 |
| HookProcessConfig | crates/zc-contracts/src/hooks/index.rs:718 | pub | args,command | 1/11 (HookConfig (zc-contracts)) | 0 | - | 4 |
| ToolExecutionFollowUpUserInput | crates/zc-core/src/tool/types.rs:1105 | pub | input | 2/11 (ToolOutcome (polybius), ToolExecutionResult (zc-core)) | 0 | - | 7 |
| BotGroupInputSource | crates/zc-shared/src/bots/bots.rs:1230 | pub | authorization | 3/11 (ConversationInputIntent (zc-shared), UserInputRow (zc-shared), QueueItem (zc-shared)) | 0 | - | 8 |
| RegistryProviderAccessObject | crates/zc-provider/src/resolver.rs:64 | pub | apikey | 1/11 (RegistryProviderConfigObject (zc-provider)) | 0 | - | 11 |
| RegistryApiKeyAccessObject | crates/zc-provider/src/resolver.rs:35 | pub | apikey,url | 1/12 (RegistryProviderAccessObject (zc-provider)) | 0 | - | 2 |
| McpHttpServerConfig | crates/zc-contracts/src/interfaces/mcp_port.rs:220 | pub | url,headers,auth | 1/12 (McpServerConfig (zc-contracts)) | 0 | - | 4 |
| McpSseServerConfig | crates/zc-contracts/src/interfaces/mcp_port.rs:238 | pub | url,headers,auth | 1/12 (McpServerConfig (zc-contracts)) | 0 | - | 4 |
| McpToolDisplayUi | crates/zc-shared/src/mcp_apps/schemas.rs:128 | pub | uri | 2/12 (PluginUiToolResultNotification (zc-shared), McpToolDisplay (zc-shared)) | 0 | - | 4 |
| ModelOptionSpecsData | crates/zc-shared/src/model_config.rs:329 | pub | token | 1/12 (RegistryModelConfigObject (zc-provider)) | 0 | - | 4 |
| McpStdioServerConfig | crates/zc-contracts/src/interfaces/mcp_port.rs:200 | pub | command,args,env,auth | 1/12 (McpServerConfig (zc-contracts)) | 0 | - | 11 |
| ZCodeOfficialMcpAuthConfig | crates/zc-contracts/src/interfaces/mcp_port.rs:171 | pub |  | 2/14 (McpStdioServerConfig (zc-contracts), McpHttpServerConfig (zc-contracts)) | 0 | - | 6 |
| McpOAuthConfig | crates/zc-contracts/src/interfaces/mcp_port.rs:116 | pub | secret | 2/14 (McpHttpServerConfig (zc-contracts), McpSseServerConfig (zc-contracts)) | 0 | - | 10 |
| WorkspaceHookDefinition | crates/zc-shared/src/workspace_hook_config.rs:280 | pub | command | 3/14 (HookDataSyncItem (zc-shared), WorkspaceHookMatcherConfig (zc-shared), CreateWorkspaceHookDeclarationDigestInput (zc-shared)) | 0 | - | 26 |
| FileData | crates/zc-aisdk/src/types.rs:41 | pub | url | 5/14 (StepContent (zc-aisdk), TextStreamPart (zc-aisdk), FilePart (zc-aisdk)) | 0 | - | 59 |
| WorkspaceHookProcessConfig | crates/zc-shared/src/workspace_hook_config.rs:218 | pub | command,args | 1/15 (WorkspaceHookDefinition (zc-shared)) | 0 | - | 4 |
| WorkspaceHookCommandConfig | crates/zc-shared/src/workspace_hook_config.rs:251 | pub | command | 1/15 (WorkspaceHookDefinition (zc-shared)) | 0 | - | 4 |
| ModelOptionSpecsConfigInput | crates/zc-provider/src/config/model_config.rs:418 | pub | token | 1/15 (ModelConfigObject (zc-provider)) | 0 | - | 8 |
| McpServerConfig | crates/zc-shared/src/mcp.rs:101 | pub | url,command,args,env,headers,auth,apikey,token,endpoint | 9/17 (AgentRuntimeMcpConfig (zc-core), CliMcpConfig (zc-shared), SaveCliMcpToUserDirectoryRequest (zc-shared)) | 0 | - | 19 |
| ToolCallInput | crates/zc-core/src/agent/message_history.rs:46 | pub | input | 1/18 (ModelInputMessage (zc-core)) | 0 | - | 26 |
| ZCodePermissionResponse | crates/zc-shared/src/zcode_protocol_legacy_types.rs:292 | pub | input | 5/19 (BotPendingPermissionOption (zc-shared), TaskOwnerCommandRequest (zc-shared), PermissionOption (zc-shared)) | 0 | - | 10 |
| ModelMessage | crates/zc-aisdk/src/prompt.rs:160 | pub |  | 10/21 (CompactCommand (polybius), DecideInput (polybius), ScreenEntry (polybius)) | 0 | - | 157 |
| ToolExecutionTelemetryDetail | crates/zc-contracts/src/tools/performance.rs:201 | pub | command | 1/22 (ToolExecutionTelemetry (zc-contracts)) | 0 | - | 6 |
| McpToolUiCsp | crates/zc-shared/src/mcp_apps/contract.rs:109 | pub | uri | 5/22 (McpAppResourceMeta (zc-shared), McpToolUiDescriptor (zc-shared), PluginSandboxRegisterRequestPayload (zc-shared)) | 1 | - | 10 |
| ImagePart | crates/zc-aisdk/src/prompt.rs:54 | pub |  | 1/23 (UserContentPart (zc-aisdk)) | 0 | - | 6 |
| MessageFilePart | crates/zc-aisdk/src/prompt.rs:68 | pub |  | 2/24 (UserContentPart (zc-aisdk), AssistantContentPart (zc-aisdk)) | 0 | - | 9 |
| ModelOptionSpecsConfig | crates/zc-provider/src/config/model_config.rs:429 | pub | token | 1/25 (ModelConfig (zc-provider)) | 0 | - | 12 |
| ToolCallPart | crates/zc-aisdk/src/types.rs:122 | pub | input | 2/26 (AssistantContentPart (zc-aisdk), AssistantPart (zc-aisdk)) | 0 | - | 9 |
| ReasoningPart | crates/zc-aisdk/src/types.rs:95 | pub |  | 2/26 (AssistantContentPart (zc-aisdk), AssistantPart (zc-aisdk)) | 0 | - | 10 |
| ToolResultPart | crates/zc-aisdk/src/types.rs:199 | pub |  | 4/28 (AssistantContentPart (zc-aisdk), ToolContentPart (zc-aisdk), AssistantPart (zc-aisdk)) | 0 | - | 13 |
| TextPart | crates/zc-aisdk/src/types.rs:84 | pub |  | 4/28 (UserContentPart (zc-aisdk), AssistantContentPart (zc-aisdk), UserPart (zc-aisdk)) | 0 | - | 22 |
| AndOr | crates/zc-libs/src/bash/types.rs:285 | pub | command | 1/29 (Node (zc-libs)) | 0 | - | 6 |
| Pipeline | crates/zc-libs/src/bash/types.rs:274 | pub | command | 1/29 (Node (zc-libs)) | 0 | - | 8 |
| ProviderApiConfig | crates/zc-provider/src/config/provider_config.rs:481 | pub | url,headers | 2/29 (ProviderConfigInput (zc-provider), ProviderConfig (zc-provider)) | 0 | - | 12 |
| Script | crates/zc-libs/src/bash/types.rs:588 | pub | command,token | 2/29 (WordPart (zc-libs), ArithmeticExpression (zc-libs)) | 0 | - | 18 |
| CompoundList | crates/zc-libs/src/bash/types.rs:345 | pub | command | 9/29 (If (zc-libs), For (zc-libs), While (zc-libs)) | 0 | - | 19 |
| Statement | crates/zc-libs/src/bash/types.rs:478 | pub | command | 3/29 (CompoundList (zc-libs), Node (zc-libs), Script (zc-libs)) | 0 | - | 21 |
| ToolResultOutput | crates/zc-aisdk/src/types.rs:141 | pub |  | 1/29 (ToolResultPart (zc-aisdk)) | 0 | - | 63 |
| Node | crates/zc-libs/src/bash/types.rs:488 | pub | command | 6/29 (Pipeline (zc-libs), AndOr (zc-libs), If (zc-libs)) | 0 | - | 179 |
| BotGroupSource | crates/zc-contracts/src/interfaces/session_port.rs:1164 | pub | authorization | 1/31 (TurnInputIntentMetadata (zc-contracts)) | 1 | - | 4 |
| ProviderAccessConfig | crates/zc-provider/src/config/provider_config.rs:329 | pub | apikey | 4/32 (AiSdkProviderConfig (zc-adapters), ProtectTransportProviderConfig (zc-adapters), ProviderConfigInput (zc-provider)) | 0 | - | 46 |
| ApiKeyAccessConfig | crates/zc-provider/src/config/provider_config.rs:167 | pub | apikey,url | 1/33 (ProviderAccessConfig (zc-provider)) | 0 | - | 15 |
| McpAppInstance | crates/zc-shared/src/mcp_apps/instance.rs:28 | pub | credential,token | 11/34 (PluginUiResourceSubscriberRef (zc-contracts), ZCodeAgentReadMcpResourceParams (zc-services), ZCodeAgentListMcpResourcesForUiParams (zc-services)) | 0 | - | 17 |
| TaskStopToolResultDisplayPayload | crates/zc-contracts/src/tools/tool_result_metadata.rs:331 | pub | command | 1/44 (ToolResultDisplayPayload (zc-contracts)) | 2 | - | 2 |
| CuaToolResultDisplayPayload | crates/zc-contracts/src/tools/tool_result_metadata.rs:476 | pub | input | 1/44 (ToolResultDisplayPayload (zc-contracts)) | 2 | - | 2 |
| CuaDisplayMedia | crates/zc-contracts/src/tools/tool_result_metadata.rs:462 | pub | uri | 1/45 (CuaToolResultDisplayPayload (zc-contracts)) | 2 | - | 2 |
| NodeReplCuaAppDisplay | crates/zc-contracts/src/tools/tool_result_metadata.rs:526 | pub | appkey | 1/45 (NodeReplImageToolResultDisplayPayload (zc-contracts)) | 2 | - | 2 |
| McpToolDisplayUiPayload | crates/zc-contracts/src/tools/tool_result_metadata.rs:698 | pub | uri | 1/45 (McpToolResultDisplayPayload (zc-contracts)) | 2 | - | 2 |
| InvalidUrlError | crates/zc-shared/src/web_remote_control.rs:671 | pub | input | 0/0 | 0 | Error needs Debug (on itself) | 5 |
| CredentialCipherError | crates/zc-adapters/src/auth/credential_cipher.rs:28 | pub | credential | 0/0 | 0 | Error needs Debug (on itself) | 13 |
| SharedCredentialsError | crates/zc-adapters/src/auth/shared_credentials.rs:44 | pub | credential | 0/0 | 0 | Error needs Debug (on itself) | 30 |
| HttpClientPortError | crates/zc-contracts/src/interfaces/http_client_port.rs:94 | pub | url | 0/0 | 0 | Error needs Debug (on itself) | 32 |
| ProviderBusinessError | crates/zc-adapters/src/model/model_execution.rs:273 | pub | headers | 0/0 | 0 | Error needs Debug (on itself) | 35 |
| UrlError | crates/zc-net/src/url.rs:60 | pub | input | 0/0 | 0 | Error needs Debug (on itself) | 36 |
| ZipError | crates/zc-libs/src/zip.rs:60 | pub | input,token | 0/0 | 0 | Error needs Debug (on itself) | 123 |
| NetError | crates/zc-net/src/error.rs:58 | pub | token,url,host | 1/1 (NetworkFetchError (zc-adapters)) | 1 | Error needs Debug (on itself) | 230 |
| BrowserUserTabInfo | crates/zc-contracts/src/interfaces/browser_control_port.rs:1142 | pub | url | 1/4 (BrowserCommandResult (zc-contracts)) | 0 | Error needs Debug (on BrowserCommandError) | 4 |
| BrowserResponseMeta | crates/zc-contracts/src/interfaces/browser_control_port.rs:1187 | pub | url | 1/4 (BrowserCommandResult (zc-contracts)) | 0 | Error needs Debug (on BrowserCommandError) | 6 |
| BrowserSnapshot | crates/zc-contracts/src/interfaces/browser_control_port.rs:1101 | pub | url | 1/4 (BrowserCommandResult (zc-contracts)) | 0 | Error needs Debug (on BrowserCommandError) | 7 |
| BrowserPageState | crates/zc-contracts/src/interfaces/browser_control_port.rs:1017 | pub | url | 1/4 (BrowserCommandResult (zc-contracts)) | 0 | Error needs Debug (on BrowserCommandError) | 8 |
| BrowserTabSummary | crates/zc-contracts/src/interfaces/browser_control_port.rs:1125 | pub | url | 1/4 (BrowserCommandResult (zc-contracts)) | 0 | Error needs Debug (on BrowserCommandError) | 15 |
| McpOAuthInteractiveRequiredError | crates/zc-adapters/src/mcp/oauth_errors.rs:51 | pub | url | 1/5 (McpOAuthError (zc-adapters)) | 0 | Error needs Debug (on McpOAuthError) | 3 |
| McpOAuthError | crates/zc-adapters/src/mcp/oauth_errors.rs:69 | pub | url | 5/5 (HttpTransportError (zc-adapters), McpOAuthInteractiveRequiredError (zc-adapters), McpOAuthTemporaryRefreshFailureError (zc-adapters)) | 0 | Error needs Debug (on itself) | 179 |
| ApiError | crates/zc-shared/src/api.rs:65 | pub | url,headers | 1/9 (SharedError (zc-shared)) | 2 | Error needs Debug (on itself) | 11 |
| ApiCallError | crates/zc-aisdk/src/error.rs:30 | pub | url,headers | 1/14 (AiError (zc-aisdk)) | 1 | Error needs Debug (on AiError) | 20 |
| AiError | crates/zc-aisdk/src/error.rs:145 | pub | input | 9/14 (CreateAiSdkModelError (zc-adapters), ApiCallError (zc-aisdk), RetryError (zc-aisdk)) | 1 | Error needs Debug (on itself) | 364 |

### t18: 47 types, 19 that nothing holds and no trait demands

| type | file:line | vis | words | held | hand | demanded by | lines naming |
|---|---|---|---|---|---|---|---|
| ResumeMenuKey | crates/polybius/src/chat.rs:1645 | pub | command | 0/0 | 0 | - | 3 |
| SummaryStreamFold | crates/polybius/src/chat_compact.rs:1510 | pub |  | 0/0 | 0 | - | 3 |
| SessionSelectionItem | crates/polybius/src/chat_store.rs:3439 | pub | command | 0/0 | 0 | - | 3 |
| ModelNetworkRequestTarget | crates/zc-tui/src/app_event_data.rs:20 | pub | url | 0/0 | 0 | - | 3 |
| BrowserTabInfo | crates/zc-core/src/browser_client/facade.rs:1247 | pub | url | 0/0 | 0 | - | 4 |
| TitleRequest | crates/polybius/src/chat_store.rs:3646 | pub | token | 0/0 | 0 | - | 5 |
| BrowserExecutableResolutionOptions | crates/zc-adapters/src/browser/executable.rs:120 | pub | env | 0/0 | 0 | - | 5 |
| PermissionRequestedArgs | crates/zc-core/src/tool/executor/events.rs:266 | pub | input | 0/0 | 0 | - | 5 |
| ComputerUseRuntimeExecuteInput | crates/zc-cua/src/index.rs:55 | pub | arguments | 0/0 | 0 | - | 5 |
| TuiWorkspacePathSuggestionRequest | crates/zc-tui/src/types.rs:105 | pub | token | 0/0 | 0 | - | 5 |
| TitleSeed | crates/polybius/src/chat_store.rs:3628 | pub | input | 0/0 | 1 | - | 7 |
| NodeReplCuaBrokerConnection | crates/zc-node-repl-host/src/cua_bridge.rs:46 | pub | token | 0/0 | 0 | - | 7 |
| ShikiDiffHighlightJob | crates/zc-tui/src/app_shiki_diff_view.rs:209 | pub | input | 0/0 | 0 | - | 8 |
| TuiClipboardImage | crates/zc-tui/src/types.rs:482 | pub | url | 0/0 | 0 | - | 9 |
| SubagentTranscript | crates/zc-tui/src/app_subagent_transcript.rs:29 | pub |  | 0/0 | 0 | - | 11 |
| QuestionPromptState | crates/zc-tui/src/app_model.rs:404 | pub | input | 0/0 | 1 | - | 17 |
| TuiThemeTokens | crates/zc-tui/src/theme/types.rs:15 | pub | header | 0/0 | 0 | - | 19 |
| ComposerPart | crates/zc-tui/src/app_view.rs:303 | pub | command | 0/0 | 0 | - | 24 |
| ChatOptions | crates/polybius/src/chat.rs:147 | pub | endpoint,token | 0/0 | 0 | - | 26 |
| SessionFacts | crates/polybius/src/chat_store.rs:637 | pub | env | 0/0 | 0 | - | 30 |
| ChildSpec | crates/zc-rt/src/child.rs:48 | pub | args,env | 0/0 | 0 | - | 48 |
| TypedOptions | crates/polybius/src/chat.rs:203 | pub | url,env | 1/1 (ChatOptions (polybius)) | 0 | - | 3 |
| WorkflowInput | crates/zc-contracts/src/tools/workflow.rs:113 | pub | args | 1/1 (WorkflowStartRequest (zc-contracts)) | 0 | - | 3 |
| SlashSuggestionRow | crates/zc-tui/src/app_components.rs:168 | pub | command | 1/1 (SlashSuggestionPanelView (zc-tui)) | 0 | - | 5 |
| NodeReplCuaAppIdentity | crates/zc-core/src/repl/node_repl_session.rs:47 | pub | appkey | 1/1 (NodeReplRunResult (zc-core)) | 0 | - | 7 |
| Cell | crates/zc-term/src/markdown_spans.rs:902 | pub |  | 1/1 (Table (zc-term)) | 0 | - | 9 |
| NetworkRequest | crates/zc-tui/src/app_model.rs:559 | pub | url | 1/1 (SidebarState (zc-tui)) | 0 | - | 28 |
| Endpoint | crates/polybius/src/chat_client.rs:38 | pub | url,apikey,headers,token | 1/1 (ChatOptions (polybius)) | 0 | - | 39 |
| DraftImageAttachment | crates/zc-tui/src/app_model.rs:644 | pub | url | 1/2 (DraftAttachment (zc-tui)) | 0 | - | 6 |
| ModifiedFilesSectionView | crates/zc-tui/src/app_sidebar_modified_files.rs:51 | pub | header | 1/2 (SidebarBlock (zc-tui)) | 0 | - | 6 |
| EndpointNetwork | crates/polybius/src/chat_client.rs:68 | pub | proxy | 1/2 (Endpoint (polybius)) | 0 | - | 7 |
| ActiveFileMention | crates/zc-tui/src/app_file_mentions.rs:39 | pub | token | 1/2 (FileMentionState (zc-tui)) | 0 | - | 7 |
| SidebarSectionView | crates/zc-tui/src/app_sidebar.rs:72 | pub | header | 1/2 (SidebarBlock (zc-tui)) | 0 | - | 12 |
| RestoredSummary | crates/polybius/src/chat_store.rs:851 | pub |  | 1/3 (RestoredCompaction (polybius)) | 0 | - | 3 |
| HighlightedPatch | crates/zc-tui/src/app_shiki_diff_view.rs:202 | priv | input | 1/3 (ShikiDiffView (zc-tui)) | 0 | - | 3 |
| BrowserApiManifestMember | crates/zc-core/src/browser_client/manifest.rs:190 | pub | command | 2/3 (BrowserApiManifestObject (zc-core), BrowserApiPolicy (zc-core)) | 0 | - | 14 |
| SelectionState | crates/zc-tui/src/app_model.rs:337 | pub | input | 2/3 (ResumeMenu (polybius), ComposerPart (zc-tui)) | 0 | - | 33 |
| ActiveSelectionPending | crates/zc-tui/src/app_model.rs:310 | pub | command | 1/4 (SelectionState (zc-tui)) | 0 | - | 6 |
| SessionTranscriptToolPart | crates/zc-bootstrap/src/session_transcript.rs:43 | pub | input | 1/4 (SessionTranscriptPart (zc-bootstrap)) | 0 | - | 7 |
| ActiveSelectionInput | crates/zc-tui/src/app_model.rs:322 | pub | input,command | 1/4 (SelectionState (zc-tui)) | 0 | - | 7 |
| SubagentsSectionView | crates/zc-tui/src/app_sidebar_subagents.rs:66 | pub | header | 2/4 (RuntimeSubagents (polybius), SidebarBlock (zc-tui)) | 0 | - | 9 |
| RestoredTool | crates/polybius/src/chat_store.rs:699 | pub | input | 1/7 (RestoredPart (polybius)) | 0 | - | 6 |
| TuiSelectionItem | crates/zc-tui/src/types.rs:702 | pub | command,input | 1/7 (TuiSelection (zc-tui)) | 0 | - | 18 |
| TuiRestoredToolPart | crates/zc-tui/src/types.rs:521 | pub | input | 1/9 (TuiRestoredTranscriptPart (zc-tui)) | 0 | - | 2 |
| TimelineMessage | crates/zc-tui/src/app_model.rs:105 | pub | command | 2/18 (CompactionEntry (polybius), Message (zc-tui)) | 0 | - | 17 |
| BrowserClientError | crates/zc-core/src/browser_client/result.rs:67 | pub | command | 0/0 | 0 | Error needs Debug (on itself) | 247 |
| BrowserCommandError | crates/zc-core/src/browser_client/result.rs:18 | pub | command | 1/1 (BrowserClientError (zc-core)) | 0 | Error needs Debug (on itself) | 15 |

### t23: 95 types, 41 that nothing holds and no trait demands

| type | file:line | vis | words | held | hand | demanded by | lines naming |
|---|---|---|---|---|---|---|---|
| TelemetryResourceContext | crates/zc-contracts/src/telemetry/index.rs:608 | pub | environment | 0/0 | 0 | - | 1 |
| RunWorkflowScriptInput | crates/zc-bootstrap/src/app/types.rs:712 | pub | args | 0/0 | 0 | - | 2 |
| TurnSteerQueuedLedgerPayload | crates/zc-core/src/runtime/methods/events.rs:479 | priv | input | 0/0 | 0 | - | 2 |
| ResolvedAsMetadata | crates/zc-adapters/src/mcp/oauth_refresh.rs:93 | pub | authorization,url | 0/0 | 0 | - | 3 |
| JsonResponse | crates/zc-aisdk/src/http.rs:235 | pub | headers | 0/0 | 0 | - | 3 |
| PromptCommandInvocation | crates/zc-bootstrap/src/builtin_prompt_command.rs:45 | pub(..) | args | 0/0 | 0 | - | 3 |
| ExtractedDisallowedTools | crates/zc-cli/src/arguments.rs:315 | pub | args | 0/0 | 0 | - | 3 |
| Frontmatter | crates/zc-adapters/src/commands/index.rs:61 | priv |  | 0/0 | 0 | - | 4 |
| PluginOptionsPatchResult | crates/zc-adapters/src/config/file_config_adapter.rs:72 | pub |  | 0/0 | 0 | - | 4 |
| PreparedChildSpawn | crates/zc-adapters/src/exec/execution_adapter_types.rs:70 | pub | command,env | 0/0 | 0 | - | 4 |
| BundledMcpRuntimeConfigInput | crates/zc-bootstrap/src/app/official_plugin_runtime.rs:67 | pub | env | 0/0 | 0 | - | 4 |
| CommandCenterSetTarget | crates/zc-cli/src/command_center/types.rs:262 | pub | token | 0/0 | 0 | - | 4 |
| BrowserAmbientContext | crates/zc-core/src/runtime/types.rs:984 | pub | url | 0/0 | 0 | - | 4 |
| RefreshAuthorizationOptions | crates/zc-adapters/src/mcp/oauth_refresh.rs:620 | pub | token | 0/0 | 0 | - | 5 |
| PluginAuthor | crates/zc-adapters/src/plugins/marketplace.rs:393 | pub | url | 0/0 | 0 | - | 5 |
| PermissionOptionSource | crates/zc-bootstrap/src/permission_options.rs:39 | pub | input | 0/0 | 0 | - | 5 |
| PreparedImageData | crates/zc-core/src/runtime/types.rs:1717 | pub | url | 0/0 | 0 | - | 5 |
| NodeContextSourceAdapter | crates/zc-adapters/src/context/index.rs:49 | pub | env | 0/0 | 0 | - | 6 |
| CreateTargetInput | crates/zc-contracts/src/interfaces/session_store_port.rs:3194 | pub | token | 0/0 | 0 | - | 6 |
| NodeContextSourceAdapterOptions | crates/zc-adapters/src/context/index.rs:42 | pub | env | 0/0 | 0 | - | 7 |
| RawRequestBodyCapture | crates/zc-adapters/src/model/model_option_map_fetch.rs:26 | pub |  | 0/0 | 0 | - | 7 |
| ConversationBeforeInputForkOptions | crates/zc-core/src/runtime/types.rs:1534 | pub | input | 0/0 | 0 | - | 7 |
| SetTargetOptions | crates/zc-bootstrap/src/app/session_facade.rs:172 | pub | token | 0/0 | 0 | - | 8 |
| ZCodeCustomCommandInspection | crates/zc-bootstrap/src/custom_commands.rs:55 | pub | command | 0/0 | 0 | - | 8 |
| ForkCommitBundle | crates/zc-contracts/src/interfaces/session_store_port.rs:668 | pub | input | 0/0 | 0 | - | 8 |
| SetTargetInput | crates/zc-contracts/src/interfaces/session_store_port.rs:3181 | pub | token | 0/0 | 0 | - | 8 |
| PermissionDecisionResult | crates/zc-core/src/runtime/types.rs:1633 | pub | input | 0/0 | 0 | - | 8 |
| CreateMcpAdapterOptions | crates/zc-adapters/src/mcp/index.rs:130 | pub | env | 0/0 | 0 | - | 9 |
| ScreenConfigInputs | crates/polybius/src/chat_config.rs:235 | pub | env | 0/0 | 0 | - | 11 |
| PluginDiscoverRequest | crates/zc-contracts/src/plugins/index.rs:544 | pub | env | 0/0 | 0 | - | 11 |
| WorkspaceServerQuestion | crates/polybius/src/chat_mcp.rs:203 | pub | env | 0/0 | 0 | - | 14 |
| PluginHostProcess | crates/zc-bootstrap/src/app/official_plugin_runtime.rs:35 | pub | argv | 0/0 | 0 | - | 14 |
| CommandCenterTarget | crates/zc-cli/src/command_center/types.rs:237 | pub | token | 0/0 | 0 | - | 14 |
| CommandCenterCustomCommandListOutcome | crates/zc-cli/src/command_center_custom.rs:17 | pub | command | 0/0 | 0 | - | 16 |
| SlashCommand | crates/zc-cli/src/command_center/slash_command_types.rs:68 | pub | args | 0/0 | 0 | - | 17 |
| StreamedToolExecutionResult | crates/zc-core/src/runtime/types.rs:1925 | pub | input | 0/0 | 0 | - | 19 |
| ScreenModel | crates/polybius/src/chat_config.rs:360 | pub | endpoint | 0/0 | 0 | - | 23 |
| ModelStatusContext | crates/zc-adapters/src/model/runner_status.rs:46 | pub | url | 0/0 | 0 | - | 31 |
| UpdateSessionInput | crates/zc-contracts/src/interfaces/session_store_port.rs:708 | pub | url | 0/0 | 0 | - | 32 |
| ToolPermissionAnswer | crates/polybius/src/chat_tools.rs:125 | pub | input | 0/0 | 0 | - | 33 |
| ResolvedTurnAttachment | crates/zc-core/src/runtime/types.rs:1700 | pub | url | 0/0 | 0 | - | 44 |
| PermissionBrokerRequest | crates/zc-contracts/src/interfaces/permission_port.rs:191 | pub | input | 0/0 | 1 | - | 47 |
| TurnStartedPayload | crates/zc-contracts/src/events/session_events.rs:967 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 2 |
| TurnInputReceivedPayload | crates/zc-contracts/src/events/session_events.rs:1039 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 2 |
| NetworkRequestStatusPayload | crates/zc-contracts/src/events/session_events.rs:1806 | pub | url | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 2 |
| PluginUiResourceUpdatedPayload | crates/zc-contracts/src/events/session_events.rs:2342 | pub | uri | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 2 |
| PluginUiAppToolCallRequestedPayload | crates/zc-contracts/src/events/session_events.rs:2369 | pub | arguments | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 2 |
| ScreenCommandLine | crates/polybius/src/chat_config.rs:222 | pub | env,url | 1/1 (ScreenConfigInputs (polybius)) | 0 | - | 4 |
| TurnSteerQueuedPayload | crates/zc-contracts/src/events/session_events.rs:1050 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 4 |
| ToolCallScheduledPayload | crates/zc-contracts/src/events/session_events.rs:2003 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 4 |
| PermissionRequestedPayload | crates/zc-contracts/src/events/session_events.rs:2291 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 4 |
| PermissionResolvedPayload | crates/zc-contracts/src/events/session_events.rs:2393 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 4 |
| PluginManifestDisplayMetadata | crates/zc-adapters/src/plugins/marketplace.rs:371 | pub | url | 1/1 (DescribeMarketplacePluginResult (zc-adapters)) | 0 | - | 6 |
| ModelSource | crates/zc-contracts/src/model/index.rs:1975 | pub | url | 1/1 (ModelTextResult (zc-contracts)) | 0 | - | 7 |
| ModelToolResult | crates/zc-contracts/src/model/index.rs:2004 | pub | input | 1/1 (ModelTextResult (zc-contracts)) | 0 | - | 9 |
| BashShellProvider | crates/zc-adapters/src/exec/bash_shell_provider.rs:58 | pub | env | 1/1 (EffectiveBashShellResolution (zc-adapters)) | 0 | - | 11 |
| BackgroundTaskPayloadBase | crates/zc-contracts/src/events/session_events.rs:2160 | pub | command | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 11 |
| StreamingToolLedgerPayload | crates/zc-contracts/src/events/stream_recovery_events.rs:103 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 12 |
| PluginManifest | crates/zc-contracts/src/plugins/index.rs:329 | pub | command | 1/1 (LoadedPlugin (zc-adapters)) | 0 | - | 19 |
| ModelStreamingPayload | crates/zc-contracts/src/events/session_events.rs:1680 | pub | input | 1/1 (SessionEventPayload (zc-contracts)) | 0 | - | 20 |
| AgentRuntimeConfig | crates/zc-core/src/runtime/types.rs:386 | pub | env | 1/1 (ResolvedAppRuntimeConfig (zc-bootstrap)) | 0 | - | 39 |
| ReasoningRule | crates/polybius/src/chat_config.rs:253 | pub | token | 1/2 (Endpoint (polybius)) | 1 | - | 6 |
| PluginConfig | crates/zc-contracts/src/plugins/index.rs:409 | pub |  | 2/2 (RuntimeConfig (zc-contracts), PluginDiscoverRequest (zc-contracts)) | 0 | - | 7 |
| StreamingToolLedgerProjectionInfo | crates/zc-contracts/src/events/stream_recovery_events.rs:316 | pub | input | 1/2 (SessionProjection (zc-contracts)) | 1 | - | 9 |
| WorkflowLaunchMeta | crates/zc-contracts/src/events/session_events.rs:865 | pub | args | 1/2 (TurnStartedPayload (zc-contracts)) | 0 | - | 13 |
| DynamicWorkflowRunProgressPayload | crates/zc-contracts/src/events/session_events.rs:2264 | pub |  | 2/2 (SessionEventPayload (zc-contracts), DynamicWorkflowRunProgressInput (zc-core)) | 0 | - | 20 |
| CreateSessionInput | crates/zc-contracts/src/interfaces/session_store_port.rs:472 | pub | url | 2/2 (ForkCommitBundle (zc-contracts), SharedContextImportCommitBundle (zc-contracts)) | 0 | - | 20 |
| SessionInfo | crates/zc-contracts/src/interfaces/session_store_port.rs:388 | pub | url | 1/2 (LoadedSession (polybius)) | 0 | - | 83 |
| PermissionBrokerResult | crates/zc-contracts/src/interfaces/permission_port.rs:238 | pub | input | 3/3 (PermissionResponderRaceOutcome (zc-core), PermissionResponderOutcome (zc-core), ApprovalAnswer (zc-tui)) | 1 | - | 62 |
| ToolCallPayload | crates/zc-contracts/src/events/session_events.rs:2675 | pub | input | 2/4 (AssistantMessagePayload (zc-contracts), ModelMessage (zc-contracts)) | 0 | - | 3 |
| PluginMetadata | crates/zc-contracts/src/plugins/index.rs:421 | pub | url | 4/5 (SetZCodePluginEnabledResult (zc-bootstrap), ParsedPluginAgentProfile (zc-bootstrap), CommandCenterPluginSetResult (zc-cli)) | 0 | - | 37 |
| SubtaskPart | crates/zc-contracts/src/interfaces/session_store_port.rs:1959 | pub | command | 1/6 (MessagePart (zc-contracts)) | 0 | - | 2 |
| PluginMarketplaceSourceConfig | crates/zc-contracts/src/plugins/index.rs:159 | pub | headers,url | 1/6 (PluginMarketplaceConfig (zc-contracts)) | 0 | - | 2 |
| MessageContextSnapshot | crates/zc-contracts/src/interfaces/session_store_port.rs:972 | pub | env | 1/7 (UserMessageInfo (zc-contracts)) | 0 | - | 5 |
| ContextUsageMetric | crates/zc-core/src/runtime/types.rs:2025 | pub | token | 6/7 (ContextUsageContributor (zc-core), ContextUsageSectionDetail (zc-core), ContextUsageCategory (zc-core)) | 0 | - | 27 |
| ToolStateRunning | crates/zc-contracts/src/interfaces/session_store_port.rs:2131 | pub | input | 1/8 (ToolState (zc-contracts)) | 0 | - | 2 |
| ToolStateCompleted | crates/zc-contracts/src/interfaces/session_store_port.rs:2158 | pub | input | 1/8 (ToolState (zc-contracts)) | 0 | - | 2 |
| ToolStateError | crates/zc-contracts/src/interfaces/session_store_port.rs:2185 | pub | input | 1/8 (ToolState (zc-contracts)) | 0 | - | 2 |
| ToolStatePending | crates/zc-contracts/src/interfaces/session_store_port.rs:2115 | pub | input | 1/8 (ToolState (zc-contracts)) | 0 | - | 4 |
| PluginStoreListing | crates/zc-contracts/src/plugins/index.rs:281 | pub | url | 4/9 (PluginMarketplaceEntry (zc-adapters), ZCodeAvailablePluginData (zc-bootstrap), ZCodeInstalledPluginData (zc-bootstrap)) | 0 | - | 13 |
| ModelNetworkStatusBase | crates/zc-contracts/src/model/index.rs:427 | pub | url,headers | 8/10 (ModelRequestBaseStatusEvent (zc-contracts), ModelRequestAdmittedStatusEvent (zc-contracts), ModelRequestCompletedStatusEvent (zc-contracts)) | 0 | - | 16 |
| FilePart | crates/zc-contracts/src/interfaces/session_store_port.rs:1534 | pub | url | 3/10 (ToolStateCompleted (zc-contracts), MessagePart (zc-contracts), PersistedToolResultMedia (zc-core)) | 0 | - | 18 |
| PluginUiSurfaceDefinition | crates/zc-contracts/src/plugins/index.rs:391 | pub | uri | 2/11 (PluginMetadata (zc-contracts), PluginReferenceCatalogEntry (zc-contracts)) | 0 | - | 9 |
| PluginHookDetail | crates/zc-contracts/src/plugins/index.rs:211 | pub | args,command | 4/13 (PluginComponents (zc-adapters), ZCodeAvailablePluginData (zc-bootstrap), ZCodeInstalledPluginData (zc-bootstrap)) | 0 | - | 15 |
| AttachmentStorageMetadata | crates/zc-contracts/src/interfaces/session_store_port.rs:1497 | pub | uri,url | 3/13 (FilePart (zc-contracts), UserMessageAttachment (zc-core), ResolvedTurnAttachment (zc-core)) | 0 | - | 38 |
| FilePartSource | crates/zc-contracts/src/interfaces/session_store_port.rs:1365 | pub | uri | 5/15 (FilePart (zc-contracts), UserMessageAttachment (zc-core), ResolvedPathReferenceAttachmentOptions (zc-core)) | 0 | - | 48 |
| SessionEvent | crates/zc-contracts/src/events/session_events.rs:192 | pub |  | 17/20 (NetEvent (polybius), SubagentTranscriptSnapshot (zc-bootstrap), FallbackPendingGuidesToQueueOptions (zc-core)) | 0 | - | 305 |
| ModelToolCall | crates/zc-contracts/src/model/index.rs:1155 | pub | input | 8/26 (ModelInputMessage (zc-contracts), ModelTextResult (zc-contracts), ModelStreamEvent (zc-contracts)) | 1 | - | 83 |
| ModelResourceLinkContentBlock | crates/zc-contracts/src/model/index.rs:1302 | pub | uri | 1/60 (ModelMessageContentBlock (zc-contracts)) | 2 | - | 4 |
| ModelVideoContentBlock | crates/zc-contracts/src/model/index.rs:1290 | pub | url | 1/60 (ModelMessageContentBlock (zc-contracts)) | 2 | - | 8 |
| ModelFileContentBlock | crates/zc-contracts/src/model/index.rs:1266 | pub | uri,url | 1/60 (ModelMessageContentBlock (zc-contracts)) | 2 | - | 9 |
| ModelImageContentBlock | crates/zc-contracts/src/model/index.rs:1250 | pub | url | 1/60 (ModelMessageContentBlock (zc-contracts)) | 2 | - | 13 |
| AttachmentRef | crates/zc-contracts/src/model/index.rs:1187 | pub | uri | 3/63 (ModelImageContentBlock (zc-contracts), ModelFileContentBlock (zc-contracts), ModelVideoContentBlock (zc-contracts)) | 2 | - | 19 |
| ModelReasoningContentBlock | crates/zc-contracts/src/model/index.rs:1222 | pub |  | 4/63 (ModelMessageContentBlock (zc-contracts), ModelTextResult (zc-contracts), RuntimeModelStreamSnapshot (zc-core)) | 2 | - | 35 |
| PluginErrorKind | crates/zc-adapters/src/plugins/source_errors.rs:19 | pub | url | 1/1 (PluginError (zc-adapters)) | 0 | Error needs Debug (on PluginError) | 29 |

### t26: 4 types, 3 that nothing holds and no trait demands

| type | file:line | vis | words | held | hand | demanded by | lines naming |
|---|---|---|---|---|---|---|---|
| ZCodeAgentMcpResourceSubscriptionForUiParams | crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs:430 | pub | uri | 0/0 | 0 | - | 1 |
| DataBaseDirTargetValidationOptions | crates/zc-services/src/paths.rs:227 | pub | env | 0/0 | 0 | - | 2 |
| ZCodeAgentReadMcpResourceParams | crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs:314 | pub | uri | 0/0 | 0 | - | 2 |
| BroadcastClaimLease | crates/zc-services/src/broadcast/broadcast.rs:39 | pub | token | 1/1 (BroadcastClaimAcquireResult (zc-services)) | 0 | - | 4 |

## 5. Types with a Debug written by hand (own code, can hold)

| type | impl at | lane | read | what the read saw |
|---|---|---|---|---|
| ScreenEndpoint | crates/polybius/src/chat_config.rs:287 | t23 | not read |  |
| TurnRecorder | crates/polybius/src/chat_store.rs:2361 | t18 | not read |  |
| EnsureCliDeviceMidOptions | crates/zc-adapters/src/device/cli_device_mid.rs:39 | no lane | not read |  |
| NodeExecutionAdapterOptions | crates/zc-adapters/src/exec/execution_adapter_types.rs:110 | t23 | not read |  |
| NetworkProxyFetchOptions | crates/zc-adapters/src/network/proxy_fetch.rs:77 | no lane | not read |  |
| FetchResponse | crates/zc-aisdk/src/fetch.rs:107 | no lane | not read |  |
| ToolDefinition | crates/zc-aisdk/src/tools.rs:79 | no lane | not read |  |
| ModelTextRequest | crates/zc-contracts/src/model/index.rs:1939 | t23 | not read |  |
| ModelInvocationContext | crates/zc-contracts/src/model/invocation_context.rs:100 | no lane | not read |  |
| ToolEntry | crates/zc-core/src/tool/types.rs:1011 | no lane | not read |  |
| ClientOptions | crates/zc-net/src/client.rs:116 | no lane | not read |  |
| ProxyEndpoint | crates/zc-net/src/proxy.rs:338 | no lane | not read |  |
| RunContext | crates/zc-shared-types/src/index.rs:111 | no lane | not read |  |

## 6. Not read and limits

- Display sites are found BY THE VARIABLE'S NAME only; a secret under another name, a value printed field by field or in a loop (crates/polybius/src/main.rs:103 prints response header values) is not listed.
- 227 candidate lines are not read (lanes/t24/CANDIDATES.tsv, verdict not-read). They are NOT clean.
- Not seen by the tool: types, fields and impls made by a macro_rules expansion; a Debug demanded by a generic bound at a call site; `{:?}` behind a macro of the port; a secret in a field whose name holds no word of the list (body, content, output, value, options, config, key).
- Name resolution is by `use`, path, file and crate, not by the compiler: a holder count with an ambiguous name counts every candidate (column ambiguous_nodes of SECRET-BREAKS.tsv).

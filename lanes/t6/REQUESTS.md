# Lane t6 requests (files lane t6 does not own)

## R-T6-1 (owner of `crates/zc-contracts/src/interfaces/permission_port.rs`): the optional methods of `PermissionBrokerPort`

`runtime/helpers/permission-broker.ts` tests a broker for two optional methods at run time
(`typeof broker.resolvePermission === "function"`, `typeof broker.listPendingRequests ===
"function"`). The Rust `PermissionBrokerPort` has only `request_permission` and no way to ask
for more, so `is_resolvable_permission_broker` / `is_inspectable_permission_broker` cannot be
written one to one. Please give it the optional-method form the other ports already use
(`ToolArtifactStorePort`, `SessionStorePort`):

- `pub enum PermissionBrokerOptionalMethod { ResolvePermission, ListPendingRequests }`
- `fn implements(&self, method: PermissionBrokerOptionalMethod) -> bool { false }`
- `fn resolve_permission(&self, request_id_or_tool_call_id: &str, result: &PermissionBrokerResult) -> bool`
  with a default body (unsupported: `false`)
- `fn list_pending_requests(&self) -> Vec<PermissionBrokerRequest>` with a default body (empty)

Then the two helpers are `broker.implements(..)`, and lane t4's `methods/config.rs` host trait
method `list_pending_requests() -> Option<Vec<_>>` can call the port directly.

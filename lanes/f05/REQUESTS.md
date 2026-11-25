# Requests from lane f05 (for lane f04 and the coordinator)

Nothing here blocks f05: every item has a workaround in `describe.rs` / `json_schema.rs`.

1. `ObjectDef` cannot tell `.passthrough()` from `.catchall(unknown())` (both are
   `catchall = Some(unknown)`). zod 3 emits `additionalProperties: true` for the first and `{}`
   for the second; the emitter always emits `{}` (the one real use is `catchall(z.unknown())` in
   `plan-mode.ts:65`, observed `{}`). A `passthrough: bool` on `ObjectDef`, set by
   `passthrough()` and cleared by `catchall`/`strict`/`strip`, would let f05 emit `true`.
   Pinned by the test `lib_passthrough_is_emitted_like_a_catchall_of_unknown`.
2. `.default(v)` returns `v` without validating it (zod 4); zod 3 validates it through the inner
   schema. Only visible for a default that fails its own schema, such as
   `z.number().int().default(1.5)`: zod 3 makes that field required in the JSON Schema, the port
   makes it optional. No action needed; listed so nobody is surprised.
3. A `preprocess` closure sees a missing value as `Value::Null` and returns a `Value`, so
   `preprocess(f, schema.default(..))` cannot fall through to the default the way the TypeScript
   closures do (they return `undefined` unchanged). f05 works around it in
   `describe::is_optional` (a preprocess is as optional as the schema it feeds). If f04 ever
   gives preprocess closures `Option<Value>` in and out, `accepts_undefined()` becomes exact and
   the workaround can go.
4. Same as f04's own request 1: `lib.rs` re-exports. f05 uses module paths
   (`zc_schema::json_schema::to_tool_json_schema`, `zc_schema::typed::parse_as`,
   `zc_schema::describe::shape`) and would like `to_json_schema`, `to_tool_json_schema`,
   `JsonSchemaOptions`, `from_value`, `parse_as` re-exported from the crate root too.

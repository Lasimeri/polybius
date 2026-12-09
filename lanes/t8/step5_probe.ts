// Lane t8, second brief step 1: the original's tool input validation issues, the minimal JSON
// Schema validator and the provider-visible model content of an input validation failure.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const I = await import(`${R}/core/src/tool/tool-input-validation-issues.ts`);
const J = await import(`${R}/core/src/tool/json-schema.ts`);
const M = await import(`${R}/core/src/tool/input-validation-model-content.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

// tool-input-validation-issues.ts
out("type_undefined", I.createInvalidTypeIssue(undefined, "string", ["a"]));
out("type_int_float", I.createInvalidTypeIssue(1.5, "integer", []));
out("type_int_string", I.createInvalidTypeIssue("x", "integer", [0]));
out("type_array_schema", I.createInvalidTypeIssue(null, ["string", "number"], []));
out("type_object_schema", I.createInvalidTypeIssue({}, { a: 1 }, []));
out("type_array_value", I.createInvalidTypeIssue([1], "object", ["k", 2]));
out("type_bool_unknown", I.createInvalidTypeIssue(true, "unknown", []));
out("value_many", I.createInvalidValueIssue([1, "a", null, true, [1, [2, null]], { x: 1 }], ["p"]));
out("value_one_float", I.createInvalidValueIssue([2.5], []));
out("keys_one", I.createUnrecognizedKeysIssue(["a"], []));
out("keys_two", I.createUnrecognizedKeysIssue(["a", "b"], ["x", 0]));
out("small_string_exact", I.createTooSmallIssue("string", 0, [], { exact: true, inclusive: false }));
out("small_array", I.createTooSmallIssue("array", 2, ["l"]));
out("small_number_exclusive", I.createTooSmallIssue("number", 1.5, [], { inclusive: false }));
out("big_number_exclusive", I.createTooBigIssue("number", 10, [], { inclusive: false }));
out("big_string_exact", I.createTooBigIssue("string", 5, [], { exact: true }));
out("big_array_fraction", I.createTooBigIssue("array", 0.5, [3]));
out("union", I.createInvalidUnionIssue([[I.createCustomIssue("m", [])], []], ["u"]));
out("custom", I.createCustomIssue("msg", [1]));
out("format_url", I.createInvalidFormatIssue("url", "Invalid URL", ["u"]));
out("format_regex", I.createInvalidFormatIssue("regex", "m", [], { origin: "string", pattern: "/a/" }));
out("format_no_pattern", I.createInvalidFormatIssue("regex", "m", [], { origin: "string", pattern: undefined }));

// json-schema.ts
const v = (label: string, value: unknown, schema: unknown) => out(label, J.validateJsonSchemaValue(value, schema));
v("no_schema", 1, undefined);
v("empty_schema", 1, {});
v("emoji_min_length", String.fromCodePoint(0x1f600), { type: "string", minLength: 3 });
v("emoji_max_length", String.fromCodePoint(0x1f600), { type: "string", maxLength: 1 });
v("const_object", { a: 1 }, { const: { a: 1 } });
v("const_number_ok", 2, { const: 2 });
v("integer_big", 1e20, { type: "integer" });
v("integer_or_null", 1.5, { type: ["integer", "null"] });
v("required_not_in_properties", {}, { type: "object", required: ["x", 3] });
v("missing_oneof", {}, { type: "object", properties: { m: { oneOf: [{ type: "string" }, { type: "number" }] } }, required: ["m"] });
v("missing_infer", {}, { type: "object", properties: { a: { properties: {} }, b: { items: {} }, c: {}, d: { required: [] }, e: 5 }, required: ["a", "b", "c", "d", "e"] });
v("key_order", { b: 1, "2": 1, a: 1, "1": 1 }, { type: "object", properties: {}, additionalProperties: false });
v("array_order", ["x"], { type: "array", items: { type: "number" }, minItems: 2 });
v("oneof_two", 1, { oneOf: [{ type: "number" }, { type: "integer" }] });
v("oneof_not_schemas", "a", { oneOf: [{ type: "string" }, 5], type: "number" });
v("number_fraction_bounds", 0.05, { type: "number", minimum: 0.1, maximum: 0.01 });
v("enum_numbers", 2, { enum: [1, 2] });
v("enum_mixed_fail", "2", { enum: [1, null, true, "x"] });
v("type_object_null", null, { type: "object" });
v("type_unknown_name", 1, { type: "bogus" });
v("present_undefined_required_set", { a: null }, { type: "object", properties: { a: { type: "string" } }, required: ["a"] });
v("const_negative_zero", -0, { const: 0 });
v("nested_path", { a: [{ b: [true] }] }, { type: "object", properties: { a: { type: "array", items: { type: "object", properties: { b: { type: "array", items: { type: "string" } } } } } } });

// input-validation-model-content.ts
const entry = (inputSchema: unknown, name: string) => ({ inputSchema, metadata: { name } });
const m = (label: string, schema: unknown, name: string, json: unknown[], runtime: unknown[] | undefined) =>
  out(label, M.createInitialInputValidationModelContent(entry(schema, name), json, runtime));
m("json_only", {}, "T", [I.createCustomIssue("c", ["a"])], undefined);
m("json_only_empty_runtime", {}, "T", [I.createCustomIssue("c", ["a"])], []);
m("runtime_url", {}, "T", [], [{ code: "invalid_string", validation: "url", path: ["u"], message: "Invalid url" }]);
m("runtime_url_other_message", {}, "T", [], [{ code: "invalid_string", validation: "url", path: ["u"], message: "bad" }]);
m("runtime_regex", { type: "object", properties: { p: { type: "string", pattern: "^a+$" } } }, "T", [],
  [{ code: "invalid_string", validation: "regex", path: ["p"], message: "Invalid" }]);
m("runtime_regex_no_pattern", {}, "T", [], [{ code: "invalid_string", validation: "regex", path: ["p"], message: "Invalid" }]);
m("runtime_other_string", {}, "T", [], [{ code: "invalid_string", validation: "email", path: ["p"], message: "Invalid" }]);
m("runtime_reorder", {}, "T", [], [
  { code: "too_big", type: "array", maximum: 1, inclusive: true, exact: false, path: ["l"], message: "x" },
  { code: "custom", path: ["l", 0], message: "bad item" },
  { code: "too_small", type: "string", minimum: 2, inclusive: false, exact: true, path: ["s"], message: "y" },
]);
m("runtime_union", {}, "T", [], [{
  code: "invalid_union",
  unionErrors: [{ issues: [{ code: "custom", path: ["a"], message: "m1" }, 5] }, { issues: [{ code: "custom", path: ["b"] }] }, 7],
  path: [],
  message: "Invalid input",
}]);
m("runtime_matches_json", {}, "T", [I.createInvalidValueIssue(["fast", "safe"], ["mode"])],
  [{ code: "invalid_enum_value", path: ["mode"], message: "Invalid enum" }]);
m("runtime_missing_enum", {}, "T", [I.createInvalidValueIssue(["fast"], ["mode"])],
  [{ code: "invalid_type", received: "undefined", path: ["mode"], message: "Required" }]);
m("runtime_unmatched_json_dropped", {}, "T", [I.createTooSmallIssue("string", 3, ["s"])],
  [{ code: "custom", path: ["x"], message: "refined" }]);
m("runtime_unreadable", {}, "T", [I.createTooSmallIssue("string", 3, ["s"])], [{ code: 5, path: ["s"] }]);
m("runtime_bad_path", {}, "T", [I.createTooSmallIssue("string", 3, ["s"])], [{ code: "custom", path: ["s", true] }]);
m("provider_only_default", { type: "object", properties: { d: { type: "string", default: "x" } } }, "T",
  [I.createInvalidTypeIssue(undefined, "string", ["d"]), I.createTooSmallIssue("number", 1, ["n"])],
  [{ code: "too_small", type: "number", minimum: 1, inclusive: true, path: ["n"], message: "small" }]);
m("provider_only_no_default", { type: "object", properties: { d: { type: "string" } } }, "T",
  [I.createInvalidTypeIssue(undefined, "string", ["d"]), I.createTooSmallIssue("number", 1, ["n"])],
  [{ code: "too_small", type: "number", minimum: 1, inclusive: true, path: ["n"], message: "small" }]);
m("duplicate_identity", {}, "T", [],
  [{ code: "custom", path: ["a"], message: "m" }, { code: "custom", path: ["a"], message: "m" }]);
m("wrong_type_regex", {}, "Tool", [{ expected: "string", code: "invalid_type", path: ["a", 0, "b"], message: "x received  received number_1 y" }], undefined);

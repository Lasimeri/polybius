// Lane o6 observation script: zod 3.25.76 (the copy that ZCodium's contracts package resolves) on
// every case pinned in crates/zc-schema/src/zod3.rs.
//
// usage: ./x js lanes/o6/zod3_probe.mjs [rust|table|shape]
//   rust  (default) prints the Rust test functions (rows of input and observed outcome)
//   table           prints one tab separated line per case (name, input, outcome)
//   shape           prints the raw JSON of a few error objects (ZodError inside unionErrors)
//
// Every case carries the zod 3 schema (js) and the zc_schema expression that ports it (rs). The
// outcome is "ok:" + JSON.stringify(data) or "err:" + JSON.stringify(error.issues), "undefined"
// standing for an undefined input or output. Non-ASCII characters are written as \uXXXX JSON
// escapes so the generated Rust source stays ASCII.

import { z } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/node_modules/zod/index.js";
import { readFileSync } from "node:fs";

const ZOD_PKG = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/node_modules/zod/package.json";
const version = JSON.parse(readFileSync(ZOD_PKG, "utf8")).version;
if (version !== "3.25.76") throw new Error(`expected zod 3.25.76, found ${version}`);

const U = Symbol("undefined");
// An input given as JSON text: zod sees JSON.parse(text) (keys in JS order), Rust sees the text
// as written (keys in text order), so these rows pin the JS key ordering of the port.
class J {
  constructor(text) {
    this.text = text;
    this.value = JSON.parse(text);
  }
}
const asciiJson = (text) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const show = (value) =>
  value instanceof J ? asciiJson(value.text) : value === U || value === undefined ? "undefined" : asciiJson(JSON.stringify(value));

function outcome(schema, input) {
  let result;
  try {
    result = schema.safeParse(input === U ? undefined : input instanceof J ? input.value : input);
  } catch (error) {
    return `throw:${error?.message ?? error}`;
  }
  if (result.success) return `ok:${show(result.data)}`;
  return `err:${asciiJson(JSON.stringify(result.error.issues))}`;
}

// The semantic coercions of contracts/src/tools/edit.ts, bash.ts, task-output.ts.
const TRUE_BOOLEAN_STRINGS = new Set(["true", "yes", "1"]);
const FALSE_BOOLEAN_STRINGS = new Set(["false", "no", "0"]);
function semanticBoolean() {
  return z.preprocess((value) => {
    if (typeof value === "boolean") return value;
    if (typeof value === "number") {
      if (value === 1) return true;
      if (value === 0) return false;
      return value;
    }
    if (typeof value !== "string") return value;
    const normalized = value.trim().toLowerCase();
    if (TRUE_BOOLEAN_STRINGS.has(normalized)) return true;
    if (FALSE_BOOLEAN_STRINGS.has(normalized)) return false;
    return value;
  }, z.boolean());
}
function semanticNumber(schema) {
  return z.preprocess((value) => {
    if (typeof value !== "string") return value;
    const trimmed = value.trim();
    if (trimmed.length === 0) return value;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) ? parsed : value;
  }, schema);
}

// Rust counterparts of the helpers above (emitted once into the test module).
const RUST_HELPERS = `
    fn semantic_boolean() -> Schema {
        preprocess(
            |value| match value {
                Value::Number(n) if n.as_f64() == Some(1.0) => json!(true),
                Value::Number(n) if n.as_f64() == Some(0.0) => json!(false),
                Value::String(text) => match text.trim().to_lowercase().as_str() {
                    "true" | "yes" | "1" => json!(true),
                    "false" | "no" | "0" => json!(false),
                    _ => value.clone(),
                },
                _ => value.clone(),
            },
            boolean(),
        )
    }

    fn semantic_number(schema: Schema) -> Schema {
        preprocess(
            |value| match value {
                Value::String(text) if !text.trim().is_empty() => text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .and_then(zc_json::number::canonical)
                    .map_or_else(|| value.clone(), Value::Number),
                _ => value.clone(),
            },
            schema,
        )
    }

    fn re(source: &str, flags: &str) -> JsRegex {
        JsRegex::new(source, flags).expect("test regex compiles")
    }

    fn tree() -> Schema {
        object([
            ("name", string()),
            ("children", lazy(tree).array().optional()),
        ])
    }
`;

function tree() {
  return z.object({ name: z.string(), children: z.lazy(() => tree()).array().optional() });
}

const groups = [];
let current = null;
function group(name) {
  current = { name, cases: [] };
  groups.push(current);
}
function c(rs, js, inputs) {
  current.cases.push({ rs, js, inputs });
}

group("strings");
c(`string()`, z.string(), ["a", 1, U, null, true, [], {}]);
c(`string().min(3)`, z.string().min(3), ["ab", "abc"]);
c(`string().max(2)`, z.string().max(2), ["abc", "ab"]);
c(`string().length(2)`, z.string().length(2), ["a", "abc", "ab"]);
c(`string().min(2).with_message("too short")`, z.string().min(2, "too short"), ["a"]);
c(`string().nonempty()`, z.string().nonempty(), ["", "x"]);
c(`string().max(1)`, z.string().max(1), ["\u{1F600}", "é"]);
c(`string().min(3).max(1)`, z.string().min(3).max(1), ["ab"]);
c(`string().trim().min(2)`, z.string().trim().min(2), ["  a  ", " ab "]);
c(`string().min(2).trim()`, z.string().min(2).trim(), ["  a  "]);
c(`string().trim().to_lower_case()`, z.string().trim().toLowerCase(), ["  AbC "]);
c(`string().to_upper_case()`, z.string().toUpperCase(), ["abc"]);
c(`string().regex(re("^[a-z]+$", ""))`, z.string().regex(/^[a-z]+$/), ["abc", "aB1"]);
c(`string().regex(re("^sess_", "")).with_message("Session id must use sess_")`, z.string().regex(/^sess_/, "Session id must use sess_"), ["x"]);
c(`string().min(5).regex(re("^[0-9]+$", ""))`, z.string().min(5).regex(/^[0-9]+$/), ["ab"]);
c(`string().url()`, z.string().url(), ["https://example.com/a?b", "not a url", " http://x.y "]);
c(`string().email()`, z.string().email(), ["a.b@example.com", "a..b@example.com", ".a@example.com", "a@b"]);
c(`string().uuid()`, z.string().uuid(), ["123e4567-e89b-12d3-a456-426614174000", "zz"]);
c(`string().datetime()`, z.string().datetime(), ["2020-01-01T00:00:00Z", "2020-01-01T00:00Z", "2020-01-01T00:00:00.123Z", "2020-01-01T00:00:00+02:00", "2020-01-01"]);
c(`string().datetime_offset()`, z.string().datetime({ offset: true }), ["2020-01-01T00:00:00+0200", "2020-01-01T00:00:00+02:00"]);
c(`string().iso_date()`, z.string().date(), ["2020-02-29", "2021-02-29"]);
c(`string().starts_with("ab")`, z.string().startsWith("ab"), ["abc", "xab"]);
c(`string().ends_with("yz")`, z.string().endsWith("yz"), ["xyz", "yzx"]);
c(`string().includes("needle")`, z.string().includes("needle"), ["a needle b", "hay"]);
c(`string().includes_from("ab", 2)`, z.string().includes("ab", { position: 2 }), ["abab", "abxx"]);
c(`string().with_error("must be text")`, z.string({ message: "must be text" }), [1, U]);
c(`string().min(2).with_error("must be text")`, z.string({ message: "must be text" }).min(2), ["a"]);
c(`string().cuid()`.replace("cuid()", "format(StringFormat::Cuid)"), z.string().cuid(), ["cjld2cjxh0000qzrmn831i7rn", "x"]);
c(`string().base64()`, z.string().base64(), ["aGVsbG8=", "aGVsbG8"]);

group("numbers");
c(`number()`, z.number(), [1, 1.5, "1", U, null]);
c(`number().int()`, z.number().int(), [2, 1.5, 1e300]);
c(`number().positive()`, z.number().positive(), [0, 1]);
c(`number().nonnegative()`, z.number().nonnegative(), [-1, 0]);
c(`number().negative()`, z.number().negative(), [0]);
c(`number().min(1).max(5)`, z.number().min(1).max(5), [0, 6, 3]);
c(`number().gt(1).lt(5)`, z.number().gt(1).lt(5), [1, 5, 2.5]);
c(`number().multiple_of(3)`, z.number().multipleOf(3), [7, 9]);
c(`number().multiple_of(0.1)`, z.number().multipleOf(0.1), [0.3, 0.35]);
c(`number().int().min(2)`, z.number().int().min(2), [1.5]);
c(`number().positive().with_message("goal token budget must be positive")`, z.number().positive("goal token budget must be positive"), [-3]);
c(`number().int().nonnegative().max(10).finite()`, z.number().int().nonnegative().max(10).finite(), [11.5, -2]);
c(`number().with_error("need a number")`, z.number({ message: "need a number" }), ["x", U]);

group("primitives");
c(`boolean()`, z.boolean(), [true, "true", U]);
c(`null()`, z.null(), [null, 0]);
c(`undefined()`, z.undefined(), [U, null]);
c(`any()`, z.any(), [U, { a: 1 }]);
c(`unknown()`, z.unknown(), [U, [1]]);
c(`never()`, z.never(), [1, U]);
c(`literal("a")`, z.literal("a"), ["a", "b", U, { a: 1 }]);
c(`literal(3)`, z.literal(3), [3, 4]);
c(`literal(true)`, z.literal(true), [false]);
c(`literal(Value::Null)`, z.literal(null), [null, 0]);
c(`enum_(&["a", "b"])`, z.enum(["a", "b"]), ["a", "c", 1, U]);
c(`coerce_date()`, z.coerce.date(), ["2020-01-01", "2020-01-01T10:00:00.000Z", "xx", null, 0, true, U]);
c(`custom(|v| v.is_string())`, z.custom((v) => typeof v === "string"), ["s", 1]);

group("arrays_and_tuples");
c(`array(number())`, z.array(number_()), [[1, 2], [1, "a", true], "x", U]);
c(`array(number()).min(3)`, z.array(number_()).min(3), [["a"], []]);
c(`array(string()).max(1)`, z.array(z.string()).max(1), [["a", "b"]]);
c(`array(string()).length(2)`, z.array(z.string()).length(2), [["a"], ["a", "b", "c"]]);
c(`array(string()).nonempty()`, z.array(z.string()).nonempty(), [[]]);
c(`array(string()).min(1).max(3)`, z.array(z.string()).min(1).max(3), [[], ["a", "b", "c", "d"]]);
c(`array(string()).min(2).with_message("two please")`, z.array(z.string()).min(2, "two please"), [["a"]]);
c(`array(object([("id", string())]))`, z.array(z.object({ id: z.string() })), [[{ id: "a" }, { id: 1 }, {}]]);
c(`tuple(vec![string(), number()])`, z.tuple([z.string(), number_()]), [["a", 1], ["a"], ["a", 1, 2], [1, "a"], "x"]);
c(`tuple_with_rest(vec![string()], number())`, z.tuple([z.string()]).rest(number_()), [["a", 1, 2], ["a", "b"]]);

group("objects");
c(`object([("a", string()), ("b", number())])`, z.object({ a: z.string(), b: number_() }), [{ a: "x", b: 1 }, {}, { a: 1, b: "x" }, { a: "x", b: 1, c: true }, null, []]);
c(`object([("a", string())]).strict()`, z.object({ a: z.string() }).strict(), [{ a: "x", b: 1 }, { b: 1, c: 2 }, { a: "x" }]);
c(`strict_object([("a", string())])`, z.strictObject({ a: z.string() }), [{ a: "x", z: 1, 1: 2 }]);
c(`object([("a", string())]).passthrough()`, z.object({ a: z.string() }).passthrough(), [{ z: 1, a: "x", 2: 3, b: [1] }]);
c(`object([("a", string())]).catchall(number())`, z.object({ a: z.string() }).catchall(number_()), [{ a: "x", b: 1, c: "y" }]);
c(`object([("a", string())]).catchall(unknown())`, z.object({ a: z.string() }).catchall(z.unknown()), [{ a: "x", b: { c: 1 } }]);
c(`object([("b", string()), ("10", string()), ("2", string())])`, z.object({ b: z.string(), 10: z.string(), 2: z.string() }), [{ b: "x", 10: "y", 2: "z" }, {}]);
c(`object([("a", object([("b", array(string()))]))])`, z.object({ a: z.object({ b: z.array(z.string()) }) }), [{ a: { b: ["x", 2] } }, { a: {} }, { a: { b: "x" } }]);
c(`object([("a", string().optional())])`, z.object({ a: z.string().optional() }), [{}, { a: "x" }, { a: null }]);
c(`object([("a", string().nullable())])`, z.object({ a: z.string().nullable() }), [{ a: null }, {}]);
c(`object([("a", string().nullish())])`, z.object({ a: z.string().nullish() }), [{}, { a: null }, { a: 1 }]);
c(`object([("a", number().default_(5))])`, z.object({ a: number_().default(5) }), [{}, { a: 2 }, { a: "x" }]);
c(`object([("a", number().int().default_(1.5))])`, z.object({ a: number_().int().default(1.5) }), [{}, { a: 2 }]);
c(`object([("a", string().trim().default_("  d  "))])`, z.object({ a: z.string().trim().default("  d  ") }), [{}]);
c(`object([("a", string().default_("d").optional())])`, z.object({ a: z.string().default("d").optional() }), [{}, { a: "x" }]);
c(`object([("a", unknown()), ("b", any())])`, z.object({ a: z.unknown(), b: z.any() }), [{}, { a: null, b: 1 }]);
c(`object([("a", string()), ("b", number())]).partial()`, z.object({ a: z.string(), b: number_() }).partial(), [{}, { a: 1 }]);
c(`object([("a", string().optional()), ("b", number())]).required()`, z.object({ a: z.string().optional(), b: number_() }).required(), [{}, { a: "x", b: 1 }]);
c(`object([("a", string())]).extend([("b", boolean())])`, z.object({ a: z.string() }).extend({ b: z.boolean() }), [{ a: "x" }, { a: "x", b: true }]);
c(`object([("a", string()), ("b", number())]).pick(&["b"])`, z.object({ a: z.string(), b: number_() }).pick({ b: true }), [{ a: 1, b: 2 }]);
c(`object([("a", string()), ("b", number())]).omit(&["b"])`, z.object({ a: z.string(), b: number_() }).omit({ b: true }), [{ a: "x", b: "y" }]);
c(`object([("a", string())]).merge(&object([("b", number())]).strict())`, z.object({ a: z.string() }).merge(z.object({ b: number_() }).strict()), [{ a: "x", b: 1, c: 2 }]);
c(`object([("k", string())]).keyof()`, z.object({ k: z.string() }).keyof(), ["k", "j"]);

group("refinements");
const refinedObject = z
  .object({ a: z.string().min(3), b: number_().optional() })
  .refine((v) => v.a === "zzz", { message: "a must be zzz", path: ["a"] })
  .refine((v) => v.b === undefined || v.b > 0, "b must be positive");
c(
  `object([("a", string().min(3)), ("b", number().optional())])
            .refine(
                |v| v["a"] == json!("zzz"),
                RefineParams::new().message("a must be zzz").path(vec!["a".into()]),
            )
            .refine(|v| v["b"].as_f64().is_none_or(|b| b > 0.0), "b must be positive")`,
  refinedObject,
  [{ a: "x", b: -1 }, { a: 1 }, { a: "zzz" }, { a: "abc", b: 1 }],
);
c(`string().refine(|v| v.as_str().is_some_and(|s| s.len() > 2), None)`, z.string().refine((v) => v.length > 2), ["ab", 5, "abc"]);
c(`string().min(5).refine(|_| false, "never")`, z.string().min(5).refine(() => false, "never"), ["ab"]);
c(
  `string().refine(|_| false, RefineParams::new().path(vec!["p".into()]))`,
  z.string().refine(() => false, { path: ["p"] }),
  ["x"],
);
c(
  `string().refine(|_| false, RefineParams::new().message("m").params(json!({"k": 1})))`,
  z.string().refine(() => false, { message: "m", params: { k: 1 } }),
  ["x"],
);
c(
  `string()
            .super_refine(|v, ctx| {
                if v.as_str().is_some_and(|s| s.contains(' ')) {
                    ctx.add_issue(IssueSpec::custom("no spaces"));
                    ctx.add_issue(IssueSpec::custom("second").path(vec!["inner".into()]));
                }
            })
            .refine(|v| v.as_str().is_some_and(|s| s.len() < 10), "too long")`,
  z
    .string()
    .superRefine((v, ctx) => {
      if (v.includes(" ")) {
        ctx.addIssue({ code: z.ZodIssueCode.custom, message: "no spaces" });
        ctx.addIssue({ code: z.ZodIssueCode.custom, message: "second", path: ["inner"] });
      }
    })
    .refine((v) => v.length < 10, "too long"),
  ["a b c d e f", "ok"],
);
c(
  `string()
            .super_refine(|_, ctx| ctx.add_issue(IssueSpec::custom("stop").fatal()))
            .refine(|_| false, "late")`,
  z
    .string()
    .superRefine((_, ctx) => {
      ctx.addIssue({ code: z.ZodIssueCode.custom, message: "stop", fatal: true });
    })
    .refine(() => false, "late"),
  ["x"],
);
c(
  `object([("a", string())]).super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::TooBig)
                        .with("maximum", 3)
                        .with("type", "array")
                        .with("inclusive", true)
                        .path(vec!["a".into()]),
                )
            })`,
  z.object({ a: z.string() }).superRefine((_, ctx) => {
    ctx.addIssue({ code: z.ZodIssueCode.too_big, maximum: 3, type: "array", inclusive: true, path: ["a"] });
  }),
  [{ a: "x" }, { a: 1 }],
);
c(
  `object([("a", array(string()).min(1))]).refine(|_| false, "obj")`,
  z.object({ a: z.array(z.string()).min(1) }).refine(() => false, "obj"),
  [{ a: [] }, { a: [1] }],
);

group("unions");
c(`union(vec![string(), number()])`, z.union([z.string(), number_()]), ["a", 1, true, U]);
c(`string().or(number().int())`, z.string().or(number_().int()), [1.5]);
c(`union(vec![literal("a"), literal("b")])`, z.union([z.literal("a"), z.literal("b")]), ["c"]);
c(
  `union(vec![object([("a", string().min(3))]), object([("b", number())])])`,
  z.union([z.object({ a: z.string().min(3) }), z.object({ b: number_() })]),
  [{ a: "x" }, { b: 1 }, {}],
);
c(`object([("u", union(vec![string(), number()]))])`, z.object({ u: z.union([z.string(), number_()]) }), [{ u: null }]);
const du = z.discriminatedUnion("k", [z.object({ k: z.literal("x"), v: number_() }), z.object({ k: z.literal("y"), w: z.string() }).strict()]);
c(
  `discriminated_union(
            "k",
            vec![
                object([("k", literal("x")), ("v", number())]),
                object([("k", literal("y")), ("w", string())]).strict(),
            ],
        )`,
  du,
  [{ k: "x", v: 1 }, { k: "z" }, {}, 1, { k: "y", w: 2 }, { k: "y", w: "s", extra: 1 }],
);
c(
  `discriminated_union(
            "type",
            vec![
                object([("type", enum_(&["a", "b"])), ("n", number())]),
                object([("type", literal(3))]),
            ],
        )`,
  z.discriminatedUnion("type", [z.object({ type: z.enum(["a", "b"]), n: number_() }), z.object({ type: z.literal(3) })]),
  [{ type: "b", n: 1 }, { type: 3 }, { type: "c" }],
);
c(`intersection(object([("a", string())]), object([("b", number())]))`, z.intersection(z.object({ a: z.string() }), z.object({ b: number_() })), [{ a: "x", b: 1, c: 1 }, { a: 1, b: 1 }]);
c(`intersection(string(), literal("a"))`, z.intersection(z.string(), z.literal("a")), ["a", "b"]);
c(
  `intersection(number().transform(|v| json!(v.as_f64().unwrap_or(0.0) + 1.0)), number())`,
  z.intersection(number_().transform((v) => v + 1), number_()),
  [1],
);

group("records");
c(`record(string(), number())`, z.record(z.string(), number_()), [{ b: 1, 2: 2, a: "x" }, [], {}, new J('{"b":1,"10":2,"2":3}')]);
c(`object([("a", string())]).passthrough()`, z.object({ a: z.string() }).passthrough(), [new J('{"z":1,"a":"x","7":2}')]);
c(`object([("a", string())]).strict()`, z.object({ a: z.string() }).strict(), [new J('{"z":1,"a":"x","7":2,"b":3}')]);
c(`record(string().trim(), number())`, z.record(z.string().trim(), number_()), [new J('{" k ":1}')]);
c(`array(string().optional())`, z.array(z.string().optional()), [["a"], [null]]);
c(`record(enum_(&["a", "b"]), string())`, z.record(z.enum(["a", "b"]), z.string()), [{ a: "x", c: "y" }, {}]);
c(`record(string().min(2), string())`, z.record(z.string().min(2), z.string()), [{ a: "x", bb: 1 }]);

group("wrappers_and_effects");
c(`string().optional()`, z.string().optional(), [U, 1]);
c(`string().nullable()`, z.string().nullable(), [null, U]);
c(`string().default_("d")`, z.string().default("d"), [U, "x", 1]);
c(`string().default_with(|| json!("made"))`, z.string().default(() => "made"), [U]);
c(`number().catch_(7)`, number_().catch(7), ["q", 3]);
c(`string().readonly()`, z.string().readonly(), ["a", 1]);
c(`string().describe("d").min(2)`, z.string().describe("d").min(2), ["a"]);
c(`string().transform(|v| json!(v.as_str().map_or(0, str::len)))`, z.string().transform((v) => v.length), ["abc", 1]);
c(
  `string().min(3).transform(|v| json!(v.as_str().map_or(0, str::len)))`,
  z.string().min(3).transform((v) => v.length),
  ["ab"],
);
c(
  `string().transform_with(|v, ctx| {
                if v.as_str() == Some("bad") {
                    ctx.add_issue(IssueSpec::custom("bad value"));
                }
                Some(v.clone())
            })`,
  z.string().transform((v, ctx) => {
    if (v === "bad") ctx.addIssue({ code: z.ZodIssueCode.custom, message: "bad value" });
    return v;
  }),
  ["bad", "good"],
);
c(
  `string()
            .transform(|v| json!(v.as_str().map_or(0, str::len)))
            .pipe(number().min(5))`,
  z.string().transform((v) => v.length).pipe(number_().min(5)),
  ["abc", "abcdef"],
);
c(`string().min(5).pipe(string().max(1))`, z.string().min(5).pipe(z.string().max(1)), ["abc"]);
c(`semantic_boolean()`, semanticBoolean(), [true, "yes", " FALSE ", 1, 2, "maybe", U]);
c(`object([("flag", semantic_boolean().optional())])`, z.object({ flag: semanticBoolean().optional() }), [{}, { flag: "no" }, { flag: "x" }]);
c(
  `object([("n", semantic_number(number().int().min(1).max(10).default_(5)))])`,
  z.object({ n: semanticNumber(number_().int().min(1).max(10).default(5)) }),
  [{}, { n: "7" }, { n: " 70 " }, { n: "abc" }],
);
c(`lazy(tree)`, tree(), [{ name: "a", children: [{ name: "b" }, { name: "c", children: [] }] }, { name: "a", children: [{ name: 1 }] }]);

function number_() {
  return z.number();
}

const mode = process.argv[2] ?? "rust";
if (mode === "shape") {
  const r = z.union([z.string(), z.number()]).safeParse(true);
  console.log(JSON.stringify(r.error));
  console.log(Object.keys(r.error.issues[0].unionErrors[0]));
  console.log(JSON.stringify(r.error.issues, null, 2));
  console.log(r.error.message === JSON.stringify(r.error.issues, null, 2));
} else if (mode === "table") {
  for (const g of groups) {
    for (const k of g.cases) {
      for (const input of k.inputs) console.log(`${g.name}\t${k.rs.split("\n")[0]}\t${show(input)}\t${outcome(k.js, input)}`);
    }
  }
} else {
  let total = 0;
  const out = [RUST_HELPERS];
  for (const g of groups) {
    out.push(`    #[test]\n    fn zod3_vectors_${g.name}() {`);
    for (const k of g.cases) {
      const rowsText = k.inputs
        .map((input) => {
          total += 1;
          return `                (r##"${show(input)}"##, r##"${outcome(k.js, input)}"##),`;
        })
        .join("\n");
      out.push(`        rows(\n            &${k.rs},\n            &[\n${rowsText}\n            ],\n        );`);
    }
    out.push("    }\n");
  }
  out.push(`    /// Number of observed rows above (printed by lanes/o6/zod3_probe.mjs).\n    const OBSERVED_ROWS: usize = ${total};`);
  console.log(out.join("\n"));
  console.error(`zod ${version}: ${groups.length} groups, ${groups.reduce((n, g) => n + g.cases.length, 0)} schemas, ${total} rows`);
}

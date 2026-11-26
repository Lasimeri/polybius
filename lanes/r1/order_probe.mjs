// Lane r1 observation script: output key order of object parsing and the key layout of every issue
// kind, in zod 3.25.76 (apps/zcode-cli/packages/contracts) and zod 4.6.5 (the workspace zod that
// packages/shared resolves), side by side.
//
// usage: ./x js lanes/r1/order_probe.mjs [rust|table]
//   rust  (default) prints the bodies of the Rust tests in crates/zc-schema/tests/order.rs
//   table           prints one tab separated line per row (group, schema, input, zod 3, zod 4)
//
// Every case carries the schema as a function of the zod namespace (`js`) and the zc_schema
// expression that ports it (`rs`). Inputs are JSON texts: zod sees JSON.parse(text) (keys in
// JavaScript order), Rust sees the text as written, so rows with integer-like keys pin the JS
// key ordering of the port. An outcome is "ok:" + JSON.stringify(data), "err:" +
// JSON.stringify(error.issues), "throw:" + message, or "-" when the case does not exist in that
// version. Issue cases are run in four contexts: alone, as an object field, in a union with
// boolean() and in a union with itself.

import { z as z3 } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/node_modules/zod/index.js";
import { z as z4 } from "/path/to/polybius-dev/ref/ZCodium-build/node_modules/zod/index.js";
import { readFileSync } from "node:fs";

const REF = "/path/to/polybius-dev/ref/ZCodium-build";
const v3 = JSON.parse(readFileSync(`${REF}/apps/zcode-cli/packages/contracts/node_modules/zod/package.json`, "utf8")).version;
const v4 = JSON.parse(readFileSync(`${REF}/node_modules/zod/package.json`, "utf8")).version;
if (v3 !== "3.25.76") throw new Error(`expected zod 3.25.76, found ${v3}`);
if (v4 !== "4.6.5") throw new Error(`expected zod 4.6.5, found ${v4}`);

const asciiJson = (text) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

function outcome(make, z, text) {
  let schema;
  try {
    schema = make(z, z === z3 ? 3 : 4);
  } catch (error) {
    return `throw:${error?.message ?? error}`;
  }
  if (schema === null) return "-";
  let result;
  try {
    result = schema.safeParse(text === "undefined" ? undefined : JSON.parse(text));
  } catch (error) {
    return `throw:${error?.message ?? error}`;
  }
  if (result.success) return `ok:${result.data === undefined ? "undefined" : asciiJson(JSON.stringify(result.data))}`;
  return `err:${asciiJson(JSON.stringify(result.error.issues))}`;
}

const groups = [];
let group;
const g = (name) => {
  group = { name, cases: [] };
  groups.push(group);
};
// c(rs, js, inputs): one schema and its inputs.
const c = (rs, js, inputs) => group.cases.push({ rs, js, inputs });
// i(rs, js, inputs): an issue case, run alone, as a field, in union with boolean, in union with itself.
const i = (rs, js, inputs) => {
  c(rs, js, inputs);
  c(`object([("k", ${rs})])`, (z, v) => wrap(js(z, v), (s) => z.object({ k: s })), inputs.map((t) => (t === "undefined" ? "{}" : `{"k":${t}}`)));
  c(`union(vec![${rs}, boolean()])`, (z, v) => wrap(js(z, v), (s) => z.union([s, z.boolean()])), inputs);
  // The union with itself only for inputs the union with boolean() did not already report as a
  // nested invalid_union in both versions (zod 4 passes the issues of the single non-aborted
  // option through unwrapped).
  const nests = (text) => text.startsWith('err:[{"code":"invalid_union"');
  const booleanUnion = (z, v) => wrap(js(z, v), (s) => z.union([s, z.boolean()]));
  const open = inputs.filter((t) => !(nests(outcome(booleanUnion, z3, t)) && nests(outcome(booleanUnion, z4, t))));
  if (open.length) c(`union(vec![${rs}, ${rs}])`, (z, v) => wrap(js(z, v), (s) => z.union([s, js(z, v)])), open);
};
const wrap = (s, f) => (s === null ? null : f(s));
const only4 = (f) => (z, v) => (v === 4 ? f(z) : null);

// ---------------------------------------------------------------- output key order
g("object_order");
c(`object([("b", string()), ("a", string())])`, (z) => z.object({ b: z.string(), a: z.string() }), [
  `{"a":"1","b":"2"}`,
  `{"a":"1","x":0,"b":"2"}`,
]);
c(`object([("b", string()), ("a", string())]).passthrough()`, (z) => z.object({ b: z.string(), a: z.string() }).passthrough(), [
  `{"z":1,"a":"1","y":2,"b":"2"}`,
  `{"z":1,"2":"x","a":"1","1":"y","b":"2"}`,
]);
c(`loose_object([("b", string()), ("a", string())])`, only4((z) => z.looseObject({ b: z.string(), a: z.string() })), [
  `{"z":1,"a":"1","y":2,"b":"2"}`,
]);
c(`object([("b", string()), ("a", string())]).catchall(number())`, (z) => z.object({ b: z.string(), a: z.string() }).catchall(z.number()), [
  `{"z":1,"a":"1","y":2,"b":"2"}`,
  `{"z":"no","a":"1","b":"2","y":"bad"}`,
]);
c(`object([("b", string()), ("a", string())]).strict()`, (z) => z.object({ b: z.string(), a: z.string() }).strict(), [
  `{"a":"1","b":"2"}`,
  `{"y":1,"a":"1","x":2,"b":"2"}`,
  `{"y":1,"2":0,"a":1,"1":2,"b":"2"}`,
]);
c(`strict_object([("b", string()), ("a", string())])`, (z) => z.strictObject({ b: z.string(), a: z.string() }), [`{"a":"1","b":"2","c":3}`]);
c(
  `object([("a", string().optional()), ("b", string()), ("c", string().optional())])`,
  (z) => z.object({ a: z.string().optional(), b: z.string(), c: z.string().optional() }),
  [`{"b":"x"}`, `{"c":"3","b":"2","a":"1"}`],
);
c(`object([("a", string().default_("d")), ("b", string())])`, (z) => z.object({ a: z.string().default("d"), b: z.string() }), [
  `{"b":"x"}`,
  `{"b":"x","a":"y"}`,
]);
c(
  `object([("x", number()), ("a", string().default_("d")), ("b", string().optional().default_("e")), ("c", string().default_("f").optional())])`,
  (z) => z.object({ x: z.number(), a: z.string().default("d"), b: z.string().optional().default("e"), c: z.string().default("f").optional() }),
  [`{"x":1}`, `{"c":"3","x":1}`],
);
c(
  `object([("o", object([("b", number()), ("a", number())]).default_(json!({"a": 1, "b": 2})))])`,
  (z) => z.object({ o: z.object({ b: z.number(), a: z.number() }).default({ a: 1, b: 2 }) }),
  [`{}`, `{"o":{"a":3,"b":4}}`],
);
c(
  `object([("o", object([("b", number()), ("a", number())]).prefault(json!({"a": 1, "b": 2})))])`,
  only4((z) => z.object({ o: z.object({ b: z.number(), a: z.number() }).prefault({ a: 1, b: 2 }) })),
  [`{}`],
);
c(
  `object([("b", string()), ("1", string()), ("a", string()), ("0", string())])`,
  (z) => z.object({ b: z.string(), 1: z.string(), a: z.string(), 0: z.string() }),
  [`{"a":"a","0":"z","b":"b","1":"o"}`],
);
c(
  `object([("outer", object([("b", number()), ("a", number())])), ("first", number())])`,
  (z) => z.object({ outer: z.object({ b: z.number(), a: z.number() }), first: z.number() }),
  [`{"first":1,"outer":{"a":1,"b":2}}`, `{"first":"x","outer":{"a":"1","b":"2"}}`],
);
c(`array(object([("b", number()), ("a", number())]))`, (z) => z.array(z.object({ b: z.number(), a: z.number() })), [`[{"a":1,"b":2},{"x":0,"a":3,"b":4}]`]);
c(`object([("b", number()), ("a", number())]).nullable().optional()`, (z) => z.object({ b: z.number(), a: z.number() }).nullable().optional(), [
  `{"a":1,"b":2}`,
]);
c(`lazy(|| object([("b", number()), ("a", number())]))`, (z) => z.lazy(() => z.object({ b: z.number(), a: z.number() })), [`{"a":1,"b":2}`]);
c(`object([("b", number()), ("a", number())]).readonly()`, (z) => z.object({ b: z.number(), a: z.number() }).readonly(), [`{"a":1,"b":2}`]);
c(`object([("b", number()), ("a", number())]).catch_(json!({"a": 0, "b": 0}))`, (z) => z.object({ b: z.number(), a: z.number() }).catch({ a: 0, b: 0 }), [
  `{"a":1,"b":2}`,
  `{"a":"x"}`,
]);

g("derived_order");
const abc = (z) => z.object({ a: z.number(), b: z.number(), c: z.number() });
const ABC = `object([("a", number()), ("b", number()), ("c", number())])`;
c(`${ABC}.pick(&["c", "a"])`, (z) => abc(z).pick({ c: true, a: true }), [`{"a":1,"b":2,"c":3}`]);
c(`${ABC}.omit(&["b"])`, (z) => abc(z).omit({ b: true }), [`{"c":3,"b":2,"a":1}`]);
c(`${ABC}.extend([("a", string()), ("d", number())])`, (z) => abc(z).extend({ a: z.string(), d: z.number() }), [`{"d":4,"c":3,"b":2,"a":"1"}`]);
c(`${ABC}.merge(&object([("d", number()), ("b", string())]))`, (z) => abc(z).merge(z.object({ d: z.number(), b: z.string() })), [
  `{"d":4,"c":3,"b":"2","a":1}`,
]);
c(`${ABC}.partial()`, (z) => abc(z).partial(), [`{"c":3,"a":1}`]);
c(`${ABC}.partial().required()`, (z) => abc(z).partial().required(), [`{"c":3,"b":2,"a":1}`]);

g("composite_order");
c(`record(string(), number())`, (z) => z.record(z.string(), z.number()), [`{"b":1,"a":2,"1":3,"0":4}`]);
c(`record(enum_(&["b", "a"]), number())`, (z) => z.record(z.enum(["b", "a"]), z.number()), [`{"a":1,"b":2}`]);
c(`partial_record(enum_(&["b", "a"]), number())`, only4((z) => z.partialRecord(z.enum(["b", "a"]), z.number())), [`{"a":1}`, `{"a":1,"b":2}`]);
c(
  `intersection(object([("b", number())]), object([("a", number())]))`,
  (z) => z.intersection(z.object({ b: z.number() }), z.object({ a: z.number() })),
  [`{"a":1,"b":2}`],
);
c(
  `intersection(object([("b", number())]).passthrough(), object([("a", number())]).passthrough())`,
  (z) => z.intersection(z.object({ b: z.number() }).passthrough(), z.object({ a: z.number() }).passthrough()),
  [`{"z":0,"a":1,"b":2}`],
);
c(
  `intersection(object([("b", number()), ("a", number())]), object([("c", number()), ("a", number())]))`,
  (z) => z.intersection(z.object({ b: z.number(), a: z.number() }), z.object({ c: z.number(), a: z.number() })),
  [`{"c":3,"a":1,"b":2}`],
);
c(
  `discriminated_union("t", vec![object([("t", literal("x")), ("b", number()), ("a", number())]), object([("t", literal("y")), ("c", number())])])`,
  (z) => z.discriminatedUnion("t", [z.object({ t: z.literal("x"), b: z.number(), a: z.number() }), z.object({ t: z.literal("y"), c: z.number() })]),
  [`{"a":1,"b":2,"t":"x"}`],
);
c(
  `union(vec![object([("b", number()), ("a", number())]), object([("c", number())])])`,
  (z) => z.union([z.object({ b: z.number(), a: z.number() }), z.object({ c: z.number() })]),
  [`{"a":1,"b":2}`, `{"c":1,"a":2}`],
);
c(`object([("b", number()), ("a", number())]).transform(|v| v.clone())`, (z) => z.object({ b: z.number(), a: z.number() }).transform((v) => v), [
  `{"a":1,"b":2}`,
]);
c(
  `object([("b", number()), ("a", number())]).transform(|v| { let mut m = v.as_object().cloned().unwrap_or_default(); m.insert("z".into(), json!(0)); Value::Object(m) })`,
  (z) => z.object({ b: z.number(), a: z.number() }).transform((v) => ({ ...v, z: 0 })),
  [`{"a":1,"b":2}`],
);
c(
  `object([("b", number()), ("a", number())]).passthrough().pipe(object([("a", number()), ("b", number())]).passthrough())`,
  (z) => z.object({ b: z.number(), a: z.number() }).passthrough().pipe(z.object({ a: z.number(), b: z.number() }).passthrough()),
  [`{"x":0,"a":1,"b":2}`],
);
c(`preprocess(|v| v.clone(), object([("b", number()), ("a", number())]))`, (z) => z.preprocess((v) => v, z.object({ b: z.number(), a: z.number() })), [
  `{"a":1,"b":2}`,
]);
c(`unknown()`, (z) => z.unknown(), [`{"b":1,"1":2,"a":{"y":0,"0":1}}`]);
c(`object([("u", unknown())])`, (z) => z.object({ u: z.unknown() }), [`{"u":{"b":1,"1":2}}`]);

// ---------------------------------------------------------------- issue layouts
g("issues_types");
i(`string()`, (z) => z.string(), [`1`, `undefined`]);
i(`number()`, (z) => z.number(), [`"x"`]);
i(`boolean()`, (z) => z.boolean(), [`null`]);
i(`null()`, (z) => z.null(), [`0`]);
i(`undefined()`, (z) => z.undefined(), [`1`]);
i(`never()`, (z) => z.never(), [`1`]);
i(`date()`, (z) => z.date(), [`"2024-01-01"`]);
i(`array(number())`, (z) => z.array(z.number()), [`{}`, `[1,"x"]`]);
i(`object([("a", string())])`, (z) => z.object({ a: z.string() }), [`[]`, `{}`]);
i(`literal("x")`, (z) => z.literal("x"), [`"y"`]);
i(`literal(1)`, (z) => z.literal(1), [`2`]);
i(`enum_(&["a", "b"])`, (z) => z.enum(["a", "b"]), [`"c"`, `1`]);
i(`string().optional().nonoptional()`, only4((z) => z.string().optional().nonoptional()), [`undefined`]);

g("issues_sizes");
// 2^53 + 2 is exact in a double, so serde_json and JSON.parse read the same number.
i(`number().int()`, (z) => z.number().int(), [`1.5`, `9007199254740994`]);
i(`string().min(2)`, (z) => z.string().min(2), [`"a"`]);
i(`string().max(1)`, (z) => z.string().max(1), [`"ab"`]);
i(`string().length(2)`, (z) => z.string().length(2), [`"a"`]);
i(`array(number()).min(1)`, (z) => z.array(z.number()).min(1), [`[]`]);
i(`array(number()).max(1)`, (z) => z.array(z.number()).max(1), [`[1,2]`]);
i(`array(number()).length(1)`, (z) => z.array(z.number()).length(1), [`[1,2]`]);
i(`number().gt(5)`, (z) => z.number().gt(5), [`5`]);
i(`number().lte(1)`, (z) => z.number().lte(1), [`2`]);
i(`number().positive()`, (z) => z.number().positive(), [`0`]);
i(`number().multiple_of(3)`, (z) => z.number().multipleOf(3), [`4`]);
i(`tuple(vec![string(), number()])`, (z) => z.tuple([z.string(), z.number()]), [`["a"]`, `["a",1,2]`]);

g("issues_formats");
i(`string().email()`, (z) => z.string().email(), [`"x"`]);
i(`string().url()`, (z) => z.string().url(), [`"x"`]);
i(`string().uuid()`, (z) => z.string().uuid(), [`"x"`]);
i(`string().datetime()`, (z) => z.string().datetime(), [`"x"`]);
i(`string().regex(re("^a+$"))`, (z) => z.string().regex(/^a+$/), [`"b"`]);
i(`string().starts_with("a")`, (z) => z.string().startsWith("a"), [`"b"`]);
i(`string().ends_with("a")`, (z) => z.string().endsWith("a"), [`"b"`]);
i(`string().includes("a")`, (z) => z.string().includes("a"), [`"b"`]);
i(`string().lowercase()`, only4((z) => z.string().lowercase()), [`"A"`]);

g("issues_composites");
i(`strict_object([("a", string())])`, (z) => z.strictObject({ a: z.string() }), [`{"a":"x","c":1,"b":2}`, `{"a":1,"b":2}`]);
i(`record(string().min(2), number())`, (z) => z.record(z.string().min(2), z.number()), [`{"a":1,"bb":"x"}`]);
i(`union(vec![string(), number()])`, (z) => z.union([z.string(), z.number()]), [`true`]);
i(
  `discriminated_union("t", vec![object([("t", literal("x"))]), object([("t", literal("y")), ("n", number())])])`,
  (z) => z.discriminatedUnion("t", [z.object({ t: z.literal("x") }), z.object({ t: z.literal("y"), n: z.number() })]),
  [`{"t":"z"}`, `{}`, `{"t":"y"}`, `1`],
);
i(`intersection(number(), string())`, (z) => z.intersection(z.number(), z.string()), [`1`]);

g("issues_custom");
i(`string().refine(|_| false, "msg")`, (z) => z.string().refine(() => false, "msg"), [`"x"`]);
i(`string().refine(|_| false, None)`, (z) => z.string().refine(() => false), [`"x"`]);
i(
  `string().refine(|_| false, RefineParams::new().message("m").path(vec!["p".into()]).params(json!({"k": 1})))`,
  (z) => z.string().refine(() => false, { message: "m", path: ["p"], params: { k: 1 } }),
  [`"x"`],
);
i(
  `string().super_refine(|_, ctx| ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()])))`,
  (z) => z.string().superRefine((_, ctx) => ctx.addIssue({ code: "custom", message: "m", path: ["p"] })),
  [`"x"`],
);
i(
  `string().super_refine(|_, ctx| ctx.add_issue(IssueSpec::new(IssueCode::Custom).path(vec!["p".into()]).message("m")))`,
  (z) => z.string().superRefine((_, ctx) => ctx.addIssue({ code: "custom", path: ["p"], message: "m" })),
  [`"x"`],
);
i(`string().super_refine(|_, ctx| ctx.add_message("m"))`, only4((z) => z.string().superRefine((_, ctx) => ctx.addIssue("m"))), [`"x"`]);
i(
  `object([("d", unknown())]).super_refine(|v, ctx| if let Some(e) = string().safe_parse(&v["d"]).error { for issue in e.issues { let mut path = vec![PathSegment::from("d")]; path.extend(issue.path.iter().cloned()); ctx.add_issue(IssueSpec::from_issue(&issue).path(path)); } })`,
  only4((z) =>
    z.object({ d: z.unknown() }).superRefine((v, ctx) => {
      const r = z.string().safeParse(v.d);
      if (!r.success) for (const issue of r.error.issues) ctx.addIssue({ ...issue, path: ["d", ...issue.path] });
    }),
  ),
  [`{"d":1}`],
);

const mode = process.argv[2] ?? "rust";
let total = 0;
if (mode === "dump" || mode === "observed") {
  // dump: a Rust test body that prints the port's outcomes as "case<TAB>input<TAB>z3<TAB>z4";
  // observed: the same lines from the real libraries (diff the two to find every difference).
  let n = 0;
  const out = [];
  for (const gr of groups)
    for (const k of gr.cases) {
      n += 1;
      if (mode === "dump") out.push(`dump(out, ${n}, &${k.rs}, &[${k.inputs.map((t) => `r##"${asciiJson(t)}"##`).join(", ")}]);`);
      else
        for (const input of k.inputs) {
          total += 1;
          out.push(`${n}\t${asciiJson(input)}\t${outcome(k.js, z3, input)}\t${outcome(k.js, z4, input)}`);
        }
    }
  console.log(out.join("\n"));
  if (mode === "observed") {
    // FNV-1a 64 over the UTF-8 bytes of every line followed by "\n" (the Rust digest test).
    let h = 0xcbf29ce484222325n;
    for (const byte of new TextEncoder().encode(out.map((line) => `${line}\n`).join(""))) {
      h ^= BigInt(byte);
      h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
    }
    console.error(`digest 0x${h.toString(16).padStart(16, "0")} over ${total} rows`);
  }
} else if (mode === "table") {
  for (const gr of groups)
    for (const k of gr.cases)
      for (const input of k.inputs) {
        total += 1;
        console.log(`${gr.name}\t${k.rs}\t${asciiJson(input)}\t${outcome(k.js, z3, input)}\t${outcome(k.js, z4, input)}`);
      }
} else {
  const out = [];
  for (const gr of groups) {
    out.push(`#[test]\nfn ${gr.name}() {`);
    for (const k of gr.cases) {
      // "=" in the zod 3 column: zod 3 printed exactly the zod 4 text.
      const rows = k.inputs.map((input) => {
        total += 1;
        const o4 = outcome(k.js, z4, input);
        const o3 = outcome(k.js, z3, input);
        return `(r##"${asciiJson(input)}"##, r##"${o3 === o4 ? "=" : o3}"##, r##"${o4}"##),`;
      });
      out.push(`rows(&${k.rs}, &[\n${rows.join("\n")}\n]);`);
    }
    out.push("}\n");
  }
  out.push(`/// Number of observed rows above (printed by lanes/r1/order_probe.mjs).\nconst OBSERVED_ROWS: usize = ${total};`);
  console.log(out.join("\n"));
}
console.error(`zod ${v3} and ${v4}: ${groups.length} groups, ${total} rows`);

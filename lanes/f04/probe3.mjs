// Differential vectors for f04 (zod 4.6.5): prints Rust test rows `(r#"input"#, r#"expected"#),`
// where expected is "ok:<json>" or "err:<issues json>", the format of the `outcome` test helper.
import { z } from "zod";

const row = (schema, input) => {
  const r = schema.safeParse(input);
  const out = r.success ? `ok:${JSON.stringify(r.data)}` : `err:${JSON.stringify(r.error.issues)}`;
  console.log(`            (r#"${JSON.stringify(input)}"#, r#"${out}"#),`);
};
const group = (name, schema, inputs) => {
  console.log(`        // ${name}`);
  for (const input of inputs) row(schema, input);
};

group("g1 string min max both fail", z.string().min(3).max(2), ["abc", "", "ab"]);
group("g2 obj refine after child continue issue", z.object({ a: z.string().min(3) }).refine((v) => v.a === "zzz", "obj"), [{ a: "x" }, { a: 1 }, { a: "zzz" }]);
group("g3 optional refine", z.string().optional().refine((v) => v === undefined || v.length > 1, "r"), ["a", "ab"]);
group("g4 strict then transform carries keys", z.strictObject({ a: z.string() }).transform((v) => v.a.length), [{ a: "xy", b: 1 }, { a: "xy" }]);
group("g5 int then gt", z.number().int().gt(10), [1.5, 5, 11]);
group("g6 gt then int", z.number().gt(10).int(), [1.5, 5, 11]);
group("g7 union defaulted field", z.object({ a: z.union([z.string().default("x"), z.number()]) }), [{}, { a: 1 }, { a: true }]);
group("g8 array min with bad elements", z.array(z.number()).min(3), [["a"], [1, 2, 3], []]);
group("g9 array of strict objects", z.array(z.strictObject({ id: z.string() })).nonempty(), [[], [{ id: "a", x: 1 }], [{ id: 1 }]]);
group("g10 nullable object default", z.object({ a: z.object({ b: z.string().default("d") }).default({ b: "q" }) }), [{}, { a: {} }, { a: { b: "z" } }, { a: null }]);
group("g11 catch in union", z.object({ a: z.union([z.number().catch(0), z.string()]) }), [{ a: "x" }, { a: null }]);
group("g12 optional transform field", z.object({ a: z.string().transform((v) => v.toUpperCase()).optional() }), [{}, { a: "x" }, { a: 1 }]);
group("g13 nullish default", z.object({ a: z.string().nullish().default("d") }), [{}, { a: null }, { a: "x" }]);
group("g14 record of arrays", z.record(z.string(), z.array(z.number())), [{ a: [1], b: ["x"] }, { a: 1 }]);
group("g15 enum in object", z.object({ kind: z.enum(["a", "b"]), n: z.number().optional() }), [{ kind: "c" }, { kind: "a", n: "q" }, {}]);
group("g16 literal union", z.union([z.literal("a"), z.literal("b"), z.literal(3)]), ["a", "c", 3, 4]);
group("g17 discriminated nested", z.object({ u: z.discriminatedUnion("k", [z.object({ k: z.literal("x"), v: z.number() }), z.object({ k: z.literal("y"), w: z.string() })]) }), [{ u: { k: "x", v: 1 } }, { u: { k: "z" } }, { u: { k: "y", w: 2 } }, { u: 1 }]);
group("g18 partial and required", z.object({ a: z.string(), b: z.number() }).partial().required(), [{}, { a: "x", b: 1 }]);
group("g19 pick strict extend", z.object({ a: z.string(), b: z.number() }).strict().pick({ a: true }).extend({ c: z.boolean() }), [{ a: "x", c: true }, { a: "x", c: true, b: 1 }]);
group("g20 string uuid with min", z.string().uuid().min(40), ["123e4567-e89b-42d3-a456-426614174000", "zz"]);
group("g21 object refine path", z.object({ a: z.number(), b: z.number() }).refine((v) => v.a < v.b, { message: "a<b", path: ["b"] }), [{ a: 2, b: 1 }, { a: 1, b: 2 }]);
group("g22 superRefine fatal", z.string().superRefine((v, ctx) => { ctx.addIssue({ code: "custom", message: "first", fatal: true }); ctx.addIssue({ code: "custom", message: "second" }); }).refine(() => false, "late"), ["x"]);
group("g23 refine abort", z.string().refine(() => false, { message: "one", abort: true }).refine(() => false, "two"), ["x"]);
group("g24 unrecognized multiple + missing", z.strictObject({ a: z.string(), b: z.number() }), [{ c: 1, d: 2 }]);
group("g25 readonly optional array", z.object({ a: z.array(z.string()).readonly().optional() }), [{ a: ["x"] }, {}]);
group("g26 nested array path", z.object({ rows: z.array(z.object({ cells: z.array(z.number()) })) }), [{ rows: [{ cells: [1, "a"] }, { cells: 2 }] }]);
group("g27 number bounds both", z.number().min(1).max(5), [0, 6, 3]);
group("g28 string startsWith + endsWith", z.string().startsWith("a").endsWith("z"), ["bb", "az", "a"]);
group("g29 coerce date", z.coerce.date(), ["2020-01-01", "xx", 0, "2020-01-01T10:00:00.000Z", true, null]);
group("g30 any default", z.object({ a: z.any().default(5), b: z.unknown() }), [{}, { a: null, b: 2 }]);
group("g31 intersection records", z.intersection(z.record(z.string(), z.number()), z.object({ a: z.number() })), [{ a: 1, b: 2 }, { a: 1, b: "x" }]);
group("g32 tuple optional", z.tuple([z.string(), z.number().optional()]), [["a"], ["a", 1], [], ["a", 1, 2], ["a", "x"]]);
group("g33 nonoptional field", z.object({ a: z.string().optional().nonoptional() }), [{}, { a: "x" }]);
group("g34 prefault", z.object({ a: z.string().min(3).prefault("xy") }), [{}, { a: "abc" }]);
group("g35 enum record numeric keys", z.record(z.string(), z.string()), [{ 2: "b", 1: "a", z: "c" }]);
group("g36 union of arrays", z.union([z.array(z.string()), z.array(z.number())]), [[1, 2], ["a"], [true], "x"]);
group("g38 object strip nested unknown", z.object({ a: z.object({ b: z.string() }) }), [{ a: { b: "x", c: 1 }, d: 2 }]);
group("g39 describe default", z.string().describe("d").default("x"), [1, "y"]);
group("g40 bool and null literal", z.object({ a: z.literal(true), b: z.literal(null), c: z.literal(0) }), [{ a: false, b: 1, c: 1 }, { a: true, b: null, c: 0 }]);

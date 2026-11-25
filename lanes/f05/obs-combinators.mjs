// Lane f05 observation script: a battery of zod 3.25.76 schemas run through the two JSON Schema
// paths ZCodium really has:
//   default: zodToJsonSchema(schema)  (zod-to-json-schema 3.25.2 defaults; used directly by
//            deferred-tool-call.ts and tool-search.ts)
//   tool:    toToolJsonSchema(schema) (contracts/src/tools/json-schema.ts: $refStrategy "none",
//            effectStrategy "input", target "jsonSchema7", then normalizeToolJsonSchema and
//            $schema = draft 2020-12)
// Each output line is `name<TAB>path<TAB>json`. Rust twins of the probes live in
// crates/zc-schema/tests/zod_golden.rs.
//
// usage: ./x js lanes/f05/obs-combinators.mjs [name-filter]

const REF = "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules";
const CONTRACTS = "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/apps/zcode-cli/packages/contracts/src/tools";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

Bun.plugin({
  name: "zcodium-zod3",
  setup(build) {
    build.onLoad({ filter: /packages\/contracts\/src\/.*\.ts$/ }, async (args) => {
      const text = await Bun.file(args.path).text();
      return { contents: text.replaceAll('from "zod"', `from "${ZOD3}"`), loader: "ts" };
    });
  },
});

const { z } = await import(ZOD3);
const { zodToJsonSchema } = await import("zod-to-json-schema");
const { toToolJsonSchema } = await import(`${CONTRACTS}/json-schema.ts`);

const shared = z.string().min(1);
const probes = {
  str_checks: z
    .object({
      a: z.string().min(1).max(5),
      b: z.string().length(3),
      c: z.string().email(),
      d: z.string().url(),
      e: z.string().uuid(),
      f: z.string().regex(/^a+$/),
      g: z.string().startsWith("ab"),
      h: z.string().endsWith("x.y"),
      i: z.string().includes("a-b"),
      j: z.string().datetime(),
      k: z.string().trim().toLowerCase(),
      l: z.string().min(2).min(4).max(9).max(7),
    })
    .strict(),
  str_two_patterns: z
    .object({
      a: z.string().regex(/a/).regex(/b/).regex(/c/),
      b: z.string().email().url(),
      c: z.string().regex(/^x/i),
    })
    .strict(),
  num_checks: z
    .object({
      a: z.number().int(),
      b: z.number().gt(1).lt(5),
      c: z.number().gte(1).lte(5),
      d: z.number().multipleOf(3),
      e: z.number().positive(),
      f: z.number().negative(),
      g: z.number().nonnegative(),
      h: z.number().finite(),
      i: z.number().int().min(1).max(10),
      j: z.number().min(1).min(3).max(9).max(8),
    })
    .strict(),
  prim_unions: z
    .object({
      a: z.union([z.string(), z.number()]),
      b: z.union([z.string(), z.null()]),
      c: z.union([z.literal("a"), z.literal("b")]),
      d: z.union([z.literal("a"), z.literal(1)]),
      e: z.union([z.enum(["a", "b"]), z.enum(["b", "c"])]),
      f: z.union([z.string().min(1), z.number()]),
      g: z.union([z.object({ x: z.string() }).strict(), z.string()]),
      h: z.union([z.string(), z.string()]),
      i: z.union([z.boolean(), z.literal(true)]),
    })
    .strict(),
  nullables: z
    .object({
      a: z.string().nullable(),
      b: z.string().min(1).nullable(),
      c: z.object({ x: z.number() }).strict().nullable(),
      d: z.number().nullable().optional(),
      e: z.null(),
      f: z.boolean().nullable(),
      g: z.array(z.string()).nullable(),
    })
    .strict(),
  optional_forms: z.string().optional(),
  optional_in_array: z.array(z.string().optional()),
  defaults: z
    .object({
      a: z.string().default("x"),
      b: z.number().default(3),
      c: z.boolean().default(false),
      d: z.string().catch("x"),
      e: z.array(z.string()).default([]),
      f: z.object({ x: z.string() }).strict().default({ x: "a" }).readonly(),
      g: z.string().optional().default("y"),
      h: z.enum(["a", "b"]).default("a"),
      i: z.number().int().min(1).default(1.5),
    })
    .strict(),
  arrays: z
    .object({
      a: z.array(z.string()).min(1).max(3),
      b: z.array(z.number()).length(2),
      c: z.array(z.any()),
      d: z.array(z.unknown()),
      e: z.array(z.string()).nonempty(),
      f: z.tuple([z.string(), z.number()]),
      g: z.array(z.array(z.string().min(1))),
      h: z.array(z.string()).min(1).max(3).describe("many"),
    })
    .strict(),
  records: z
    .object({
      a: z.record(z.string()),
      b: z.record(z.string(), z.number()),
      c: z.record(z.enum(["a", "b"]), z.number()),
      d: z.record(z.string().min(2), z.number()),
      e: z.record(z.unknown()),
      f: z.record(z.object({ x: z.string() }).strict()),
    })
    .strict(),
  literals: z
    .object({
      a: z.literal("x"),
      b: z.literal(3),
      c: z.literal(true),
      d: z.literal(null),
      e: z.literal(1.5),
    })
    .strict(),
  intersections: z
    .object({
      a: z.intersection(z.object({ a: z.string() }).strict(), z.object({ b: z.number() }).strict()),
      b: z.object({ a: z.string() }).and(z.object({ b: z.number() })),
      c: z
        .object({ a: z.string() })
        .strict()
        .and(z.object({ b: z.number() }).strict())
        .and(z.object({ c: z.boolean() }).strict()),
    })
    .strict(),
  discriminated: z
    .object({
      a: z.discriminatedUnion("kind", [
        z.object({ kind: z.literal("one"), x: z.string() }).strict(),
        z.object({ kind: z.literal("two"), y: z.number().optional() }).strict(),
      ]),
    })
    .strict(),
  dates: z.object({ a: z.date(), b: z.date().optional() }).strict(),
  effects: z
    .object({
      a: z.string().refine((s) => s.length > 0),
      b: z.string().transform((s) => s.length),
      c: z.preprocess((v) => v, z.number().int()),
      d: z.string().superRefine(() => {}).describe("sr"),
      e: z.string().describe("inner").refine(() => true),
      f: z.string().refine(() => true).optional(),
      g: z.preprocess((v) => v, z.string()).optional(),
    })
    .strict(),
  descriptions: z
    .object({
      a: z.string().describe("a").optional(),
      b: z.string().optional().describe("b"),
      c: z.string().describe("c").nullable(),
      d: z.string().describe("d").default("x"),
      e: z.array(z.string().describe("item")).describe("list"),
      f: z.object({ x: z.string().describe("x") }).strict().describe("obj"),
      g: z.string().describe("inner").optional().describe("outer"),
      h: z.number().int().min(0).describe("n").nullable(),
      i: z.string().describe("g").readonly(),
      j: z.enum(["a", "b"]).describe("e").optional(),
      k: z.union([z.string(), z.number()]).describe("u"),
      l: z.string().describe("t").transform((s) => s),
    })
    .strict(),
  top_describe: z.object({ a: z.string() }).strict().describe("top"),
  any_unknown_never: z.object({ a: z.any(), b: z.unknown(), c: z.never(), d: z.any().optional() }).strict(),
  loose_objects: z
    .object({
      a: z.object({}).passthrough(),
      b: z.object({ x: z.string() }).passthrough(),
      c: z.object({}).catchall(z.string()),
      d: z.object({ x: z.string() }).strip(),
      e: z.object({}),
      f: z.object({ x: z.string() }).strict().partial(),
    })
    .strict(),
  object_ops: z
    .object({
      a: z.object({ x: z.string(), y: z.number() }).strict().pick({ x: true }),
      b: z.object({ x: z.string(), y: z.number() }).strict().omit({ x: true }),
      c: z.object({ x: z.string() }).strict().extend({ y: z.number() }),
      d: z.object({ x: z.string() }).strict().merge(z.object({ y: z.number() }).strict()),
    })
    .strict(),
  shared_instance: z.object({ a: shared, b: shared, c: z.array(shared) }).strict(),
  empty_object: z.object({}).strict(),
  top_union: z.union([z.object({ a: z.string() }).strict(), z.object({ b: z.number() }).strict()]),
  top_array: z.array(z.string()),
  top_string: z.string().min(1),
  top_enum: z.enum(["a", "b"]),
  top_literal_null: z.literal(null),
  key_order: z
    .object({
      z: z.string(),
      a: z.string().optional(),
      "-x": z.number(),
      "10": z.boolean(),
      "2": z.boolean().optional(),
    })
    .strict(),
};

const filter = process.argv[2] ?? "";
for (const [name, schema] of Object.entries(probes)) {
  if (!name.includes(filter)) continue;
  for (const [path, run] of [
    ["default", () => zodToJsonSchema(schema)],
    ["tool", () => toToolJsonSchema(schema)],
  ]) {
    let text;
    try {
      text = JSON.stringify(run());
    } catch (error) {
      text = `THROWS ${error.message}`;
    }
    console.log(`${name}\t${path}\t${text}`);
  }
}

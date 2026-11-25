// Lane f05 observation script: zodToJsonSchema options other than the two ZCodium uses
// (name, nameStrategy, target, dateStrategy, pipeStrategy, $refStrategy). The Rust twins are
// in crates/zc-schema/tests/zod_golden.rs, test `lib_options_name_title_and_targets`.
//
// usage: ./x js lanes/f05/obs-options.mjs

const REF = "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;
const { z } = await import(ZOD3);
const { zodToJsonSchema } = await import("zod-to-json-schema");

const schema = z.object({ a: z.string().nullable(), b: z.date() }).strict();
const show = (label, value) => console.log(`${label}\t${JSON.stringify(value)}`);

show("name", zodToJsonSchema(schema, { name: "Thing" }));
show("title", zodToJsonSchema(schema, { name: "Thing", nameStrategy: "title" }));
show("openApi3", zodToJsonSchema(schema, { target: "openApi3" }));
show(
  "dates",
  zodToJsonSchema(z.object({ b: z.date() }).strict(), {
    dateStrategy: ["format:date", "integer"],
    pipeStrategy: "input",
    $refStrategy: "seen",
  }),
);
show("relative", zodToJsonSchema(z.object({ a: z.string().min(1), b: z.array(z.string().min(1)) }).strict(), { $refStrategy: "relative" }));
const shared = z.string().min(1);
show("relative-shared", zodToJsonSchema(z.object({ a: shared, b: z.array(shared) }).strict(), { $refStrategy: "relative" }));
show("seen-shared", zodToJsonSchema(z.object({ a: shared, b: shared }).strict(), { $refStrategy: "seen" }));
show("none-shared", zodToJsonSchema(z.object({ a: shared, b: shared }).strict(), { $refStrategy: "none" }));
const tree = z.object({ value: z.string(), children: z.array(z.lazy(() => tree)) }).strict();
show("lazy-root", zodToJsonSchema(tree));
show("lazy-none", zodToJsonSchema(tree, { $refStrategy: "none" }));
show("pipeline", zodToJsonSchema(z.object({ a: z.string().pipe(z.string().min(1)) }).strict()));
show("strictUnions", zodToJsonSchema(z.object({ a: z.union([z.object({}).strict(), z.string().min(1)]) }).strict(), { strictUnions: true }));
show("intersection-2019", zodToJsonSchema(z.intersection(z.object({ a: z.string() }).strict(), z.object({ b: z.number() }).strict()), { target: "jsonSchema2019-09" }));
show("email-idn", zodToJsonSchema(z.string().email(), { emailStrategy: "format:idn-email" }));
show("email-pattern", zodToJsonSchema(z.string().email(), { emailStrategy: "pattern:zod" }));
show("pattern-preserve", zodToJsonSchema(z.string().startsWith("a/b").includes("w"), { patternStrategy: "preserve" }));
show("pattern-escape", zodToJsonSchema(z.string().startsWith("a/b").includes("w")));
show("markdown", zodToJsonSchema(z.object({ a: z.string().describe("hi") }).strict(), { markdownDescription: true }));
show("tuple-rest", zodToJsonSchema(z.tuple([z.string(), z.number().int()]).rest(z.boolean())));
show("literal-set", zodToJsonSchema(z.union([z.literal("a"), z.literal(2), z.literal("a")])));
show("openApi3-record-enum", zodToJsonSchema(z.record(z.enum(["a", "b"]), z.number()), { target: "openApi3" }));
show("openApi3-literal", zodToJsonSchema(z.object({ a: z.literal("x"), b: z.string().nullable(), c: z.union([z.string(), z.number()]) }).strict(), { target: "openApi3" }));
show("openApi3-numbers", zodToJsonSchema(z.number().gt(1).lte(5), { target: "openApi3" }));
show("2019-numbers", zodToJsonSchema(z.number().gt(1).lte(5), { target: "jsonSchema2019-09" }));

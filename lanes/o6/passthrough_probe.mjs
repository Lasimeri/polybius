// Lane o6 observation script: what zod-to-json-schema 3.25.2 on zod 3.25.76 emits for
// `.passthrough()` versus `.catchall(z.unknown())` and their derivations, through the two paths
// ZCodium has (zodToJsonSchema defaults, and toToolJsonSchema of contracts/src/tools/json-schema.ts).
// Each line: name<TAB>path<TAB>json. Rust twins: crates/zc-schema/tests/zod_golden.rs.
//
// usage: ./x js lanes/o6/passthrough_probe.mjs

const REF = "/path/to/polybius-dev/ref/ZCodium-build/node_modules";
const CONTRACTS = "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src/tools";
const ZOD3 = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/node_modules/zod/index.js";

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
const { zodToJsonSchema } = await import(`${REF}/zod-to-json-schema/dist/esm/index.js`);
const { toToolJsonSchema } = await import(`${CONTRACTS}/json-schema.ts`);

const probes = {
  passthrough: z.object({ x: z.string() }).passthrough(),
  catchall_unknown: z.object({ x: z.string() }).catchall(z.unknown()),
  passthrough_nested: z.object({ a: z.object({ y: z.number() }).passthrough(), b: z.object({}).catchall(z.unknown()) }).strict(),
  passthrough_then_strict: z.object({ x: z.string() }).passthrough().strict(),
  passthrough_then_strip: z.object({ x: z.string() }).passthrough().strip(),
  passthrough_then_catchall: z.object({ x: z.string() }).passthrough().catchall(z.number()),
  passthrough_extend_partial: z.object({ x: z.string() }).passthrough().extend({ y: z.number() }).partial(),
  merge_into_passthrough: z.object({ x: z.string() }).strict().merge(z.object({ y: z.number() }).passthrough()),
  pick_omit_passthrough: z.object({ a: z.object({ x: z.string(), y: z.number() }).passthrough().pick({ x: true }), b: z.object({ x: z.string(), y: z.number() }).passthrough().omit({ x: true }) }).strict(),
};

for (const [name, schema] of Object.entries(probes)) {
  console.log(`${name}\tdefault\t${JSON.stringify(zodToJsonSchema(schema))}`);
  console.log(`${name}\ttool\t${JSON.stringify(toToolJsonSchema(schema))}`);
}

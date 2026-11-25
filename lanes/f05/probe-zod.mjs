// Lane f05 probe: which zod do the contracts files and zod-to-json-schema really see?
const REF = "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

Bun.plugin({
  name: "zcodium-zod3",
  setup(build) {
    build.onResolve({ filter: /^zod$/ }, () => ({ path: ZOD3 }));
  },
});

const z3 = await import(ZOD3);
const s = z3.z.object({ a: z3.z.string() }).strict();
console.log("direct zod3 import: typeName =", s._def.typeName, "version marker =", typeof z3.z.toJSONSchema);

const { zodToJsonSchema } = await import("zod-to-json-schema");
console.log("zodToJsonSchema on zod3 schema:", JSON.stringify(zodToJsonSchema(s)));

const mod = await import("/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/apps/zcode-cli/packages/contracts/src/tools/glob.ts");
console.log("exports:", Object.keys(mod).join(","));
console.log("GlobInputSchema typeName =", mod.GlobInputSchema?._def?.typeName, "keys =", Object.keys(mod.GlobInputSchema ?? {}).slice(0, 5));
console.log("GlobInputSchema _zod?", mod.GlobInputSchema?._zod !== undefined);
console.log("GlobInputJsonSchema:", JSON.stringify(mod.GlobInputJsonSchema));

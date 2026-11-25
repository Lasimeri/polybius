// Lane f05 probe: does a Bun.plugin onLoad hook see the contracts TypeScript files?
const REF = "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

Bun.plugin({
  name: "zcodium-zod3",
  setup(build) {
    build.onLoad({ filter: /packages\/contracts\/src\/.*\.ts$/ }, async (args) => {
      const text = await Bun.file(args.path).text();
      console.log("onLoad", args.path.split("/").slice(-2).join("/"));
      return { contents: text.replaceAll('from "zod"', `from "${ZOD3}"`), loader: "ts" };
    });
  },
});

const mod = await import("/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/apps/zcode-cli/packages/contracts/src/tools/glob.ts");
console.log("typeName =", mod.GlobInputSchema?._def?.typeName);
console.log("GlobInputJsonSchema:", JSON.stringify(mod.GlobInputJsonSchema));

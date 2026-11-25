// Lane s01 probe support: `import "./workspace.ts"` before any dynamic `await import(...)` of
// ZCodium sources. `@zcode/shared/<x>` resolves to the shared sources, and contracts files get
// zod 3 (as in the real build), shared files keep zod 4. Same plugin as lanes/o4/probe.ts.
export const CONTRACTS =
  "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src";
export const SHARED = "/path/to/polybius-dev/ZCodium/packages/shared/src";
const REF = "/path/to/polybius-dev/ref/ZCodium-build/node_modules";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

Bun.plugin({
  name: "s01-workspace",
  setup(build) {
    build.onLoad({ filter: /packages\/(contracts|shared)\/src\/.*\.ts$/ }, async (args) => {
      let text = await Bun.file(args.path).text();
      text = text
        .replace(/(["'])@zcode\/shared\/([^"']+)\1/g, `"${SHARED}/$2.ts"`)
        .replace(/(["'])@zcode\/shared\1/g, `"${SHARED}/index.ts"`);
      if (args.path.includes("/packages/contracts/")) {
        text = text.replaceAll('from "zod"', `from "${ZOD3}"`);
      }
      return { contents: text, loader: "ts" };
    });
  },
});

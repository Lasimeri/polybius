// Lane f05 observation script: what ZCodium REALLY emits for every tool JSON Schema.
//
// ZCodium's contracts package depends on zod ^3.24.0 (resolved to 3.25.76 in
// apps/zcode-cli/pnpm-lock.yaml) and zod-to-json-schema 3.25.2, not on the zod 4.6.5 that is
// hoisted at the top of the reference tree (with that one, zodToJsonSchema returns only
// {"$schema": ...}). This script rewrites the bare import "zod" of every contracts tool file to
// the zod 3.25.76 copy that ships in the reference tree (a Bun onLoad hook; onResolve is not
// consulted for these imports), replaces the one workspace-only import that matters, imports
// each tool contract file and prints every exported value whose name ends in "JsonSchema"
// (those are the values produced by toToolJsonSchema or by zodToJsonSchema directly).
//
// usage: ./x js lanes/f05/obs-tools.mjs [list|dump|dump-input|lines|lines-input]

const REF = "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules";
const TOOLS = "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/apps/zcode-cli/packages/contracts/src/tools";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

// packages/shared/src/zcode-media-policy.ts: VIDEO_INPUT_MAX_BYTES = 30 * 1024 * 1024
const SHARED_STUB = 'const { VIDEO_INPUT_MAX_BYTES } = { VIDEO_INPUT_MAX_BYTES: 30 * 1024 * 1024 };';

Bun.plugin({
  name: "zcodium-zod3",
  setup(build) {
    build.onLoad({ filter: /packages\/contracts\/src\/.*\.ts$/ }, async (args) => {
      let text = await Bun.file(args.path).text();
      text = text.replaceAll('from "zod"', `from "${ZOD3}"`);
      text = text.replace(/import \{ VIDEO_INPUT_MAX_BYTES \} from "@zcode\/shared";/, SHARED_STUB);
      return { contents: text, loader: "ts" };
    });
  },
});

import { readdirSync } from "node:fs";

const mode = process.argv[2] ?? "list";
const SKIP = new Set(["index.ts", "tool-result-metadata.ts"]);
const files = readdirSync(TOOLS).filter((f) => f.endsWith(".ts") && !SKIP.has(f)).sort();

const out = {};
const failures = [];
for (const file of files) {
  let mod;
  try {
    mod = await import(`${TOOLS}/${file}`);
  } catch (error) {
    failures.push(`${file}: ${error?.message ?? error}`);
    continue;
  }
  for (const [name, value] of Object.entries(mod)) {
    if (!name.endsWith("JsonSchema") || typeof value !== "object" || value === null) continue;
    if (mode === "dump-input" && !name.endsWith("InputJsonSchema")) continue;
    out[`${file.replace(/\.ts$/, "")}:${name}`] = value;
  }
}

if (mode === "list") {
  for (const [key, value] of Object.entries(out)) {
    const keys = Object.keys(value ?? {}).join(",");
    console.log(`${key}\t${JSON.stringify(value ?? null).length} bytes\t[${keys}]`);
  }
  console.log(`${Object.keys(out).length} JSON Schema exports from ${files.length} files`);
} else if (mode === "lines" || mode === "lines-input") {
  for (const [key, value] of Object.entries(out)) {
    if (mode === "lines-input" && !key.includes("Input")) continue;
    console.log(`${key}\t${JSON.stringify(value)}`);
  }
} else {
  console.log(JSON.stringify(out, null, 2));
}
for (const failure of failures) console.error(`IMPORT FAILED ${failure}`);

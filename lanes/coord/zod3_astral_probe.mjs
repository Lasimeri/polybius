// What zod 3 answers for string().max(1) on one astral character (two UTF-16 code units).
// Run: ./x js lanes/coord/zod3_astral_probe.mjs
import { createRequire } from "node:module";
const require = createRequire("/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/package.json");
const { z } = require("zod");
for (const code of [0x10348, 0x1f600]) {
  const result = z.string().max(1).safeParse(String.fromCodePoint(code));
  console.log(code.toString(16), result.success ? "ok" : "err:" + JSON.stringify(result.error.issues));
}
console.log("zod", require("zod/package.json").version);

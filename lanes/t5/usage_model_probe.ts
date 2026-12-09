// Probe (lane t5, thirteenth run): errorInfoFor and modelNetworkEvents of
// runtime/methods/usage-observability.ts, cut out of the original's source and run as they are
// (isCoreError answers false: the rows use a plain Error and no error).
import { readFileSync } from "node:fs";
import ts from "typescript";

const path =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/usage-observability.ts";
const source = readFileSync(path, "utf8");
const cut = (name: string) => {
  const start = source.search(new RegExp(`(export )?function ${name}\\(`));
  const end = source.indexOf("\n}\n", start) + 2;
  return source.slice(start, end).replace(/^export /, "");
};
const js = ts.transpile(["errorInfoFor"].map(cut).join("\n"), { target: ts.ScriptTarget.ES2022 });
const { errorInfoFor } = new Function("isCoreError", `${js}\nreturn { errorInfoFor };`)(() => false);
const failed = { reason: "rate_limited", retryable: true, message: "slow down" };
const plain = new Error("boom");
console.log("plain+failed", JSON.stringify(errorInfoFor(plain, failed)));
console.log("plain", JSON.stringify(errorInfoFor(plain, undefined)));
console.log("failed", JSON.stringify(errorInfoFor(undefined, failed)));
console.log("none", JSON.stringify(errorInfoFor(undefined, undefined)));

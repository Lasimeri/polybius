// Probe (lane t5, seventh run): the private helpers of runtime/methods/usage-observability.ts,
// cut out of the original's own source text and run as they are.
import { readFileSync } from "node:fs";

const path =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/usage-observability.ts";
const source = readFileSync(path, "utf8");
const cut = (name: string) => {
  const start = source.indexOf(`function ${name}(`);
  const end = source.indexOf("\n}\n", start) + 2;
  return source.slice(start, end).replace(/\(value: unknown\): [^{]+\{/, "(value) {")
    .replace(/\(sessionId: string, toolCallId: string\): string \{/, "(sessionId, toolCallId) {");
};
const helpers = new Function(
  `${cut("toolUsageId")}\n${cut("stringValue")}\n${cut("numberValue")}\nreturn { toolUsageId, stringValue, numberValue };`,
)();
console.log("toolUsageId", JSON.stringify(helpers.toolUsageId("s", "c")));
for (const value of ["", "x", 3]) {
  console.log("stringValue", JSON.stringify(value), JSON.stringify(helpers.stringValue(value) ?? null));
}
for (const value of [-4.5, 7.9, "7", undefined, Infinity]) {
  console.log("numberValue", String(value), helpers.numberValue(value));
}

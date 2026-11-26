import {
  buildGhostSupplierIdentity,
  buildGhostSupplierKey,
  normalizeSupplierBaseUrl,
  resolveSupplierKeyFromModelDisplayValue,
} from "/path/to/polybius-dev/ZCodium/packages/shared/src/model-selection-key.ts";

const long = "https://example.com/" + "a".repeat(200);
const samples = [
  "https://api.example.com/v1",
  "  spaced id  ",
  "",
  "   ",
  "é中\u{1F600}",
  long,
  "x".repeat(160),
  "x".repeat(161),
  "%".repeat(54),
  "%".repeat(53),
  "﻿ abc ",
  "\u0085abc",
];
for (const sample of samples) {
  console.log(JSON.stringify([sample.length, buildGhostSupplierIdentity(sample)]));
}
console.log(buildGhostSupplierKey("glm" as never, "mismatch", "https://a.example/x?y=1"));
console.log(buildGhostSupplierKey("glm" as never, "no-preference", ""));
console.log(buildGhostSupplierKey("glm" as never, "providers-not-ready", long));
for (const url of ["https://a.example///", "  https://a.example/path/  ", "///", "", "a/b//"]) {
  console.log(JSON.stringify(normalizeSupplierBaseUrl(url)));
}
for (const value of [
  "custom:openai",
  "custom:openai:gpt-4",
  "custom:builtin:x:model",
  "glm-5",
  "",
  undefined,
  true,
  false,
  "custom:",
]) {
  console.log(JSON.stringify(resolveSupplierKeyFromModelDisplayValue("glm" as never, value)));
}

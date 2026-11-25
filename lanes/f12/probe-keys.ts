// Observes JavaScript own-key ordering through the reference evaluator (integer-like keys first).
// Run: ./x js lanes/f12/probe-keys.ts
import { compileRestrictedCel } from "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/packages/model-option-map/src/index.ts";
import { applyOrderedJsonMergePatches } from "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/packages/model-option-map/src/index.ts";

for (const src of [
  "{'a': 3, '4294967295': 2, '4294967294': 1}",
  "{'a': 3, '4294967296': 2, '4294967295': 1, '4294967294': 0, '99': 7}",
  "{'a': 1, '1': 2, 'a ': 3}",
]) {
  console.log(src, "=>", JSON.stringify(compileRestrictedCel(src, "reasoningLevel").evaluate(0)));
}

const body = JSON.parse('{"z": 1, "b": 2, "10": 3, "2": 4}') as Record<string, unknown>;
console.log(
  "merge keys =>",
  JSON.stringify(
    applyOrderedJsonMergePatches(body as never, [
      { option: "reasoningLevel", patch: { "7": 1, y: 2, "1": 3 } as never },
    ]),
  ),
);
console.log(
  "merge delete+add =>",
  JSON.stringify(
    applyOrderedJsonMergePatches({ a: 1, b: 2, c: 3 } as never, [
      { option: "reasoningLevel", patch: { a: null, d: 4 } as never },
      { option: "maxOutputTokens", patch: { b: 5 } as never },
    ]),
  ),
);
console.log(
  "conflict order =>",
  (() => {
    try {
      applyOrderedJsonMergePatches({} as never, [
        { option: "reasoningLevel", patch: { x: 1, "5": 2 } as never },
        { option: "maxOutputTokens", patch: { x: 1, "5": 2 } as never },
      ]);
      return "no error";
    } catch (error) {
      return (error as Error).message;
    }
  })(),
);

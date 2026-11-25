// Spot checks of the reference for expectations the Rust tests state by hand.
// Run: ./x js lanes/f12/probe-extra.ts
import {
  applyOrderedJsonMergePatches,
  compileModelOptionMap,
  compileModelOptionMaps,
  compileRestrictedCel,
} from "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/packages/model-option-map/src/index.ts";

function outcome(run: () => unknown): string {
  try {
    return `OK ${JSON.stringify(run())}`;
  } catch (error) {
    const e = error as { name?: string; message?: string; offset?: number };
    return `ERR ${e.name} offset=${e.offset} message=${JSON.stringify(e.message)}`;
  }
}

const lines: [string, () => unknown][] = [
  ["(1 + 2) * 'a'", () => compileRestrictedCel("(1 + 2) * 'a'", "reasoningLevel").evaluate(0)],
  [
    "selected/maxOutputTokens",
    () => compileModelOptionMap("{'selected': reasoningLevel}", "maxOutputTokens"),
  ],
  [
    "reasoningLevel ? {'ok': true} :",
    () => compileRestrictedCel("reasoningLevel ? {'ok': true} :", "reasoningLevel"),
  ],
  [
    "conflict reasoning null vs max_tokens",
    () =>
      applyOrderedJsonMergePatches({}, [
        { option: "reasoningLevel", patch: { reasoning: null } },
        { option: "maxOutputTokens", patch: { reasoning: { max_tokens: 2 } } },
      ]),
  ],
  [
    "conflict reasoning object vs array",
    () =>
      applyOrderedJsonMergePatches({}, [
        { option: "reasoningLevel", patch: { reasoning: { effort: "high" } } },
        { option: "maxOutputTokens", patch: { reasoning: [] } },
      ]),
  ],
  [
    "conflict empty object leaf",
    () =>
      applyOrderedJsonMergePatches({}, [
        { option: "x", patch: { a: {} } },
        { option: "y", patch: { a: { b: 1 } } },
      ]),
  ],
  [
    "empty object replaces number",
    () => applyOrderedJsonMergePatches({ a: 1 }, [{ option: "x", patch: { a: {} } }]),
  ],
  [
    "empty object merges into object",
    () => applyOrderedJsonMergePatches({ a: { b: 1 } }, [{ option: "x", patch: { a: {} } }]),
  ],
  [
    "object over array",
    () => applyOrderedJsonMergePatches({ a: [1] }, [{ option: "x", patch: { a: { b: 2 } } }]),
  ],
  [
    "null in new object",
    () =>
      applyOrderedJsonMergePatches({}, [{ option: "x", patch: { a: { b: null, c: 1 } } }]),
  ],
  [
    "null in array",
    () =>
      applyOrderedJsonMergePatches({}, [{ option: "x", patch: { a: [null, { b: null }] } }]),
  ],
  [
    "apply order keys",
    () =>
      compileModelOptionMaps({
        reasoningLevel: { map: "{'reasoning_effort': reasoningLevel}" },
        maxOutputTokens: { map: "{'max_tokens': maxOutputTokens}" },
      }).apply({ model: "example" }, { reasoningLevel: "low", maxOutputTokens: 7 }),
  ],
  [
    "evaluation error in map",
    () =>
      compileModelOptionMaps({
        reasoningLevel: { map: "{'effort': reasoningLevel * 2}" },
        maxOutputTokens: { map: "{'max': maxOutputTokens}" },
      }).apply({}, { reasoningLevel: "high", maxOutputTokens: 1 }),
  ],
  [
    "conflicting maps",
    () =>
      compileModelOptionMaps({
        reasoningLevel: { map: "{'limit': reasoningLevel}" },
        maxOutputTokens: { map: "{'limit': maxOutputTokens}" },
      }).apply({}, { reasoningLevel: "high", maxOutputTokens: 1 }),
  ],
  [
    "compile error order (reasoning first)",
    () =>
      compileModelOptionMaps({
        reasoningLevel: { map: "{'a': maxOutputTokens}" },
        maxOutputTokens: { map: "{'b': maxOutputTokens}" },
      }),
  ],
  [
    "non-object map",
    () =>
      compileModelOptionMaps({
        reasoningLevel: { map: "{'a': reasoningLevel}" },
        maxOutputTokens: { map: "maxOutputTokens" },
      }),
  ],
  [
    "trim feff",
    () => compileRestrictedCel("﻿1 ", "reasoningLevel").source,
  ],
  [
    "trim NEL",
    () => compileRestrictedCel("\u00851", "reasoningLevel").source,
  ],
  [
    "nested depth 3000 parens",
    () => compileRestrictedCel("(".repeat(3000) + "1" + ")".repeat(3000), "reasoningLevel").evaluate(0),
  ],
  [
    "1+1 x 3000",
    () => compileRestrictedCel(Array(3000).fill("1").join("+"), "reasoningLevel").evaluate(0),
  ],
];

for (const [label, run] of lines) {
  console.log(`${label} => ${outcome(run)}`);
}

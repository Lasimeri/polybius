// Lane t23 run 38: the ORIGINAL's asInputHistoryStore of bootstrap/src/app/session-store.ts
// (lines 24 to 30): does a session store keep the input history as well?
// One JSON object per line: {case, answer}, answer is "the store" (the very object) or "none".
// "sqlite" asks with the prototype of the original's SQLite store class; no database is opened.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/input_history_store_probe.ts scout   (prints two cases)
//      HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/input_history_store_probe.ts record  (writes the .out)
import fs from "node:fs";
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { asInputHistoryStore } = await import(`${PACKAGES}/bootstrap/src/app/session-store.ts`);
const { SqliteSessionStore } = await import(`${PACKAGES}/adapters/dist/storage/index.js`);
const method = () => undefined;
const CASES: Record<string, any> = {
  both: { recordInputHistory: method, recallPreviousInputHistory: method },
  "record only": { recordInputHistory: method },
  "recall only": { recallPreviousInputHistory: method },
  none: {},
  "no function": { recordInputHistory: method, recallPreviousInputHistory: true },
  sqlite: SqliteSessionStore.prototype,
};
const answer = (store: any) => {
  const given = asInputHistoryStore(store);
  return given === undefined ? "none" : given === store ? "the store" : "another object";
};
if (process.argv.includes("scout")) {
  console.log(`sqlite: ${answer(CASES.sqlite)}; none: ${answer(CASES.none)}`);
} else if (process.argv.includes("record")) {
  const rows = Object.entries(CASES).map(([name, store]) => JSON.stringify({ case: name, answer: answer(store) }));
  fs.writeFileSync(`${process.cwd()}/lanes/t23/input_history_store_probe.out`, `${rows.join("\n")}\n`);
  console.log(`rows ${rows.length}`);
}

// What testId and virtualProjectActionTestId of the original (packages/shared/src/test-ids.ts 789
// and 863) answer. Run: HOME=<lane scratch home> ./x js lanes/t23/test_ids_probe.ts
import { writeFileSync } from "node:fs";
import {
  testId,
  virtualProjectActionTestId,
} from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/test-ids.ts";

const rows: unknown[] = [];
for (const args of [["file-tree-item", "/home/user"], ["base", ""]]) {
  rows.push({ fn: "testId", args, answer: testId(args[0]!, args[1]!) });
}
for (const [action, context] of [
  ["create-task", undefined],
  ["create-task", false],
  ["create-task", true],
  ["create-task-now", true],
  ["files-open", false],
  ["files-open", true],
  ["files", true],
  ["rename", true],
] as Array<[string, boolean | undefined]>) {
  const answer =
    context === undefined
      ? virtualProjectActionTestId(action)
      : virtualProjectActionTestId(action, context);
  rows.push({ fn: "virtualProjectActionTestId", args: [action, context ?? null], answer });
}
writeFileSync(
  `${import.meta.dir}/test_ids_probe.out`,
  `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`,
);
console.log(`${rows.length} rows in test_ids_probe.out`);

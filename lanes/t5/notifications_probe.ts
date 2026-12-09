// Probe (lane t5, eighth run): resolveBackgroundTaskNotificationOriginMeta (exported) and the
// private resolveBackgroundTaskNotificationSource (cut out of the original's own text).
import { readFileSync } from "node:fs";
import { resolveBackgroundTaskNotificationOriginMeta } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/background-notifications.ts";

const path =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/background-notifications.ts";
const source = readFileSync(path, "utf8");
const start = source.indexOf("function resolveBackgroundTaskNotificationSource(");
const end = source.indexOf("\n}\n", start) + 2;
const body = source
  .slice(start, end)
  .replace(/\(\s*commands:[\s\S]*?\): [^{]+\{/, "(commands) {");
const resolveSource = new Function(`${body}\nreturn resolveBackgroundTaskNotificationSource;`)();

const meta = (backgroundSource: string, workId: string, title: string) => ({
  backgroundSource,
  workId,
  title,
  workflowNotification: { manifest: "m" },
});
const cmd = (originMeta?: unknown) => ({ originMeta, text: "t" });
const cases: [string, unknown[]][] = [
  ["single", [cmd(meta("bash", "w1", " One "))]],
  ["single-none", [cmd()]],
  ["two", [cmd(meta("bash", "w1", " One ")), cmd(meta("bash", "w2", "Two"))]],
  ["mixed", [cmd(meta("bash", "w1", "One")), cmd(meta("subagent", "w2", "Two"))]],
  [
    "five",
    [1, 2, 3, 4, 5].map((n) => cmd(meta("workflow", `w${n}`, `T${n}`))),
  ],
  ["blank-title", [cmd(meta("bash", "w1", "One")), cmd(meta("bash", "w2", "  "))]],
  ["blank-work", [cmd(meta("bash", " ", "One")), cmd(meta("bash", "w2", "Two"))]],
  ["missing", [cmd(meta("bash", "w1", "One")), cmd()]],
];
for (const [name, commands] of cases) {
  console.log(
    name,
    JSON.stringify(resolveBackgroundTaskNotificationOriginMeta(commands as never) ?? null),
    JSON.stringify(resolveSource(commands) ?? null),
  );
}

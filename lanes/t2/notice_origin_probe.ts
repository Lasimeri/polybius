// Lane t2, eighth brief: `resolveBackgroundTaskNotificationOriginMeta` of
// core/src/runtime/methods/background-notifications.ts (the `originMeta` of a delivered batch of
// completion notices), case by case, and the system prompt of the title request
// (title-generation-sidecar.ts) as its UTF-16 length and FNV-1a 32 hash over UTF-16 units.
// No HOME, no database, no network. Run: ./x js lanes/t2/notice_origin_probe.ts
import { readFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { resolveBackgroundTaskNotificationOriginMeta } = await import(
  `${R}/core/src/runtime/methods/background-notifications.ts`
);
const esc = (v: unknown) =>
  JSON.stringify(v)?.replace(/[^\x20-\x7e]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`) ?? "undefined";
const o = (backgroundSource: string, title: string, workId: string) => ({ originMeta: { backgroundSource, title, workId } });
const none = {};
const cases: Array<[string, Array<Record<string, unknown>>]> = [
  ["one", [o("bash", "Wait a bit", "exec_1")]],
  ["one without", [none]],
  ["two", [o("bash", "First", "exec_1"), o("bash", "Second", "exec_2")]],
  ["four", [o("bash", "A", "e1"), o("subagent", "B", "e2"), o("bash", "C", "e3"), o("bash", "D", "e4")]],
  ["five", [o("bash", "A", "e1"), o("bash", "B", "e2"), o("bash", "C", "e3"), o("bash", "D", "e4"), o("bash", "E", "e5")]],
  ["blank title", [o("bash", "A", "e1"), o("bash", "  ", "e2")]],
  ["blank work", [o("bash", "A", "e1"), o("bash", "B", " ")]],
  ["one missing", [o("bash", "A", "e1"), none]],
  ["padded", [o("subagent", "  Look around ", "t1"), o("bash", "\tSleep\n", "e2")]],
  ["one blank kept", [o("bash", "  ", " ")]],
];
for (const [name, commands] of cases) {
  console.log(`origin\t${name}\t=>\t${esc(resolveBackgroundTaskNotificationOriginMeta(commands as never))}`);
}
const src = readFileSync(`${R}/core/src/runtime/methods/title-generation-sidecar.ts`, "utf8");
const a = src.indexOf("const SESSION_TITLE_SYSTEM_PROMPT");
const b = src.indexOf("export async function generateTitleCandidate", a);
const prompt = new Function(`${src.slice(a, b)}\nreturn SESSION_TITLE_SYSTEM_PROMPT;`)() as string;
let h = 0x811c9dc5;
for (let i = 0; i < prompt.length; i++) {
  h ^= prompt.charCodeAt(i);
  h = Math.imul(h, 0x01000193) >>> 0;
}
console.log(`prompt\tlen=${prompt.length}\tfnv=${h.toString(16)}\tascii=${/^[\x00-\x7f]*$/.test(prompt)}`);

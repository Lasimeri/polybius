// Lane t18 run 16, item 2: the count in use after `/compact` in the original's assembled
// application, at six lengths of the working directory's path. Per length: the lengths of the
// leading system messages the runtime hands to the model adapter, what the adapter's merge
// (normalizeOpenAiCompatibleSystemMessages) makes of them, the `truePostCompactTokenCount` the
// runtime reports, and two sums over the next request without its new prompt: every message
// rounded up by itself (separate) and the leading system messages merged first (merged).
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/compact_count_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { normalizeOpenAiCompatibleSystemMessages } = await import(`${R}/adapters/src/model/system-message-compat.ts`);
const { estimateMessageTokens } = await import(`${R}/core/src/compact/manual.ts`);
type Any = any;
const lines: string[] = [];
const find = (value: Any, key: string, seen = new Set<Any>()): Any => {
  if (!value || typeof value !== "object" || seen.has(value)) return undefined;
  seen.add(value);
  if (typeof value[key] === "number") return value[key];
  for (const inner of Object.values(value)) {
    const found = find(inner, key, seen);
    if (found !== undefined) return found;
  }
  return undefined;
};
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
for (const pad of [0, 1, 2, 3, 4, 5]) {
  const dir = `${scratch}compact-count${"p".repeat(pad)}`;
  mkdirSync(dir, { recursive: true });
  const requests: Any[][] = [];
  const answers = ["One.", "Two.", "Summary of the talk.", "Three."];
  const app = await createRegistryBackedTestApp({
    skipUserConfig: true, env: {},
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: { generateText: async (request: Any) => {
      requests.push(structuredClone(request.messages));
      return { finishReason: "stop", text: answers[requests.length - 1] ?? "Extra.", usage };
    } } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId(`compact-count-${pad}`),
  });
  const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
  await app.submitPrompt("Say one.", allow);
  await app.submitPrompt("Say two.", allow);
  const compacted = await app.submitPrompt("/compact" as never, allow);
  await app.submitPrompt("Say three.", allow);
  const next = requests.at(-1)!.slice(0, -1);
  const system = next.filter((m) => m.role === "system");
  const merged = normalizeOpenAiCompatibleSystemMessages(next);
  lines.push(JSON.stringify({
    pad,
    systemLengths: system.map((m) => m.content.length),
    systemStarts: system.map((m) => m.content.slice(0, 24)),
    mergedSystemLength: merged[0].content.length,
    mergedSystemMessages: merged.filter((m: Any) => m.role === "system").length,
    otherRoles: next.slice(system.length).map((m) => m.role),
    reported: find(compacted, "truePostCompactTokenCount"),
    separate: estimateMessageTokens(next),
    merged: estimateMessageTokens(merged),
  }));
  await (app as Any).close?.();
}
writeFileSync(`${process.cwd()}/lanes/t18/compact_count_probe.out`, `${lines.join("\n")}\n`);
console.log(`compact_count_probe: ${lines.length} lines`);
process.exit(0);

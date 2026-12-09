// Probe (lane t11, third run): pure functions of the third run, cut out of the original's own
// source text, transpiled by Bun and run as they are (no runtime, no file write, no network).
// Pins:
// - turn-output-token-continuation.ts hasAssistantReasoningContent
// - turn-execution-fallback.ts resolveExecutionFallbackCandidates,
//   matchExecutionSelectionCreationFallback
// - hooks.ts truncateForHook, summarizeTurnAttachments,
//   formatLifecycleHookAdditionalContextBody, shouldContinueAfterStopHooks
import { readFileSync } from "node:fs";

const root =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/";
const transpiler = new Bun.Transpiler({ loader: "ts" });
const cut = (file: string, names: string[], prelude: string) => {
  const source = readFileSync(root + file, "utf8");
  const parts = names.map((name) => {
    let start = source.indexOf(`export function ${name}(`);
    if (start < 0) start = source.indexOf(`function ${name}(`);
    const end = source.indexOf("\n}\n", start) + 2;
    return source.slice(start, end).replace(/^export /, "");
  });
  const js = transpiler.transformSync(prelude + "\n" + parts.join("\n") + `\nexport const __fns = { ${names.join(", ")} };`);
  return new Function(js.replace("export const __fns =", "return"))();
};

const cont = cut("turn-output-token-continuation.ts", ["hasAssistantReasoningContent"], "");
const reasoning = [
  { text: "" },
  { text: "a" },
  { text: "", providerOptions: {} },
  { text: "", providerOptions: { anthropic: { signature: "s" } } },
  { text: "x", providerOptions: {} },
];
console.log("hasAssistantReasoningContent", JSON.stringify(reasoning.map(cont.hasAssistantReasoningContent)));

const fb = cut(
  "turn-execution-fallback.ts",
  ["resolveExecutionFallbackCandidates", "matchExecutionSelectionCreationFallback"],
  `const ModelErrorCode = { ProviderNotFound: "provider_not_found", ModelNotFound: "model_not_found" };`,
);
const sel = (providerId: string, modelId: string, reasoningLevel?: string) =>
  reasoningLevel === undefined ? { providerId, modelId } : { providerId, modelId, options: { reasoningLevel } };
const cases = [
  { declaredTarget: sel("p1", "m1"), executionProviderId: "fast", sessionSelection: sel("p1", "m1") },
  { declaredTarget: sel("p1", "m1"), executionProviderId: "fast", sessionSelection: sel("p1", "m1", "high") },
  { declaredTarget: sel("fast", "m1"), executionProviderId: "fast", sessionSelection: sel("p2", "m2") },
  { declaredTarget: undefined, executionProviderId: "fast", sessionSelection: undefined },
];
for (const c of cases) {
  console.log("candidates", JSON.stringify(fb.resolveExecutionFallbackCandidates(c)));
}
const fallback = { providerId: "fast", rules: [{ reason: "highspeed_request_failed" }] };
const creation = [
  { error: { code: "provider_not_found" }, selection: sel("fast", "m"), selectionFallback: fallback, selectionScope: "execution" },
  { error: { code: "model_not_found" }, selection: sel("fast", "m"), selectionFallback: fallback, selectionScope: "execution" },
  { error: { code: "other" }, selection: sel("fast", "m"), selectionFallback: fallback, selectionScope: "execution" },
  { error: { code: "model_not_found" }, selection: sel("slow", "m"), selectionFallback: fallback, selectionScope: "execution" },
  { error: { code: "model_not_found" }, selection: sel("fast", "m"), selectionFallback: fallback, selectionScope: undefined },
  { error: "model_not_found", selection: sel("fast", "m"), selectionFallback: fallback, selectionScope: "execution" },
];
for (const c of creation) {
  console.log("creation", JSON.stringify(fb.matchExecutionSelectionCreationFallback(c) ?? null));
}

const hooks = cut(
  "hooks.ts",
  ["truncateForHook", "summarizeTurnAttachments", "formatLifecycleHookAdditionalContextBody", "shouldContinueAfterStopHooks"],
  `const MAX_STOP_HOOK_CONTINUATIONS = 3; const HOOK_CONTEXT_MAX_CHARS = 24_000;`,
);
console.log("truncate", JSON.stringify([hooks.truncateForHook("abcdef", 3), hooks.truncateForHook("abc", 3), hooks.truncateForHook("a\u{1F600}b", 2)]));
console.log("summarize", JSON.stringify([
  hooks.summarizeTurnAttachments(undefined),
  hooks.summarizeTurnAttachments([]),
  hooks.summarizeTurnAttachments([
    { type: "file", path: "src/a.rs" },
    { type: "image", content: "x\u{1F600}y" },
    { type: "file", path: "", content: "" },
  ]),
]));
console.log("format", JSON.stringify(hooks.formatLifecycleHookAdditionalContextBody("Stop", ["one", "two"])));
console.log("formatLong", hooks.formatLifecycleHookAdditionalContextBody("Stop", ["z".repeat(24_100)]).length);
const r = (stopShouldContinue: boolean | undefined, n: number) => ({ additionalContexts: Array(n).fill("c"), stopShouldContinue });
console.log("continue", JSON.stringify([
  hooks.shouldContinueAfterStopHooks(r(true, 1), 2),
  hooks.shouldContinueAfterStopHooks(r(true, 1), 3),
  hooks.shouldContinueAfterStopHooks(r(true, 0), 0),
  hooks.shouldContinueAfterStopHooks(r(undefined, 1), 0),
]));

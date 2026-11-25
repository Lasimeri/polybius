// Lane o4 probe: prints what the original TypeScript computes for the values the Rust tests of
// zc-contracts pin. Run with `./x js lanes/o4/probe.ts` from the repository root.
const SRC = "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src";
const SHARED = "/path/to/polybius-dev/ZCodium/packages/shared/src";
const REF = "/path/to/polybius-dev/ref/ZCodium-build/node_modules";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

// `@zcode/shared/<x>` resolves to the shared sources; contracts files get zod 3, as in the build.
Bun.plugin({
  name: "o4-workspace",
  setup(build) {
    build.onLoad({ filter: /packages\/(contracts|shared)\/src\/.*\.ts$/ }, async (args) => {
      let text = await Bun.file(args.path).text();
      text = text
        .replace(/(["'])@zcode\/shared\/([^"']+)\1/g, `"${SHARED}/$2.ts"`)
        .replace(/(["'])@zcode\/shared\1/g, `"${SHARED}/index.ts"`);
      if (args.path.includes("/packages/contracts/")) {
        text = text.replaceAll('from "zod"', `from "${ZOD3}"`);
      }
      return { contents: text, loader: "ts" };
    });
  },
});

const events = await import(`${SRC}/events/session.events.ts`);
const model = await import(`${SRC}/model/index.ts`);
const target = await import(`${SRC}/tools/target.ts`);
const todo = await import(`${SRC}/tools/todo.ts`);
const contract = await import(`${SRC}/tools/contract.ts`);
const session = await import(`${SRC}/interfaces/session.port.ts`);

const out: Record<string, unknown> = {};

out.boundLaunch = events.boundWorkflowLaunchMeta({
  runId: "r",
  toolCallId: "launch-1",
  name: "lint",
  args: { blob: "x".repeat(5000) },
  description: "你".repeat(600),
  script: "s".repeat(256_001),
});
out.boundLaunchDescriptionLength = (out.boundLaunch as { description: string }).description.length;

out.usageSummary = model.createModelUsageSummary([
  { inputTokens: 10, outputTokens: 2, serverToolUse: { webSearchRequests: 1 } },
  {},
  { totalTokens: 7, reasoningTokens: 3, serverToolUse: { webFetchRequests: 2 } },
]);
out.inputWindow = [
  model.getModelUsageInputWindowTokens({ inputTokens: 10, cacheReadTokens: 50 }),
  model.getModelUsageInputWindowTokens({ totalTokens: 30, outputTokens: 40 }),
  model.getModelUsageInputWindowTokens({ cacheReadTokens: 2, cacheWriteTokens: 3 }),
  model.getModelUsageInputWindowTokens({}),
];
out.contentText = model.modelMessageContentToText([
  { type: "text", text: "hello" },
  { type: "reasoning", text: "hidden" },
  { type: "tool_reference", toolName: "Grep" },
  { type: "image", mediaType: "image/png", dataUrl: "data:", source: { id: "a", kind: "inline", placeholder: "shot.png" } },
  { type: "video", mediaType: "video/mp4", dataUrl: "data:" },
  { type: "file", mediaType: "text/plain", text: "" },
  { type: "file", mediaType: "text/plain", text: "body" },
  { type: "resource_link", uri: "file:///x", name: "x" },
]);

const goal = {
  sessionID: "sess_1",
  targetID: "target_1",
  objective: "a <b> & c",
  summaryTitle: null,
  status: "active",
  tokenBudget: null,
  tokensUsed: 120,
  timeUsedSeconds: 7,
  time: { created: 1, updated: 2 },
};
out.goalState = target.formatGoalStateForModel(goal);
out.verifier = [
  '{"passed": true, "reason": " ok "}',
  '```json\n{"passed": false, "reason": "no", "nextAction": "do it"}\n```',
  JSON.stringify('```\n{"passed": true, "reason": "fine", "nextAction": "  "}\n```'),
  'prefix {"passed": "yes"} suffix',
  "not json at all",
].map((text) => target.parseGoalCompletionVerificationText(text));
out.todoState = todo.formatTodoStateForModel([
  { content: "write tests", status: "in_progress", priority: "high" },
  { content: "ship", status: "pending", priority: "medium" },
]);
out.mutating = [
  contract.isWorkspaceMutatingToolCall({ readOnly: true, sideEffectScope: "workspace" }),
  contract.isWorkspaceMutatingToolCall({}),
  contract.isWorkspaceMutatingToolCall({ sideEffectScope: "network" }),
  contract.isWorldTouchingToolCall({ sideEffectScope: "session" }),
];
out.restrict = [
  session.restrictPermissionMode("yolo", "plan"),
  session.restrictPermissionMode("auto", "plan"),
  session.restrictPermissionMode("guarded", "edit"),
];
out.isoTimestamp = new Date(Date.UTC(2026, 10, 24, 18, 58, 28)).toISOString();
out.isoTimestampMs = Date.UTC(2026, 10, 24, 18, 58, 28);

console.log(JSON.stringify(out, null, 2));

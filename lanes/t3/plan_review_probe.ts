// BRIEF-4 part 1 of lane t3: the plan review of ExitPlanMode as the original's protocol broker
// (bootstrap/src/zcode-protocol/interaction-broker.ts) asks it and as core settles the answer
// (core/src/tool/executor/turn-control.ts, errors.ts, runtime/helpers/tool-result.ts,
// tool/executor/batch-runner.ts). A fake protocol context records the request the broker sends
// and answers it; nothing leaves the process.
// Pinned in crates/polybius/src/chat_approval.rs (plan review), crates/zc-core/src/tool/executor/
// turn_control.rs and the polybius tests.
// Run: ./x js lanes/t3/plan_review_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createProtocolInteractionBroker } = await import(`${P}/bootstrap/src/zcode-protocol/interaction-broker.ts`);
const { withPlanExitDeniedTurnStop, withAutomationCreateLimitTurnStop, withWorkflowRefineDeniedFollowUp, withTerminalToolTurnStop } = await import(`${P}/core/src/tool/executor/turn-control.ts`);
const { createPermissionErrorResult, createErrorResult } = await import(`${P}/core/src/tool/executor/errors.ts`);
const { modelContentForToolResult, isErrorForToolResult } = await import(`${P}/core/src/runtime/helpers/tool-result.ts`);
const { executeToolSchedule } = await import(`${P}/core/src/tool/executor/batch-runner.ts`);
const contracts = await import(`${P}/contracts/src/index.ts`);

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));
const strip = (result: Record<string, unknown>) => {
  const { resolvedAt, ...rest } = result;
  return { ...rest, resolvedAt: resolvedAt instanceof Date ? "<date>" : resolvedAt };
};

// One broker request per answer; the fake client answers through the protocol path
// (`requestClient`) or through the v4 registry (`v4Interactions.register`).
async function ask(answer: { client?: unknown; v4?: unknown }, mode = "build") {
  const sent: unknown[] = [];
  let registered: ((value: unknown) => void) | undefined;
  const context = {
    v4Interactions: {
      register(_id: string, callback: (value: unknown) => void) {
        registered = callback;
        return () => {};
      },
    },
    requestClient(method: string, params: Record<string, unknown>, _schema: unknown, options: { signal?: AbortSignal }) {
      sent.push({ method, params: { ...params, requestId: "<id>", sessionId: "<session>", toolCallId: "<call>", turnId: "<turn>" } });
      if (answer.client !== undefined) return Promise.resolve(answer.client);
      return new Promise((_resolve, reject) => {
        options.signal?.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
        queueMicrotask(() => registered?.(answer.v4));
      });
    },
  };
  const broker = createProtocolInteractionBroker(context as never);
  const result = await broker.requestPermission({
    requestId: "perm_1",
    sessionId: "s1",
    turnId: "t1",
    traceId: "s1",
    toolCallId: "c1",
    toolName: "ExitPlanMode",
    input: { plan: "# Plan\n\n1. Step one" },
    reason: "Tool requires user interaction",
    ruleId: "tool.userInteraction",
    riskLevel: "low",
    sideEffectScope: "none",
    mode,
    createdAt: new Date(0),
  } as never);
  return { sent, result: strip(result as Record<string, unknown>) };
}

const first = await ask({ client: { action: "accept", content: { answer: "approve" } } });
out("request", first.sent);
const clientAnswers: [string, unknown][] = [
  ["approve", { action: "accept", content: { answer: "approve" } }],
  ["approve padded", { action: "accept", content: { answer: "  approve \n" } }],
  ["Approve label", { action: "accept", content: { answer: "Approve" } }],
  ["feedback", { action: "accept", content: { answer: "  Use smaller steps.\n" } }],
  ["feedback answers map", { action: "accept", content: { answers: { "Review this implementation plan.": "Split step 2" } } }],
  ["feedback answer_0", { action: "accept", content: { answer_0: "From answer_0" } }],
  ["empty answer", { action: "accept", content: { answer: "   " } }],
  ["no content", { action: "accept" }],
  ["decline", { action: "decline" }],
  ["cancel", { action: "cancel" }],
  ["decline with reason", { action: "decline", reason: "closed" }],
];
for (const [label, client] of clientAnswers) {
  out(`client ${label}`, (await ask({ client })).result);
}
const v4Answers: [string, unknown][] = [
  ["allowOnce", { optionId: "allowOnce" }],
  ["allowAlways", { optionId: "allowAlways" }],
  ["freeText", { freeText: "  Keep the old API.  " }],
  ["blank freeText", { freeText: "   " }],
  ["deny", { optionId: "deny" }],
  ["nothing", {}],
];
for (const [label, v4] of v4Answers) {
  out(`v4 ${label}`, (await ask({ v4 })).result);
}

// Core: the denial the executor builds from the broker's answer, then the plan exit turn control.
const call = { id: "c1", name: "ExitPlanMode", input: { plan: "x" } };
const settle = (reason: string | undefined, context: Record<string, unknown>, mode: string, planEnabled: boolean | undefined) => {
  const denied = createPermissionErrorResult(call, reason, context);
  const result = withPlanExitDeniedTurnStop(denied, { mode, planEnabled, toolName: "ExitPlanMode" });
  return {
    error: { type: result.error?.type, message: result.error?.message, reasonSource: result.error?.reasonSource ?? null },
    modelContent: result.modelContent ?? null,
    followUpUserInput: result.followUpUserInput ?? null,
    turnControl: result.turnControl ?? null,
    modelReads: modelContentForToolResult(result),
    isError: isErrorForToolResult(result),
  };
};
const feedbackContext = { reasonSource: "plan_approval_feedback", mode: "build", ruleId: "tool.userInteraction" };
out("settle feedback plan", settle("Use smaller steps.", feedbackContext, "build", true));
out("settle feedback padded", settle("  Use smaller steps.\n", feedbackContext, "build", true));
out("settle feedback default text", settle("Permission denied for ExitPlanMode", feedbackContext, "build", true));
out("settle feedback blank", settle("   ", feedbackContext, "build", true));
out("settle decline plan", settle(undefined, { mode: "build" }, "build", true));
out("settle decline guarded", settle(undefined, { mode: "guarded" }, "guarded", true));
out("settle reason without source", settle("closed", { mode: "build" }, "build", true));
out("settle feedback plan mode flag absent", settle("Use smaller steps.", feedbackContext, "plan", undefined));
out("settle feedback outside plan", settle("Use smaller steps.", feedbackContext, "build", false));
out("settle cancelled", settle("Permission request cancelled", { mode: "build" }, "build", true));
const other = withPlanExitDeniedTurnStop(createPermissionErrorResult({ ...call, name: "Write" }, "no", feedbackContext), { mode: "build", planEnabled: true, toolName: "Write" });
out("settle other tool", { turnControl: other.turnControl ?? null, followUp: other.followUpUserInput ?? null, modelReads: modelContentForToolResult(other) });
const success = withPlanExitDeniedTurnStop({ toolCallId: "c1", toolName: "ExitPlanMode", success: true, output: { ok: 1 }, durationMs: 0, startedAt: new Date(), completedAt: new Date() }, { mode: "build", planEnabled: true, toolName: "ExitPlanMode" });
out("settle success", { turnControl: success.turnControl ?? null, followUp: success.followUpUserInput ?? null });

// The other turn controls of turn-control.ts.
const refine = withWorkflowRefineDeniedFollowUp(createPermissionErrorResult({ ...call, name: "CreateWorkflow" }, "  tighter  ", { reasonSource: "workflow_refine_feedback" }), { toolName: "CreateWorkflow" });
out("refine feedback", { modelContent: refine.modelContent ?? null, followUp: refine.followUpUserInput ?? null, turnControl: refine.turnControl ?? null, message: refine.error?.message });
const refinePlain = withWorkflowRefineDeniedFollowUp(createPermissionErrorResult({ ...call, name: "AmendWorkflow" }, undefined, {}), { toolName: "AmendWorkflow" });
out("refine plain", { modelContent: refinePlain.modelContent ?? null, followUp: refinePlain.followUpUserInput ?? null });
const limitError = Object.assign(new Error("limit"), { code: contracts.AUTOMATION_CREATE_LIMIT_ERROR_CODE });
out("automation limit check", { isLimit: contracts.isAutomationCreateLimitError(limitError) });
const limitResult = withAutomationCreateLimitTurnStop(createErrorResult({ ...call, name: "CronCreate" }, limitError), { error: limitError, toolName: "CronCreate" });
out("automation limit", { modelContent: limitResult.modelContent ?? null, turnControl: limitResult.turnControl ?? null });
const terminal = withTerminalToolTurnStop({ toolCallId: "c1", toolName: "submit_result", success: true, output: null, durationMs: 0, startedAt: new Date(), completedAt: new Date() }, { entry: { metadata: { stopTurnOnSuccess: true } } as never });
out("terminal", { turnControl: terminal.turnControl ?? null });

// The batch runner: calls in later groups after a stopping result.
const stopping = settle(undefined, { mode: "build" }, "build", true);
const calls = [call, { id: "c2", name: "Read", input: { file_path: "a" } }, { id: "c3", name: "Write", input: {} }];
const events: unknown[] = [];
const deps = { maxConcurrency: 4, sessionId: "s1", turnId: "t1", logger: undefined, emitEvent: (event: unknown) => events.push(event) };
try {
  const generator = executeToolSchedule(deps as never, async (group: { id: string }[]) => group.map((one) => one.id === "c1"
    ? { ...createPermissionErrorResult(call, undefined, {}), turnControl: stopping.turnControl }
    : { toolCallId: one.id, toolName: "x", success: true, output: "ran", durationMs: 0, startedAt: new Date(), completedAt: new Date() }), calls, { parallelGroups: [["c1"], ["c2"], ["c3"]] } as never);
  let step = await generator.next();
  while (!step.done) step = await generator.next();
  out("batch after stop", step.value.map((result: { toolCallId: string; success: boolean; error?: { type: string; message: string } }) => ({ id: result.toolCallId, success: result.success, type: result.error?.type ?? null, message: result.error?.message ?? null, modelReads: modelContentForToolResult(result as never) })));
} catch (error) {
  out("batch after stop failed", String(error));
}

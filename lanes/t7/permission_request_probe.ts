// What the original's requestPermissionResponse does with a fake broker: the broker request
// (requestedAt removed), the event it publishes (type + payload), the outcome or the error, and
// the order of broker call and publish.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/permission_request_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { requestPermissionResponse } = await import(`${C}/core/src/tool/executor/permission-request.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const decision = {
  allowed: false, decision: "ask", escalated: true, mode: "build", reason: "needs ok", riskLevel: "high",
  ruleId: "rule-1", sideEffectScope: "workspace",
};
const call = { id: "c1", name: "Bash", input: { command: "ls" } };
const trace = { traceId: "t", spanId: "p", turnId: "turn-9" };

type Mode = "sync-allow" | "registered-deny" | "reject" | "pre-cancelled";
for (const mode of ["sync-allow", "registered-deny", "reject", "pre-cancelled"] as Mode[]) {
  const log: string[] = [];
  const deps: any = {
    sessionId: "s", turnId: "turn-0", permissionTimeoutMs: 5000,
    emitEvent: async (event: any) => { log.push(`emit ${event.type}`); show(`${mode} event`, { type: event.type, payload: event.payload }); },
    permissionBroker: {
      requestPermission: (request: any, options: any) => {
        log.push("broker");
        const { requestedAt, ...rest } = request;
        show(`${mode} request`, { ...rest, requestedAtIsDate: requestedAt instanceof Date, timeoutMs: options.timeoutMs });
        if (mode === "reject") return Promise.reject(new Error("boom"));
        const answer = mode === "sync-allow" ? { decision: "allow", reason: "ok" } : { decision: "deny", reason: "no" };
        const promise: any = Promise.resolve(answer);
        if (mode === "registered-deny") promise.registered = Promise.resolve().then(() => log.push("registered"));
        return promise;
      },
    },
  };
  const controller = new AbortController();
  if (mode === "pre-cancelled") controller.abort();
  try {
    const outcome = await requestPermissionResponse({
      deps, toolCall: call, input: call.input, decision, mode: "build", requestId: "req-1", traceContext: trace,
      suggestedPermissionUpdates: [], approval: mode === "sync-allow" ? { optionsPolicy: "no-always-allow" } : undefined,
      runHooks: mode === "registered-deny", signal: controller.signal,
    });
    show(`${mode} outcome`, outcome);
  } catch (error: any) {
    show(`${mode} error`, { message: error.message, code: error.code, type: error.type, recoverable: error.recoverable });
  }
  show(`${mode} order`, log);
}

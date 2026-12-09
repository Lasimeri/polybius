// Prints what the original answers for the values pinned in lane t5's fifth run:
// methods/background.rs (buildBackgroundTaskPayload), methods/session_shell_environment.rs
// (applySessionShellToEnvInfo), off_peak/turn.rs (isOffPeakUserTakeover).
// Each row prints its input and its output as JSON, so the Rust test reads the same input.
// Run from lanes/t5/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/run5_probe.ts
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const M = `${SRC}/runtime/methods`;

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);

// background payload
{
  const bg = await import(`${M}/background.ts`);
  const d = (ms: number) => new Date(ms);
  const existing = {
    taskId: "task-1",
    toolCallId: "call-1",
    toolName: "Bash",
    taskKind: "bash",
    cancellable: true,
    command: "sleep 9",
    description: "sleeper",
    status: "running",
    pid: 41,
    startedAt: d(1000),
    outputPath: "/out/existing.log",
    outputBytes: 7,
    outputTail: "old tail",
    stdoutTail: "",
    terminalId: "term-1",
  };
  const stream = (text: string, bytes: number, extra: Record<string, unknown> = {}) => ({
    text,
    bytes,
    truncated: false,
    ...extra,
  });
  const result = (stdout: unknown, stderr: unknown) => ({
    status: "completed",
    exitCode: 0,
    stdout,
    stderr,
    durationMs: 5,
    timedOut: false,
    cancelled: false,
    startedAt: d(2000),
    completedAt: d(2005),
    pid: 43,
  });
  const rows: Array<[string, unknown, unknown, unknown]> = [
    ["existing cancel request", existing, undefined, { cancelRequestedAt: d(3000), cancellable: false, status: "running" }],
    ["nothing", undefined, undefined, {}],
    ["running snapshot", undefined, { taskId: "task-2", status: "running", startedAt: d(4000), pid: 44, stdoutBytes: 3, stdoutTail: "abc" }, {}],
    [
      "result falsy tails",
      existing,
      {
        taskId: "task-1",
        status: "completed",
        startedAt: d(2000),
        completedAt: d(2005),
        result: result(stream("", 0, { artifactPath: "/out/stdout.log" }), stream("err", 3)),
      },
      { cancellable: false, completedAt: d(5000), status: "cancelled" },
    ],
    [
      "result artifact false",
      undefined,
      {
        taskId: "task-3",
        status: "failed",
        startedAt: d(2000),
        stderrPersistedOutputPath: "/out/stderr.log",
        result: result(stream("o", 1, { artifactTruncated: true }), stream("", 0, { artifactTruncated: false })),
      },
      {},
    ],
    [
      "result not truncated",
      undefined,
      {
        taskId: "task-4",
        status: "completed",
        startedAt: d(2000),
        result: result(stream("o", 1), stream("e", 1, { artifactTruncated: false })),
      },
      {},
    ],
  ];
  for (const [name, ex, snap, overrides] of rows) {
    const taskId = (snap as { taskId?: string } | undefined)?.taskId ?? "task-1";
    out(`payload ${name} input`, { existing: ex, snapshot: snap, overrides });
    out(`payload ${name}`, bg.buildBackgroundTaskPayload.call({}, taskId, ex, snap, overrides));
  }
}

// session shell env info
{
  const sse = await import(`${M}/session-shell-environment.ts`);
  const env = { cwd: "/w", platform: "linux", shell: "bash", osVersion: "6", nodeVersion: "v1" };
  const sel = (name: string) => ({ dialect: "posix", source: "user-config", display: { name } });
  out("env no info", sse.applySessionShellToEnvInfo(undefined, sel("zsh")) ?? null);
  out("env no selection", sse.applySessionShellToEnvInfo(env, undefined));
  out("env empty name", sse.applySessionShellToEnvInfo(env, sel("")));
  out("env zsh", sse.applySessionShellToEnvInfo(env, sel("zsh")));
}

// reasoning stream: default id with metadata, a second id, the default id again
{
  const rs = await import(`${M}/reasoning-stream.ts`);
  const reasoning: Array<{ text: string; providerOptions?: unknown }> = [];
  const reasoningById = new Map();
  rs.getOrCreateReasoningBlock({ providerMetadata: { signature: "s1" }, reasoning, reasoningById }).text += "a";
  rs.getOrCreateReasoningBlock({ id: "r2", reasoning, reasoningById }).text += "x";
  rs.getOrCreateReasoningBlock({ reasoning, reasoningById }).text += "b";
  out("reasoning blocks", reasoning.map(({ text, providerOptions }) => ({ text, providerOptions })));
  out("reasoning ids", [...reasoningById.entries()].map(([id, block]) => [id, reasoning.indexOf(block)]));
}

// model streaming event queue: order, the first failure, later calls after it
{
  const q = await import(`${M}/model-streaming-event-queue.ts`);
  const written: string[] = [];
  const runtime = {
    async emitModelStreamingEvent(payload: { delta: { text: string } }) {
      if (payload.delta.text === "boom") throw new Error("write failed");
      written.push(payload.delta.text);
    },
  };
  const queue = q.createModelStreamingEventQueue({ events: [], highWaterMark: 2, runtime, traceContext: {} });
  const p = (text: string) => ({ messageId: "m1", delta: { type: "text", text } });
  for (const text of ["a", "b", "c"]) {
    queue.enqueue(p(text));
    await queue.maybeApplyBackpressure();
  }
  await queue.drain();
  out("queue written", written);
  let enqueueBoom = "ok";
  try { queue.enqueue(p("boom")); } catch (e) { enqueueBoom = String(e); }
  out("queue enqueue boom", enqueueBoom);
  let drained = "ok";
  try { await queue.drain(); } catch (e) { drained = (e as Error).message; }
  out("queue drain after failure", drained);
  let later = "ok";
  try { queue.enqueue(p("d")); } catch (e) { later = (e as Error).message; }
  out("queue enqueue after failure", later);
  let pressure = "ok";
  try { await queue.maybeApplyBackpressure(); } catch (e) { pressure = (e as Error).message; }
  out("queue backpressure after failure", pressure);
  out("queue written at end", written);
}

// execution-state entry (the timestamp is the caller's in the port; printed with both times set
// to 0 after checking they are equal)
{
  const es = await import(`${SRC}/runtime/execution-state.ts`);
  const entry = es.buildExecutionStateEntry("ses_probe", { mode: "edit", planEnabled: true });
  out("exec entry same times", entry.time.created === entry.time.updated);
  out("exec entry", { ...entry, time: { created: 0, updated: 0 } });
}

// off-peak take-over
{
  const turn = await import(`${SRC}/runtime/off-peak/turn.ts`);
  out("takeover code", turn.isOffPeakUserTakeover({ code: "off_peak_user_takeover" }));
  out("takeover other", turn.isOffPeakUserTakeover({ code: "off_peak_cancelled" }));
  out("takeover none", turn.isOffPeakUserTakeover(new Error("off_peak_user_takeover")));
}

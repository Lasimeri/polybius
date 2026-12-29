// What services/src/session/continuousStreamCoalescer.ts emits, step by step, under a clock that
// the probe moves: a double stands in the place of setTimeout and clearTimeout.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/continuous_stream_coalescer_probe.mjs small CASE
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/continuous_stream_coalescer_probe.mjs record
//
// Every event is invented.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./continuous_stream_coalescer_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services";
const { createContinuousStreamCoalescer } = await import(`${SERVICES}/src/session/continuousStreamCoalescer.ts`);
const rows = [{ kind: "meta", node: process.version }];

const ids = { taskId: "task-1", traceId: "trace-1" };
const text = (content, more = {}) => ({ type: "agent_message_chunk", ...ids, content, ...more });
const thought = (content, more = {}) => ({ type: "agent_thought_chunk", ...ids, content, ...more });
const usage = (used, more = {}) => ({ type: "usage_update", ...ids, size: 200000, used, ...more });
const retry = (attempt, more = {}) => ({
  type: "session_info_update", ...ids,
  apiRetry: { kind: "api_retry", attempt, maxRetries: 5, retryDelayMs: 1000, errorStatus: 429, error: "rate_limit" },
  ...more,
});
const info = (more) => ({ type: "session_info_update", ...ids, ...more });
const tool = { type: "tool_call", ...ids, toolId: "tool-1", input: {}, kind: "execute", title: "Bash", raw: {} };
const timeline = text("timeline", {
  messageId: "timeline-1",
  zcodeTimeline: { version: 1, kind: "synthetic", type: "context_compaction", operationId: "compact-1", status: "started", trigger: "manual", display: "separator" },
});
const accept = (event, times = 1) => ({ op: "accept", event, times });
const flush = { op: "flush" };
const dispose = { op: "dispose" };
const advance = (ms) => ({ op: "advance", ms });

function play(name, steps, options = {}, inside = {}) {
  // The double: due times on a clock of its own.
  let now = 0;
  let nextId = 1;
  const timers = new Map();
  const real = { set: globalThis.setTimeout, clear: globalThis.clearTimeout };
  globalThis.setTimeout = (task, ms) => {
    timers.set(nextId, { due: now + ms, ms, task });
    nextId += 1;
    return nextId - 1;
  };
  globalThis.clearTimeout = (id) => timers.delete(id);
  const log = [];
  let emitted = [];
  let count = 0;
  let coalescer;
  const run = (step) => {
    if (step.op === "accept") for (let time = 0; time < step.times; time += 1) coalescer.accept(step.event);
    else if (step.op === "flush") coalescer.flush();
    else if (step.op === "dispose") coalescer.dispose();
    else {
      const target = now + step.ms;
      for (;;) {
        const due = [...timers].filter(([, timer]) => timer.due <= target).sort((a, b) => a[1].due - b[1].due || a[0] - b[0])[0];
        if (due === undefined) break;
        timers.delete(due[0]);
        now = due[1].due;
        due[1].task();
      }
      now = target;
    }
  };
  coalescer = createContinuousStreamCoalescer({
    ...options,
    emit: (event) => {
      count += 1;
      emitted.push(event);
      if (inside.at === count) {
        if (inside.fails) throw new Error("planted");
        run(inside.step);
      }
    },
  });
  for (const step of steps) {
    emitted = [];
    let failed = false;
    try {
      run(step);
    } catch {
      failed = true;
    }
    log.push({ emitted: structuredClone(emitted), failed, timers: [...timers.values()].map(({ due }) => due - now), setCalls: nextId - 1 });
  }
  globalThis.setTimeout = real.set;
  globalThis.clearTimeout = real.clear;
  rows.push({ kind: "script", case: name, options, inside, steps, log });
}

play("joins", [accept(text("a")), accept(text("b")), flush, flush]);
play("keeps-the-first-event", [accept(text("a", { inputId: "i1", messageId: "m" })), accept(text("b", { inputId: "i2", messageId: "m" })), flush]);
play("timer", [accept(text("a")), advance(15), accept(text("b")), advance(1), advance(100), accept(text("c")), advance(16)]);
play("timer-of-its-own-length", [accept(text("a")), advance(99), advance(1)], { flushDelayMs: 100 });
play("delay-zero", [accept(text("a")), accept(usage(1)), accept(text("b"))], { flushDelayMs: 0 });
play("tool-flushes", [accept(text("a")), accept(tool), accept(text("b")), advance(16)]);
play("tool-alone", [accept(tool), advance(16)]);
play("keys", [
  accept(text("a")), accept(thought("b")), accept(thought("c")), accept(text("d")), accept(text("e", { taskId: "task-2" })),
  accept(text("f", { taskId: "task-2", traceId: "trace-2" })), accept(text("g", { parentToolUseId: "p" })), accept(text("h", { messageId: "m" })), flush,
]);
play("parent-null-empty-absent", [accept(text("a", { parentToolUseId: null })), accept(text("b", { parentToolUseId: "" })), accept(text("c")), flush]);
play("message-empty-absent", [accept(text("a", { messageId: "" })), accept(text("b")), flush]);
play("thought-parent", [accept(thought("a", { parentToolUseId: "p" })), accept(thought("b", { parentToolUseId: "p" })), accept(thought("c")), flush]);
play("timeline", [accept(text("a")), accept(timeline), accept(text("b")), flush]);
play("usage-latest", [accept(usage(1)), accept(usage(2)), accept(usage(3)), advance(16)]);
play("usage-keeps-its-place", [accept(text("a")), accept(usage(1)), accept(text("b")), accept(usage(2)), accept(text("c")), flush]);
play("usage-of-two-tasks", [accept(usage(1)), accept(usage(2, { taskId: "task-2" })), accept(usage(3)), accept(usage(4, { traceId: "trace-2" })), flush]);
play("retry-latest", [accept(retry(1)), accept(retry(2)), advance(16)]);
play("retry-cleared", [accept(retry(1)), accept(info({ apiRetry: null })), flush]);
play("retry-and-usage", [accept(retry(1)), accept(usage(1)), accept(retry(2)), flush]);
play("title", [accept(text("a")), accept(info({ title: "T" })), accept(text("b")), flush]);
play("title-null-with-retry", [accept(text("a")), accept(retry(1, { title: null })), flush]);
play("title-with-retry", [accept(text("a")), accept(retry(1, { title: "T" })), flush]);
play("info-without-anything", [accept(text("a")), accept(info({})), flush]);
play("state-before-tool", [accept(usage(1)), accept(retry(1)), accept(tool)]);
play("max-chars", [accept(text("ab")), accept(text("c")), accept(text("d")), accept(text("e")), advance(16)], { maxChars: 4 });
play("max-chars-at-once", [accept(usage(1)), accept(text("abcd"))], { maxChars: 4 });
play("max-chars-in-units", [accept(text("a\u{10437}")), accept(text("b"))], { maxChars: 4 });
play("max-chars-of-one-item", [accept(text("abc")), accept(thought("abc")), flush], { maxChars: 4 });
play("max-events-chunks", [accept(text("a")), accept(text("b")), accept(text("c")), accept(text("d")), flush], { maxEvents: 3 });
play("max-events-items", [accept(text("a")), accept(thought("b")), accept(usage(1)), accept(text("c")), flush], { maxEvents: 3 });
play("max-events-replaced-state", [accept(usage(1)), accept(usage(2)), accept(usage(3)), accept(usage(4)), flush], { maxEvents: 2 });
play("limits-of-zero", [accept(text("")), accept(usage(1))], { maxChars: 0, maxEvents: 0 });
play("default-events", [accept(text("a"), 127), accept(text("a")), accept(text("b")), flush]);
play("default-chars", [accept(text("x".repeat(64)), 63), accept(text("x".repeat(63))), accept(text("y"))]);
play("empty-content", [accept(text("")), accept(text("")), advance(16)]);
play("dispose", [accept(text("a")), dispose, advance(16), accept(text("b")), accept(tool), flush, dispose]);
play("inside-tool", [accept(text("a")), accept(usage(1)), flush], {}, { at: 1, step: accept(tool) });
play("inside-chunk", [accept(text("a")), accept(usage(1)), flush, advance(16)], {}, { at: 1, step: accept(text("b")) });
play("inside-flush", [accept(text("a")), accept(usage(1)), accept(tool)], {}, { at: 1, step: flush });
play("inside-dispose", [accept(text("a")), accept(usage(1)), accept(tool), accept(tool)], {}, { at: 1, step: dispose });
play("inside-timer", [accept(text("a")), accept(usage(1)), advance(16), advance(16)], {}, { at: 1, step: accept(tool) });
play("fails-in-flush", [accept(text("a")), accept(usage(1)), flush, accept(text("b")), advance(16)], {}, { at: 1, fails: true });
play("fails-in-accept", [accept(text("a")), accept(tool), accept(text("b")), flush], {}, { at: 1, fails: true });
play("fails-in-the-timer", [accept(text("a")), accept(usage(1)), advance(16), accept(text("b")), advance(16)], {}, { at: 1, fails: true });

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const row of rows.filter((row) => row.case === process.argv[3])) console.log(ascii(row.log));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}

// Preload for `order_probe.ts ticks`: counts the microtask rounds of the original between its
// events. From the first event line that holds a tool call on, one microtask that queues itself
// again adds 1 per round (every waiting fiber gets exactly one microtask per round, so the
// counter does not change their order among each other); it stops after 20,000 rounds, which
// lets the macrotasks (socket, files, timers) run again and starts over at the next line.
// Each event line appends `<epoch> <round> <event>` to the file named by ORDER_TICKS_FILE;
// the epoch goes up whenever a counter had run out before the line was written.
import { appendFileSync } from "node:fs";
const file = process.env.ORDER_TICKS_FILE ?? "";
const LIMIT = 20_000;
let round = 0;
let epoch = 0;
let running = false;
let active = false;
const step = () => {
  round += 1;
  if (round < LIMIT) queueMicrotask(step);
  else running = false;
};
const write = process.stdout.write.bind(process.stdout);
process.stdout.write = ((chunk: unknown, ...rest: unknown[]) => {
  for (const line of String(chunk).split("\n")) {
    if (!line.startsWith("{")) continue;
    const { type, payload } = JSON.parse(line) as { type?: string; payload?: Record<string, unknown> };
    const id = String(payload?.toolCallId ?? "").replace("call_", "#");
    const name = `${String(payload?.status ?? payload?.type ?? payload?.kind ?? type)}${id}`;
    if (name.startsWith("tool_call#")) active = true;
    if (!active) continue;
    if (!running) {
      epoch += 1;
      round = 0;
      running = true;
      queueMicrotask(step);
    }
    appendFileSync(file, `${epoch} ${round} ${name}\n`);
  }
  return (write as (...args: unknown[]) => boolean)(chunk, ...rest);
}) as typeof process.stdout.write;

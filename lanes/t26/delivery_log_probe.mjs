// Rows of the original for bots/botsDeliveryLog.ts: steps on one log each, with an invented text in
// every payload, a counted id and a counted clock.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/delivery_log_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/delivery_log_probe.mjs record
//
// `marks` is read from the private `logs` of the object: [binding, [seq, acknowledged] ...] in order.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/bots/botsDeliveryLog.ts`);

const append = (bindingId, currentCursor, streamId = "s1") => ["append", { bindingId, streamId, currentCursor }];
const three = [append("a", 0), append("a", 1), append("a", 2)];
const cases = [
  ["empty", undefined, [["replay", "a", 0], ["ackById", "d1"], ["ack", "a", 1], ["resume", []], ["drop", "a"]]],
  ["seq-follows-the-cursor", undefined, [append("a", 0), append("a", 1, "s2"), append("a", 41), ["replay", "a", 0]]],
  ["cursor-that-repeats", undefined, [append("a", 0), append("a", 0), ["replay", "a", 0], ["ack", "a", 1], ["ackById", "d2"]]],
  ["cursor-that-falls", undefined, [append("a", 8), append("a", 2), ["replay", "a", 2], ["replay", "a", 7], ["replay", "a", 8]]],
  ["replay-at-each-cursor", undefined, [...three, ...[0, 1, 2, 3, 4].map((it) => ["replay", "a", it])]],
  ["window-two", 2, [...three, append("a", 3), ...[0, 1, 2, 3, 4, 5].map((it) => ["replay", "a", it])]],
  ["window-one", 1, [...three, ["replay", "a", 0], ["replay", "a", 1], ["replay", "a", 2], ["replay", "a", 3]]],
  ["window-zero", 0, [...three, ["replay", "a", 0], ["replay", "a", 3], ["ackById", "d1"]]],
  ["ack-marks-one", undefined, [...three, ["ack", "a", 2], ["ack", "a", 9], ["ack", "b", 1], ["replay", "a", 0]]],
  ["ack-by-id", undefined, [...three, append("b", 6), ["ackById", "d4"], ["ackById", "d2"], ["ackById", "d2"], ["ackById", "d9"]]],
  ["ack-of-a-lost-one", 1, [...three, ["ackById", "d1"], ["ackById", "d3"], ["ack", "a", 1]]],
  ["same-id-in-two", undefined, [append("b", 0), append("a", 4), ["ackById", "same"]], () => "same"],
  ["drop-and-again", undefined, [append("b", 0), append("a", 4), ["drop", "b"], ["replay", "b", 0], append("b", 1), ["ackById", "same"], ["drop", "z"]], () => "same"],
  ["resume", 2, [
    ...three, append("b", 0), append("c", 0),
    ["resume", [{ bindingId: "b", seq: 0 }, { bindingId: "a", seq: 0 }, { bindingId: "z", seq: 5 }, { bindingId: "a", seq: 2 }]],
  ]],
];

const rows = [
  { kind: "meta", node: process.version },
  { kind: "constant", value: original.BOTS_DELIVERY_WINDOW },
];
const run = (name, window, steps, fixed) => {
  let ids = 0;
  let now = 1_700_000_000_000;
  let texts = 0;
  const log = new original.BotsDeliveryLog({
    idFactory: fixed ?? (() => `d${++ids}`),
    clock: () => ++now,
    ...(window === undefined ? {} : { window }),
  });
  return steps.map(([op, first, second]) => {
    let input = first;
    let answer;
    if (op === "append") {
      input = { ...first, payload: { type: "text", text: `text ${++texts}` } };
      answer = log.append(input);
    } else if (op === "replay") answer = log.replay(first, second);
    else if (op === "resume") answer = [...log.resolveResume(first)];
    else if (op === "ack") answer = log.ack(first, second);
    else if (op === "ackById") answer = log.ackById(first);
    else answer = log.drop(first);
    return {
      op, input, ...(second === undefined ? {} : { seq: second }), answer: answer ?? null,
      marks: [...log.logs].map(([binding, list]) => [binding, ...list.map((it) => [it.seq, it.acknowledged])]),
    };
  });
};
for (const [name, window, steps, fixed] of cases) {
  rows.push({ kind: "steps", name, window: window ?? null, fixedId: fixed?.() ?? null, steps: run(name, window, steps, fixed) });
}
// The window that stands when none is given: 201 deliveries, the numbers alone.
{
  const log = new original.BotsDeliveryLog({ idFactory: () => "d", clock: () => 1 });
  for (let at = 0; at < 201; at += 1) {
    log.append({ bindingId: "a", streamId: "s", currentCursor: at, payload: { type: "text", text: "x" } });
  }
  const seen = [0, 1, 2].map((cursor) => {
    const { frames, needsSnapshot } = log.replay("a", cursor);
    return { cursor, needsSnapshot, count: frames.length, first: frames[0]?.seq ?? null };
  });
  rows.push({ kind: "default-window", appended: 201, seen });
}

const lines = rows.map((row) => JSON.stringify(row));
const out = new URL("delivery_log_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  const [, , first] = rows.filter((it) => it.name !== "empty");
  for (const step of first.steps.slice(-2)) console.log(JSON.stringify(step));
  console.log(lines.at(-1));
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${lines.join("\n")}\n`);
  console.log(`${rows.length} rows, ${rows.reduce((sum, it) => sum + (it.steps?.length ?? 0), 0)} steps`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

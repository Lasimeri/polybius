// Lane t23 run 89: the ORIGINAL's createTuiSessionEventRelay (cli/src/tui-session-event-relay.ts)
// over doubles of its runtimes and its sinks. No app, no program, no network, no store.
// One JSON object per case: { type: "case", name, on, ops, log }.
// `ops`, in turn: ["add", sink, label], ["end", label] (calls the end that `add` gave), ["reattach"],
// ["detach"], ["swap", runtime] (the runtime of the moment from now on), ["emit", runtime, event].
// `on`: what a sink does when it is called, a list of ops for its first call, its second and so on;
// ["throw"] there makes the sink fail.
// Runtimes: "first", "second"; "none" has no subscription; "eager" sends the event "now" while it is
// being subscribed. A runtime sends an event to those that were subscribed when the event began.
// `log`: "attach R", "detach R", "SINK:EVENT", "threw" (an emit whose sink failed) and, behind each
// op that is not inside a sink, "on" or "off" (isAttached).
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/tui_session_event_relay_probe.ts
// With the word "small" behind it: the first case alone, its name and its log are printed, nothing is written.
import { writeFileSync } from "node:fs";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { createTuiSessionEventRelay } = await import(`${ROOT}/apps/zcode-cli/packages/cli/src/tui-session-event-relay.ts`);

type Op = string[];
type Case = { name: string; on?: Record<string, Op[][]>; ops: Op[] };

const cases: Case[] = [
  { name: "one sink", ops: [["add", "A", "1"], ["emit", "first", "e1"], ["end", "1"], ["emit", "first", "e2"]] },
  { name: "the order of joining", ops: [["add", "C", "1"], ["add", "A", "2"], ["add", "B", "3"], ["emit", "first", "e1"], ["end", "1"], ["add", "C", "4"], ["emit", "first", "e2"]] },
  { name: "the only sink joins twice", ops: [["add", "A", "1"], ["add", "A", "2"], ["emit", "first", "e1"], ["end", "1"], ["emit", "first", "e2"], ["end", "2"]] },
  { name: "one of two joins twice", ops: [["add", "A", "1"], ["add", "B", "2"], ["add", "A", "3"], ["emit", "first", "e1"], ["end", "1"], ["emit", "first", "e2"], ["end", "3"], ["end", "2"]] },
  { name: "all leave and one joins again", ops: [["add", "A", "1"], ["add", "B", "2"], ["end", "2"], ["end", "1"], ["add", "B", "3"], ["emit", "first", "e1"]] },
  { name: "a sink ends itself in its call", on: { A: [[["end", "1"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "a sink ends one whose turn is still to come", on: { A: [[["end", "2"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["add", "C", "3"], ["emit", "first", "e1"]] },
  { name: "a sink ends one that was called", on: { B: [[["end", "1"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["add", "C", "3"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "a sink joins in a call", on: { A: [[["add", "C", "3"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "a sink leaves and joins again in its call", on: { A: [[["end", "1"], ["add", "A", "3"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "the only sink leaves in its call", on: { A: [[["end", "1"]]] }, ops: [["add", "A", "1"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "the only sink leaves and joins again in its call", on: { A: [[["end", "1"], ["add", "A", "2"]]] }, ops: [["add", "A", "1"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "a sink attaches again in its call", on: { A: [[["reattach"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "a sink attaches to another runtime in its call", on: { A: [[["swap", "second"], ["reattach"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"], ["emit", "second", "e3"]] },
  { name: "a sink detaches in its call", on: { A: [[["detach"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "another runtime", ops: [["add", "A", "1"], ["swap", "second"], ["emit", "first", "e1"], ["reattach"], ["emit", "first", "e2"], ["emit", "second", "e3"]] },
  { name: "a sink that joins after a detach attaches nothing", ops: [["add", "A", "1"], ["detach"], ["detach"], ["add", "B", "2"], ["emit", "first", "e1"], ["reattach"], ["emit", "first", "e2"]] },
  { name: "nobody listens", ops: [["reattach"], ["detach"]] },
  { name: "a runtime without a subscription", ops: [["swap", "none"], ["add", "A", "1"], ["reattach"], ["swap", "first"], ["reattach"], ["swap", "none"], ["reattach"], ["emit", "first", "e1"]] },
  { name: "a sink fails", on: { A: [[["throw"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["emit", "first", "e1"], ["emit", "first", "e2"]] },
  { name: "the middle one fails", on: { B: [[], [["throw"]]] }, ops: [["add", "A", "1"], ["add", "B", "2"], ["add", "C", "3"], ["emit", "first", "e1"], ["emit", "first", "e2"], ["emit", "first", "e3"]] },
  { name: "an event while it is being subscribed", ops: [["swap", "eager"], ["add", "A", "1"], ["add", "B", "2"], ["reattach"], ["emit", "eager", "e1"]] },
];

const run = (one: Case): string[] => {
  const log: string[] = [];
  type Send = (event: unknown) => void;
  const live = new Map<string, Send[]>([["first", []], ["second", []], ["eager", []]]);
  const calls = new Map<string, number>();
  const ends = new Map<string, () => void>();
  let current = "first";
  const relay = createTuiSessionEventRelay({
    currentRuntime: () => current,
    readSubscriber: (runtime: unknown) => {
      const name = runtime as string;
      if (name === "none") return undefined;
      return (sink: { onSessionEvent: Send }) => {
        log.push(`attach ${name}`);
        const send: Send = (event) => sink.onSessionEvent(event);
        live.get(name)!.push(send);
        if (name === "eager") send({ id: "now" });
        return () => {
          log.push(`detach ${name}`);
          live.set(name, live.get(name)!.filter((other) => other !== send));
        };
      };
    },
  });
  const sinks = new Map<string, (event: { id: string }) => void>();
  const sinkOf = (name: string) => {
    if (!sinks.has(name)) {
      sinks.set(name, (event) => {
        log.push(`${name}:${event.id}`);
        const call = calls.get(name) ?? 0;
        calls.set(name, call + 1);
        for (const op of one.on?.[name]?.[call] ?? []) step(op);
      });
    }
    return sinks.get(name)!;
  };
  const step = (op: Op): void => {
    const [kind, first, second] = op;
    if (kind === "add") ends.set(second, relay.addSink(sinkOf(first)));
    else if (kind === "end") ends.get(first)!();
    else if (kind === "reattach") relay.reattach();
    else if (kind === "detach") relay.detach();
    else if (kind === "swap") current = first;
    else if (kind === "throw") throw new Error("the sink fails");
    else if (kind === "emit") for (const send of [...live.get(first)!]) send({ id: second });
    else throw new Error(`no such op: ${kind}`);
  };
  for (const op of one.ops) {
    try {
      step(op);
    } catch (error) {
      if (op[0] !== "emit") throw error;
      log.push("threw");
    }
    log.push(relay.isAttached() ? "on" : "off");
  }
  return log;
};

if (process.argv.includes("small")) {
  const log = run(cases[0]);
  if (!log.includes("attach first") || !log.includes("A:e1")) throw new Error("the doubles were not reached");
  console.log(`${cases[0].name}: ${log.join(", ")}`);
} else {
  const rows = cases.map((one) => ({ type: "case", name: one.name, on: one.on ?? {}, ops: one.ops, log: run(one) }));
  if (new Set(rows.map((row) => row.name)).size !== rows.length) throw new Error("two cases have one name");
  if (!rows[0].log.includes("attach first") || !rows[0].log.includes("A:e1")) throw new Error("the doubles were not reached");
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (/[^\n\x20-\x7e]|\/home|\/media/.test(text)) throw new Error("the record is not clean");
  writeFileSync(`${REPO}/lanes/t23/tui_session_event_relay_probe.out`, text);
  console.log(`${rows.length} cases`);
}

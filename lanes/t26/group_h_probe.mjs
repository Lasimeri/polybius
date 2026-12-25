// Rows of the original for the three files of group H, all below bots/: topicContinuation.ts,
// topicHistory.ts, topicPreparationState.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_h_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_h_probe.mjs record
//
// Every id and text is invented. A field that is absent in a row is `undefined` in the original.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const BOTS = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/bots";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./group_h_probe.out", import.meta.url);
const present = (fields) => Object.fromEntries(Object.entries(fields).filter(([, it]) => it !== undefined));

// topicContinuation.ts. `runs`, `stops`, `submits` and `fails` script the calls of a port one after
// the other, the last entry for good: a run is an id, null for none, or "!" for a failure; the others are
// "ok", "gate" (waits for the step `open`) or "!". `lines[i]` is what step i brought about.
const { createTopicContinuation } = await import(`${BOTS}/topicContinuation.ts`);
const flush = async () => {
  for (let at = 0; at < 4; at += 1) await new Promise((resolve) => setImmediate(resolve));
};
const get = (id, how = "ok") => ({ op: "receive", id, how });
const open = (gate) => ({ op: "open", gate });
const CANCEL = { op: "cancel" };
const SETTLED = { op: "settled" };
const unhandled = [];
process.on("unhandledRejection", (error) => unhandled.push(error.message));
for (const [script, steps] of [
  [{ runs: ["old"], stops: ["gate"] }, [get("b", "gate"), open("b"), open("stop"), SETTLED]],
  [{ runs: ["old"], stops: ["gate"] }, [get("b", "gate"), get("c"), open("stop"), open("b"), SETTLED]],
  [{ runs: ["old"], stops: ["gate"] }, [get("b", "gate"), CANCEL, open("stop"), open("b"), SETTLED]],
  [{}, [get("old", "gate"), CANCEL, get("fresh"), open("old"), SETTLED]],
  [{ runs: ["old"], stops: ["gate"] }, [get("b", "!"), get("c"), open("stop"), SETTLED]],
  [{}, [get("b"), get("b"), SETTLED]],
  [{}, [get("b"), CANCEL, get("b"), SETTLED]],
  [{ submits: ["!", "ok"] }, [get("b"), get("c"), SETTLED]],
  [{ runs: [null, "new"], stops: ["gate"], submits: ["gate", "ok"] }, [get("b"), get("c"), open("submit"), open("stop"), SETTLED]],
  [{ submits: ["gate", "ok"] }, [get("b"), CANCEL, get("c"), open("submit"), SETTLED]],
  [{ submits: ["gate-!", "ok"] }, [get("b"), CANCEL, open("submit"), get("c"), SETTLED]],
  [{ submits: ["gate-!", "ok"] }, [get("b"), get("c"), open("submit"), SETTLED]],
  [{ runs: ["!", null] }, [get("b"), get("c"), SETTLED]],
  [{ runs: ["old"], stops: ["!", "ok"] }, [get("b", "gate"), get("c"), open("b"), SETTLED]],
  [{ runs: ["old"], stops: ["gate-!", "ok"] }, [get("b"), get("c"), open("stop"), get("d"), SETTLED]],
  [{ runs: ["old"], stops: ["gate-!", "ok"] }, [get("b"), CANCEL, open("stop"), get("d"), SETTLED]],
  [{ runs: [""] }, [get("b"), SETTLED]],
  [{}, [get("a", "gate"), get("b", "gate"), open("b"), get("c", "gate"), open("a"), open("c"), SETTLED]],
  [{}, [get("a", "gate"), get("b", "!"), get("c", "!"), open("a"), SETTLED]],
  [{ submits: ["gate-!"], fails: ["!"] }, [get("b"), SETTLED, open("submit"), SETTLED]],
  [{ submits: ["gate-!", "ok"], fails: ["!"] }, [get("b"), SETTLED, get("c"), open("submit"), SETTLED]],
  [{ fails: ["!", "ok"] }, [get("b", "!"), SETTLED]],
  [{ runs: ["old"], stops: ["gate"], fails: ["gate-!", "ok"] }, [get("b", "!"), open("stop"), get("c"), open("failed"), SETTLED]],
  [{}, [SETTLED, CANCEL, SETTLED]],
]) {
  let log = [];
  const gates = {};
  const gate = (name) => new Promise((resolve) => ((gates[name] ??= []).push(resolve)));
  const at = { runs: 0, stops: 0, submits: 0, fails: 0 };
  const next = (list, fallback) => {
    const script_ = script[list] ?? [fallback];
    return script_[Math.min(at[list]++, script_.length - 1)];
  };
  const play = async (how, name) => {
    if (how.startsWith("gate")) await gate(name);
    if (how.endsWith("!")) throw new Error(`${name} failed`);
  };
  const controller = createTopicContinuation({
    readRunningRun: async () => { log.push(["read"]); const run = next("runs", null); if (run === "!") throw new Error("read failed"); return run ?? undefined; },
    stopAndWait: async (runId) => { log.push(["stop", runId]); await play(next("stops", "ok"), "stop"); },
    submit: async (messages) => { log.push(["submit", messages]); await play(next("submits", "ok"), "submit"); },
    failed: async (ids, error) => { log.push(["failed", ids, error.message]); await play(next("fails", "ok"), "failed"); },
  });
  const lines = [];
  for (const step of steps) {
    if (step.op === "receive") log.push(["received", controller.receive(step.id, async () => { await play(step.how, step.id); return step.id.toUpperCase(); })]);
    else if (step.op === "cancel") controller.cancel();
    else if (step.op === "settled") void controller.settled().then(() => log.push(["settled", "ok"]), (error) => log.push(["settled", error.message]));
    else for (const resolve of (gates[step.gate] ?? []).splice(0)) resolve();
    await flush();
    lines.push(log);
    log = [];
  }
  rows.push({ kind: "continuation", script, steps, lines });
}

// topicHistory.ts. A page is a list of messages: an id, or an id with fields; `{ bulk }` stands for so many
// messages n0, n1, ... `hydrate.order` is the order in which the hydrations end.
const history = await import(`${BOTS}/topicHistory.ts`);
const message = (it) => ({ chatId: "chat", threadId: "thread", senderId: "user", senderType: "user", text: "text", createdAt: 1, kind: "text", ...(typeof it === "string" ? { id: it } : it) });
const REQUEST = { chatId: "chat", threadId: "thread", rootMessageId: "root", messageId: "now" };
const read = async (request, pages, more = {}) => {
  const { root, endless, hydrate } = more;
  const calls = [];
  const reader = {
    list: async (page) => {
      calls.push(["list", page ?? null]);
      const at = page ? Number(page.slice(1)) : 0;
      if (pages[at] === "!") throw new history.TopicHistoryPermissionError("no access");
      const listed = (pages[at] ?? []).flatMap((it) => (it.bulk ? Array.from({ length: it.bulk }, (_, n) => `n${n}`) : [it])).map(message);
      return present({ messages: listed, next: at + 1 < pages.length || endless ? `p${at + 1}` : more.last });
    },
    get: async (id) => { calls.push(["get", id]); return message(root ?? id); },
  };
  if (hydrate) {
    const turns = new Map(hydrate.order.map((id) => { let done; const promise = new Promise((resolve) => (done = resolve)); return [id, { promise, done }]; }));
    reader.hydrate = async (it) => { await turns.get(it.id).promise; if (hydrate.fails?.includes(it.id)) throw new Error(`${it.id} failed`); return { ...it, text: `full ${it.id}` }; };
    void (async () => { for (const id of hydrate.order) { await flush(); await flush(); turns.get(id).done(); } })();
  }
  const row = { kind: "history", request, pages, ...more };
  try {
    const batch = await history.readTopicHistory(request, reader);
    row.answer = { messages: batch.messages.map((it) => [it.id, it.text, it.senderType]), checkpoint: batch.checkpoint, hasGap: batch.hasGap };
  } catch (error) {
    row.error = error.message;
    row.isPermission = error instanceof history.TopicHistoryPermissionError;
  }
  row.calls = calls;
  rows.push(row);
};
const from = (fields) => ({ ...REQUEST, ...fields });
await read(from({ messageId: "root" }), [["root"]]);
await read(from({ messageId: "root" }), ["!"]);
await read(from({ messageId: "root", checkpoint: "old" }), [["root", "x", "old"]]);
await read(from({ messageId: "root", checkpoint: "" }), [["root"]]);
await read(from({ checkpoint: "old" }), [["later", "now", "b"], ["b", "a", "old", "older"], ["never"]]);
await read(from({}), [["now", "c", { id: "b", deleted: true }], [{ id: "a", senderType: "app" }, "root"]]);
await read(from({}), [["now", "root"]], { root: { id: "root", senderType: "app" } });
await read(from({}), [["now", "a"]], { root: { id: "root", deleted: true } });
await read(from({}), [["now", "a"]], { root: { id: "now" } });
await read(from({}), [["now", "a"]], { root: { id: "root", threadId: "other" } });
await read(from({}), [["now", { bulk: 200 }]]);
await read(from({}), [["now", { bulk: 201 }]]);
await read(from({ checkpoint: "old" }), [["now", { bulk: 200 }, "old"]]);
await read(from({ checkpoint: "old" }), [["now", { bulk: 201 }, "old"]]);
await read(from({}), [["now", { id: "a", chatId: "other" }]]);
await read(from({}), [[{ id: "later", threadId: "other" }, "now"]]);
await read(from({}), [["a", "b"]]);
await read(from({}), [[]]);
await read(from({ checkpoint: "old" }), [["now", "a"]]);
await read(from({}), [["now", "a"], [], "!"]);
await read(from({}), [["now", "a"]], { last: "" });
await read(from({}), [["now"], ["a"], ["b"], ["c"], ["d"], ["e"], ["f"], ["g"], ["h"]]);
await read(from({}), [["now"], ["a"], ["b"], ["c"], ["d"], ["e"], ["f"], ["g"]]);
await read(from({ checkpoint: "g" }), [["now"], ["a"], ["b"], ["c"], ["d"], ["e"], ["f"], ["g"]], { endless: true });
await read(from({}), [["a"], ["b"]], { endless: true });
const CARD = { id: "card", senderType: "app", controlCard: true };
await read(from({}), [["now", { id: "echo", senderType: "app", parentId: "card" }, { id: "reply", parentId: "card" }, { id: "app", senderType: "app", parentId: "reply" }, CARD, { id: "user-card", controlCard: true }, { id: "on-user-card", senderType: "app", parentId: "user-card" }]]);
await read(from({ checkpoint: "card" }), [["now", { id: "echo", senderType: "app", parentId: "card" }, CARD]]);
await read(from({ checkpoint: "old" }), [["now", "c", "b", "a", "old"]], { hydrate: { order: ["a", "b", "c"] } });
await read(from({ checkpoint: "old" }), [["now", "c", "b", "a", "old"]], { hydrate: { order: ["c", "a", "b"] } });
await read(from({ checkpoint: "old" }), [["now", "c", "b", "a", "old"]], { hydrate: { order: ["a", "b", "c"], fails: ["b", "c"] } });
await read(from({ checkpoint: "old" }), [["now", "c", "b", "a", "old"]], { hydrate: { order: ["c", "b", "a"], fails: ["a", "c"] } });
await read(from({ checkpoint: "old" }), [["now", "c", "b", "a", "old"]], { hydrate: { order: ["b", "c", "a"], fails: ["a", "b", "c"] } });
await read(from({}), [["now", "a"]], { hydrate: { order: ["a", "root"] } });

// topicPreparationState.ts: after every step both topics are asked for their snapshots.
const { createTopicPreparationState } = await import(`${BOTS}/topicPreparationState.ts`);
const put = (key, id, fields = {}) => ({ op: "add", key, message: { text: fields.text ?? `text of ${id}`, ...(fields.contentParts ? { contentParts: fields.contentParts } : {}), actor: present({ provider: "telegram", botId: "bot", providerUserId: "member", chatType: "group", providerMessageId: id, displayName: fields.displayName }) } });
const wait = (key, waiting) => ({ op: "wait", key, waiting });
const set = (key, ids, status, error) => present({ op: "update", key, ids, status, error });
const retry = (key, id) => ({ op: "retry", key, id });
const remove = (key, ids) => ({ op: "remove", key, ids });
for (const steps of [
  [put("a", "1", { displayName: "Name", contentParts: [] }), put("a", "2", { displayName: "" }), put("b", "1"), set("a", ["1"], "failed", "broken"), retry("a", "1"), retry("a", "2"), retry("b", "1"), retry("c", "1")],
  [wait("a", true), put("a", "1"), put("b", "1"), wait("a", false), put("a", "2"), wait("a", true), wait("a", false)],
  [put("a", "1"), put("a", "2"), set("a", ["1"], "failed", "broken"), wait("a", true), wait("a", false), set("a", ["1", "9"], "preparing"), set("c", ["1"], "failed")],
  [put("a", "1"), put("a", "2"), set("a", ["1"], "failed", ""), put("a", "1", { text: "again" }), retry("a", "1")],
  [put("a", undefined), put("a", "")],
  [wait("a", true), put("a", "1"), put("a", "2"), remove("a", ["1", "9"]), remove("a", ["2"]), put("a", "3"), remove("c", ["1"])],
  [wait("a", true), wait("b", true), put("a", "1"), put("b", "1"), { op: "clear", key: "a" }, put("a", "2"), put("b", "2")],
  [wait("a", true), wait("b", true), put("a", "1"), put("b", "1"), { op: "clear" }, put("a", "2"), put("b", "2")],
  [wait("a", true), put("a", "1"), { op: "clear", key: "" }, put("a", "2")],
]) {
  const state = createTopicPreparationState();
  const answers = [];
  for (const step of steps) {
    let answer = null;
    try {
      if (step.op === "add") state.add(step.key, step.message);
      else if (step.op === "wait") state.setWaitingStop(step.key, step.waiting);
      else if (step.op === "update") state.update(step.key, step.ids, step.status, step.error);
      else if (step.op === "retry") answer = state.retry(step.key, step.id)?.text ?? null;
      else if (step.op === "remove") state.remove(step.key, step.ids);
      else state.clear(step.key);
    } catch (error) {
      answer = { error: error.message };
    }
    answers.push({ answer, a: state.snapshot("a"), b: state.snapshot("b") });
  }
  rows.push({ kind: "preparation", steps, answers });
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(4, all.length - 1)]).slice(0, 1100));
  }
  for (const row of rows.filter((it) => it.kind === "continuation").slice(19)) console.log(ascii(row.lines));
  for (const row of rows.filter((it) => it.kind === "history" && it.hydrate)) console.log(ascii(row.error ?? row.answer));
  console.log("rejections nobody handled:", unhandled.length, "rows that name the machine:", rows.filter((it) => /\/home|media|NVMe/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

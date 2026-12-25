// Rows of the original for the nine files of group G, all below bots/: commandParser.ts,
// groupAdminAttention.ts, groupDeliveryThrottle.ts, groupQueueCard.ts, groupReply.ts,
// groupSessions.ts, modelSelectionHelpers.ts, providers/groupInputReaction.ts, taskStreamHub.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_g_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_g_probe.mjs record
//
// Every id and text is invented. A field that is absent in a row is `undefined` in the original.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const BOTS = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/bots";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./group_g_probe.out", import.meta.url);

// commandParser.ts
const { parseBotCommand } = await import(`${BOTS}/commandParser.ts`);
const NAMES = [
  "leave", "history", "queue-cancel", "enable", "disable", "bind", "help", "\u5e2e\u52a9", "cancel", "\u53d6\u6d88", "status", "\u72b6\u6001", "new", "clear", "\u65b0\u5efa",
  "reconnect", "\u91cd\u8fde", "workspace", "project", "\u9879\u76ee", "model", "\u6a21\u578b", "mode", "\u6a21\u5f0f", "thoughtlevel", "thought_level", "thought-level", "think", "\u601d\u8003",
  "task", "reply", "\u56de\u590d", "stop", "\u505c\u6b62", "permission", "elicitation", "answer", "\u56de\u7b54", "approve", "deny", "wat", "",
];
const TEXTS = [];
for (const name of NAMES) for (const rest of ["", " ", " x", "  Two  Words  "]) TEXTS.push(`/${name}${rest}`);
for (const rest of ["on", "off", "ON", "on off", " on "]) TEXTS.push(`/history ${rest}`);
for (const rest of ["provider 1", "provider", "provider  a b ", "provider\t1", "Provider 1", "providers 1", "model 1", "model", "model  a ", "model\u00a01", "model provider 1", "provider model 1"]) TEXTS.push(`/model ${rest}`, `/\u6a21\u578b ${rest}`);
for (const rest of ["submit", "SUBMIT", "done", "Done ", "\u5b8c\u6210", "\u63d0\u4ea4", "submit now", "submit."]) TEXTS.push(`/answer ${rest}`, `/elicitation ${rest}`, `/\u56de\u7b54 ${rest}`);
for (const rest of ["a b", "a  b", "a\tb c", "a\u3000b", "a", "a\u0085b", "a\nb"]) TEXTS.push(`/approve ${rest}`);
TEXTS.push(
  "hello", " hello ", "0", " 0 ", "0\u3000", "00", "0.", "", "  ", "/", "//help", "/ help", " /help ", "\ufeff/help", "\u0085/help", "\u200b/help", "/help\u00a0x", "/help\u0085x", "/help\u200b", "/help\ufeff", "/HELP", "/Help x", "/thoughtLevel medium",
  "/\u0130", "/\u0391\u03a3", "/\u0391\u03a3.", "/\u03a3", "/STRASSE\u1e9e", "/a\u2003b", "/a\u2028b", "/a\u180eb", "hello\n/help", "/bind\ncode\nmore", "/bind  code", "/x\u00e9\u00e8", "/\u00c9 x", "a/help", "/constructor", "/__proto__ x",
);
for (const text of TEXTS) rows.push({ kind: "command", text, answer: parseBotCommand(text) });

// groupAdminAttention.ts
const attention = await import(`${BOTS}/groupAdminAttention.ts`);
const actor = { botId: "bot", provider: "telegram", providerUserId: "member", chatType: "group", chatId: "chat", threadId: "topic" };
const change = (extra) => Object.fromEntries(Object.entries({ ...actor, ...extra }).filter(([, it]) => it !== undefined));
const m = (reason, extra = {}, owner = "owner") => ({ op: "mention", actor: change(extra), owner: owner ?? undefined, reason });
const c = (reason, extra = {}, owner = "owner") => ({ op: "clear", actor: change(extra), owner: owner ?? undefined, reason });
for (const steps of [
  [m("model"), m("model", { providerUserId: "other" }), c("model"), m("model")],
  [m("approval:1"), m("approval:2"), m("approval:1", { threadId: "other" }), m("approval:1", {}, "new"), m("approval:1")],
  [m("model", { chatType: "private" }), m("model", {}, null), m("model", {}, ""), m("model", { chatId: undefined }), m("model", { chatId: "" }), m("model")],
  [m("model", { threadId: undefined }), m("model", { threadId: undefined }), m("model", { threadId: "" }), m("model")],
  [m("model"), m("permission:1"), m("plan:1"), m("permissions"), m("planner"), c(undefined), m("model"), m("permission:1"), m("plan:1"), m("permissions"), m("planner")],
  [m("model"), m("permission:1"), c("permission:1"), m("model"), m("permission:1")],
  [m("model"), m("permission:1"), c(""), m("model"), m("permission:1")],
  [m("model"), c("mode"), m("model"), c("model", { threadId: "other" }), m("model"), c("model", {}, "new"), m("model"), c("model", {}, null), m("model"), c("model", {}, ""), m("model")],
  [m("model"), m("permission:1"), { op: "clear" }, m("model"), m("permission:1")],
  [m("model"), c(undefined, { chatType: "private" }), m("model")],
  [m(""), m(""), c(""), m("")],
  [m("a", { botId: "b\"ot" }), m("a", { botId: "b\"ot" }), m("a", { chatId: "\u00e9\n" }), m("a", { chatId: "\u00e9\n" })],
  [m("x", {}, "own"), m("er:x", {}, "own"), m("x", { threadId: "a\",\"b" }), m("x", { threadId: "a" }, "b\",\"owner")],
  [m("first"), m("second"), { op: "fill", count: 998 }, m("first"), m("second"), { op: "fill-more", count: 1 }, m("second"), m("first"), m("second")],
]) {
  const notices = attention.createGroupAdminAttention();
  const answers = [];
  for (const step of steps) {
    if (step.op === "mention") answers.push(notices.mention(step.actor, step.owner, step.reason) ?? null);
    else if (step.op === "clear") answers.push(notices.clear(step.actor, step.owner, step.reason) ?? null);
    else {
      for (let at = 0; at < step.count; at += 1) notices.mention(actor, "owner", `${step.op}:${at}`);
      answers.push(null);
    }
  }
  rows.push({ kind: "attention", steps, answers });
}
for (const texts of [[], ["one"], ["one", "two"], ["", "x\ny", ""]]) {
  const error = new attention.BotReplyError(texts.map((text) => ({ botId: "bot", provider: "telegram", providerUserId: "member", text })));
  rows.push({ kind: "reply-error", texts, message: error.message, name: error.name, isError: error instanceof Error });
}
{
  const error = new attention.BotAdminRequiredError("model", "no model");
  rows.push({ kind: "admin-error", reason: error.reason, message: error.message, name: error.name });
}

// groupDeliveryThrottle.ts: a step's `at` is the clock at its call, `after` the clock after its wait.
const { createGroupDeliveryThrottle } = await import(`${BOTS}/groupDeliveryThrottle.ts`);
const realNow = Date.now;
const realTimeout = globalThis.setTimeout;
const s = (key, at, after = at) => ({ key, at, after });
for (const steps of [
  [s("a", 1000), s("a", 1000), s("a", 1000), s("b", 1000), s("a", 1000)],
  [s("a", 1000), s("a", 1249), s("a", 1250), s("a", 1750), s("a", 5000)],
  [s("a", 1000), s("a", 1000, 1250), s("a", 1250, 1500), s("a", 1500, 1750), s("a", 2001)],
  [s("a", 1000), s("a", 1000, 1499), s("a", 100), s("a", 100)],
  [s("a", 1000), s("a", 1000, 1500), s("a", 100), s("a", 100)],
  [s("a", 1000), s("a", 1000, 9000), s("a", 100), s("a", 100)],
  [s("a", 1000), s("a", 900), s("a", 0)],
  [s("", 0), s("", 0), s("", 1)],
]) {
  const wait = createGroupDeliveryThrottle();
  const waits = [];
  for (const step of steps) {
    let calls = 0;
    let waited = null;
    Date.now = () => (calls++ === 0 ? step.at : step.after);
    globalThis.setTimeout = (resolve, ms) => {
      waited = ms;
      queueMicrotask(resolve);
    };
    await wait(step.key);
    waits.push(waited);
  }
  Date.now = realNow;
  globalThis.setTimeout = realTimeout;
  rows.push({ kind: "throttle", steps, waits });
}
process.removeAllListeners("warning");
for (const ms of [2147483647, 2147483648]) {
  let fired = false;
  const timer = setTimeout(() => {
    fired = true;
  }, ms);
  await new Promise((resolve) => setTimeout(resolve, 200));
  clearTimeout(timer);
  rows.push({ kind: "timer-limit", ms, firedWithin200: fired });
}

// groupQueueCard.ts: a step is [method, key, value]; `fail` names the calls (counted from 0) of a
// dependency that are rejected; `together` starts every step before the first is awaited.
const { createGroupQueueCardSync } = await import(`${BOTS}/groupQueueCard.ts`);
const STATES = ["waiting", "working", "done", "failed", "stopped", "cancelled", "discarded"];
const card = async (saved, steps, fail = {}, together = false) => {
  const store = structuredClone(saved);
  const calls = [];
  const counts = { read: 0, mutate: 0, render: 0 };
  const enter = (name, ...rest) => {
    calls.push([name, ...rest]);
    if (fail[name]?.includes(counts[name]++)) throw new Error(`${name} failed`);
  };
  const sync = createGroupQueueCardSync({
    read: async (key) => { enter("read", key); return store[key]; },
    mutate: async (key, update) => { enter("mutate", key); return store[key] ? (store[key] = update(store[key])) : undefined; },
    render: async (key, messageId, status) => { enter("render", key, messageId, status); },
  });
  const run = ([method, key, value]) => sync[method](key, value).then(() => "ok", (error) => error.message);
  const answers = [];
  if (together) answers.push(...(await Promise.all(steps.map(run))));
  else for (const step of steps) answers.push(await run(step));
  rows.push({ kind: "queue-card", saved, steps, fail, together, calls, answers, store });
};
const W = { a: { status: "waiting" } };
for (const from of STATES) for (const to of STATES) await card({ a: { status: from, cardMessageId: "card", cardStatus: from } }, [["update", "a", to]]);
for (const together of [false, true]) {
  await card(W, [["attach", "a", "card"], ["update", "a", "working"], ["update", "a", "done"]], {}, together);
  await card(W, [["update", "a", "working"], ["update", "a", "done"], ["update", "a", "waiting"], ["attach", "a", "late"], ["update", "a", "done"]], {}, together);
  await card(W, [["attach", "a", "card"], ["update", "a", "working"], ["update", "a", "done"]], { render: [0] }, together);
  await card(W, [["attach", "a", "card"], ["update", "a", "working"], ["update", "a", "done"]], { mutate: [1] }, together);
  await card(W, [["attach", "a", "card"], ["update", "a", "working"], ["update", "a", "done"]], { mutate: [2] }, together);
  await card(W, [["attach", "a", "card"], ["update", "a", "working"], ["update", "a", "done"]], { read: [1] }, together);
}
await card({}, [["update", "a", "done"], ["attach", "a", "card"]]);
await card({ a: { status: "working", cardMessageId: "saved", cardStatus: "waiting" } }, [["update", "a", "done"], ["update", "a", "done"]]);
await card({ a: { status: "working", cardMessageId: "saved" } }, [["update", "a", "waiting"]]);
await card({ a: { status: "working", cardMessageId: "" } }, [["update", "a", "done"]]);
await card({ a: { status: "cancelled", interruptionReason: "newMessage", cardMessageId: "saved", cardStatus: "working" } }, [["update", "a", "done"]]);
await card(W, [["attach", "a", ""], ["update", "a", "done"]]);
await card({ a: { status: "waiting" }, b: { status: "done" } }, [["attach", "b", "two"], ["attach", "a", "one"], ["update", "a", "failed"], ["attach", "a", "three"]]);

// groupReply.ts
const { getUnavailableReplyFallback } = await import(`${BOTS}/groupReply.ts`);
const present = (fields) => Object.fromEntries(Object.entries(fields).filter(([, it]) => it !== undefined));
for (const replyToMessageId of [undefined, "", "m1", "root"])
  for (const threadId of [undefined, "", "thread"])
    for (const rootMessageId of [undefined, "", "root"]) {
      const target = present({ replyToMessageId, threadId, rootMessageId });
      rows.push({ kind: "reply", target, answer: getUnavailableReplyFallback(target) });
    }

// groupSessions.ts
const sessions = await import(`${BOTS}/groupSessions.ts`);
const told = (run) => {
  try {
    return { answer: run() };
  } catch (error) {
    return { error: error.message };
  }
};
for (const chatType of ["private", "group"])
  for (const chatId of [undefined, "", " \u3000", " chat ", "ch\"at\u00e9"])
    for (const [threadId, conversationThreadId] of [[undefined, undefined], ["t", undefined], [" t ", undefined], [" ", undefined], ["t", null], ["t", ""], ["t", " other "], [undefined, "other"]]) {
      const target = present({ botId: " bot ", chatType, chatId, threadId, conversationThreadId });
      rows.push({ kind: "conversation-key", actor: target, ...told(() => sessions.getBotConversationKey(target)) });
    }
for (const group of [undefined, { chatId: "chat" }, { chatId: "chat", threadId: "t" }, { chatId: "chat", threadId: " " }, { chatId: " " }])
  rows.push({ kind: "state-key", botId: "bot", group: group ?? null, ...told(() => sessions.getBotStateKey(present({ botId: "bot", group }))) });
for (const command of ["help", "status", "message", "answer", "new", "workspace", "mode", "approve", "stop", "task", "reply", "", "HELP", " help", "topic.leave"])
  rows.push({ kind: "owner-command", command, answer: sessions.isGroupOwnerCommand(command) });
for (const actorId of ["owner", "starter", "other"])
  for (const initiatorId of [undefined, "starter", "owner"])
    for (const isPlan of [false, true])
      rows.push({ kind: "can-answer", actorId, ownerId: "owner", initiatorId, isPlan, answer: sessions.canAnswerGroupQuestion(actorId, "owner", initiatorId, isPlan) });

// modelSelectionHelpers.ts
const models = await import(`${BOTS}/modelSelectionHelpers.ts`);
for (const model of [undefined, "", "default", "Default", " default", "m1"]) rows.push({ kind: "task-model", model, answer: models.resolveTaskModel(model) ?? null });
rows.push({ kind: "native-provider", provider: "glm", answer: models.getNativeModelProviderId("glm") });

// providers/groupInputReaction.ts: a step is [key, state].
const { createGroupInputReactionUpdater } = await import(`${BOTS}/providers/groupInputReaction.ts`);
const REACTIONS = ["waiting", "working", "done", "failed", "cancelled"];
const reaction = async (steps, fail = [], together = false) => {
  const calls = [];
  const update = createGroupInputReactionUpdater(async (key, state) => {
    calls.push([key, state]);
    if (fail.includes(calls.length - 1)) throw new Error("apply failed");
  });
  const run = ([key, state]) => update(key, state).then(() => "ok", (error) => error.message);
  const answers = [];
  if (together) answers.push(...(await Promise.all(steps.map(run))));
  else for (const step of steps) answers.push(await run(step));
  rows.push({ kind: "reaction", steps, fail, together, calls, answers });
};
for (const from of REACTIONS) for (const to of REACTIONS) await reaction([["a", from], ["a", to]]);
for (const together of [false, true]) {
  await reaction([["a", "working"], ["a", "waiting"], ["a", "done"], ["a", "working"], ["a", "done"]], [], together);
  await reaction([["a", "waiting"], ["b", "working"], ["a", "cancelled"], ["a", "working"], ["b", "failed"]], [], together);
  await reaction([["a", "done"], ["a", "waiting"], ["a", "done"], ["a", "done"]], [0], together);
  await reaction([["a", "waiting"], ["a", "working"], ["a", "working"], ["a", "failed"]], [0, 1], together);
}

// taskStreamHub.ts: a listener is named by its function; "bad" throws, "rejects" rejects.
const { createBotTaskStreamHub } = await import(`${BOTS}/taskStreamHub.ts`);
const add = (task, target, listener) => ({ op: "add", task, target, listener });
const emit = (source, event) => ({ op: "emit", source, event });
const drop = (handle) => ({ op: "dispose", handle });
const END = { op: "dispose-hub" };
for (const steps of [
  [add("t", "a", "one"), add("t", "b", "two"), emit(0, 1), drop(0), emit(0, 2), drop(1), emit(0, 3)],
  [add("t", "a", "bad"), add("t", "b", "rejects"), add("t", "c", "three"), emit(0, 1), emit(0, 2)],
  [add("t", "a", "one"), add("u", "a", "two"), drop(0), emit(0, 1), emit(1, 2)],
  [add("t", "a", "one"), add("t", "a", "two"), emit(0, 1), drop(0), emit(0, 2), drop(1), emit(0, 3)],
  [add("t", "a", "one"), add("t", "a", "one"), emit(0, 1), drop(0), emit(0, 2), drop(1)],
  [add("t", "a", "one"), add("t", "b", "two"), drop(0), add("t", "a", "one"), drop(0), emit(0, 1)],
  [add("t", "a", "one"), drop(0), drop(0), add("t", "a", "one"), emit(0, 1), emit(1, 2), drop(0), emit(1, 3), drop(1)],
  [add("t", "a", "one"), add("u", "b", "two"), add("v", "c", "three"), END, emit(0, 1), drop(0), drop(1), END, add("t", "a", "one"), emit(3, 2), drop(0), emit(3, 3)],
  [add("t", "a", "one"), add("t", "b", "two"), add("t", "a", "three"), emit(0, 1)],
  [{ ...add("t", "a", "one"), fires: 9 }, emit(0, 1)],
  [END, emit(0, 1)],
]) {
  const hub = createBotTaskStreamHub();
  const log = [];
  const sources = [];
  const handles = [];
  const listeners = {};
  const listenerOf = (name) =>
    (listeners[name] ??= (event) => {
      log.push(["got", name, event]);
      if (name === "bad") throw new Error("failed");
      return name === "rejects" ? Promise.reject(new Error("failed")) : undefined;
    });
  const answers = [];
  for (const step of steps) {
    if (step.op === "add")
      handles.push(
        hub.add(step.task, step.target, (listener) => {
          const at = sources.push(listener) - 1;
          log.push(["subscribed", at]);
          if (step.fires !== undefined) void listener(step.fires);
          return { dispose: () => log.push(["stopped", at]) };
        }, listenerOf(step.listener)),
      );
    else if (step.op === "emit") await sources[step.source]?.(step.event);
    else if (step.op === "dispose") handles[step.handle].dispose();
    else hub.dispose();
    answers.push(log.splice(0));
  }
  rows.push({ kind: "hub", steps, answers });
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(3, all.length - 1)]).slice(0, 700));
  }
  console.log("rows that name the machine:", rows.filter((it) => /\/home|media|NVMe/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

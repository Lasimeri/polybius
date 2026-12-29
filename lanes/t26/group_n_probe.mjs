// Rows of the original for bots/groupResultDelivery.ts and git/commitMessageFileScope.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_n_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_n_probe.mjs record
//
// Nothing is sent and nothing is stored: every port is a double. Every id, text and path is
// invented. The time stands still but for a delay, which moves it by its own length. The working
// directory is "/cwd". A field that is absent in a row is `undefined` in the original.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const mode = process.argv[2];
const out = new URL("./group_n_probe.out", import.meta.url);
const rows = [{ kind: "meta", node: process.version }];

const START = 1_700_000_000_000;
let now = START;
Date.now = () => now;
process.cwd = () => "/cwd";

// groupResultDelivery.ts. `send`, `authorized` and `write` script the calls one after the other, the
// last entry for good. A send is "ok", { id } or a refusal { message, rejected, unavailable, after };
// a write is "ok" or "!". `log` holds every call with what it was given.
const { createGroupResultDelivery } = await import(`${SRC}/bots/groupResultDelivery.ts`);
const result = (fields = {}) => ({ id: "d1", taskId: "t1", text: "new", status: "pending", updatedAt: 1, ...fields });
const refusal = (fields = {}) => ({ message: "refused", rejected: true, ...fields });
const number = (it) => (typeof it === "string" ? Number(it) : it);
const TOPIC = { threadId: "th", rootMessageId: "root", replyToMessageId: "m" };

function ports(script, log) {
  const at = {};
  const next = (list) => {
    const entries = script[list] ?? ["ok"];
    at[list] = (at[list] ?? 0) + 1;
    return entries[Math.min(at[list], entries.length) - 1];
  };
  return {
    read: async (id) => {
      log.push(["read", id]);
      if (script.read === "!") throw new Error("read failed");
      return script.saved;
    },
    write: async (it) => {
      log.push(["write", it]);
      if (next("write") === "!") throw new Error("write failed");
    },
    authorized: async (it) => {
      log.push(["authorized", it]);
      const answer = next("authorized");
      if (answer === "!") throw new Error("authorized failed");
      return answer === "ok";
    },
    send: async (it) => {
      log.push(["send", it]);
      const answer = next("send");
      if (answer === "ok") return undefined;
      if (answer.id !== undefined) return { providerMessageId: answer.id };
      if (answer.thrown !== undefined) throw answer.thrown;
      throw Object.assign(new Error(answer.message), {
        ...(answer.rejected === undefined ? {} : { deliveryRejected: answer.rejected }),
        ...(answer.unavailable === undefined ? {} : { deliveryReplyUnavailable: answer.unavailable }),
        ...(answer.after === undefined ? {} : { retryAfterMs: number(answer.after) }),
      });
    },
    delay: async (ms) => {
      log.push(["delay", ms]);
      now += Math.trunc(ms);
    },
    ...(script.settled === "none"
      ? {}
      : {
          onSettled: async () => {
            log.push(["settled"]);
            if (script.settled === "!") throw new Error("settled failed");
          },
        }),
  };
}

const saved = (status, fields = {}) => result({ text: "saved", status, updatedAt: 2, ...fields });
const after = (it) => ({ send: [refusal({ after: it }), "ok"] });
const deliveries = [
  [{}, result()],
  [{ send: [{ id: "p1" }] }, result({ lastError: "old", providerMessageId: "p0" })],
  [{ send: [{ id: "" }] }, result()],
  [{ settled: "none" }, result()],
  ...["pending", "sent", "failed", "unknown", "invalidated"].flatMap((status) => [
    [{ saved: saved(status) }, result(), false],
    [{ saved: saved(status, { lastError: "old" }) }, result(), true],
  ]),
  [{}, result(), true],
  [{ authorized: ["no"] }, result({ lastError: "old" })],
  [{ authorized: ["!"] }, result()],
  [{ send: [refusal()] }, result()],
  [{ send: [refusal({ rejected: undefined })] }, result()],
  [{ send: [refusal({ rejected: false, unavailable: true, after: 300 })] }, result({ replyToMessageId: "m" })],
  [{ send: [refusal({ message: "" })] }, result()],
  [{ send: [refusal({ unavailable: true })] }, result()],
  [{ send: [refusal({ unavailable: true }), "ok"] }, result({ replyToMessageId: "m" })],
  [{ send: [refusal({ unavailable: true })] }, result({ replyToMessageId: "m" })],
  [{ send: [refusal({ unavailable: true }), { id: "p1" }] }, result(TOPIC)],
  [{ send: [refusal({ unavailable: true })] }, result(TOPIC)],
  [{ send: [refusal({ unavailable: true })] }, result({ threadId: "th", replyToMessageId: "m" })],
  [{ send: [refusal({ unavailable: true }), "ok"], authorized: ["ok", "no"] }, result(TOPIC)],
  [{ send: [refusal({ unavailable: true, after: 400 })] }, result(TOPIC)],
  [{ send: [refusal({ unavailable: true, after: 400 }), refusal({ after: 500 }), "ok"] }, result(TOPIC)],
  ...[0, -5, 100, 249, 250, 333.3, 1000, 30000, 30001, "NaN", "Infinity", "-Infinity"].map((it) => [after(it), result()]),
  [{ send: [refusal({ after: 200 })] }, result()],
  [{ send: [refusal({ after: 20000 })] }, result()],
  [{ send: [refusal({ after: 300 }), refusal({ rejected: undefined, after: 300 })] }, result()],
  [{ send: [refusal({ after: 300 })], authorized: ["ok", "no"] }, result()],
  [{ write: ["!"] }, result()],
  [{ write: ["!"], authorized: ["no"] }, result()],
  [{ write: ["ok", "!", "ok"] }, result()],
  [{ write: ["ok", "!"] }, result()],
  [{ write: ["ok", "!"], send: [refusal({ after: 300 })] }, result()],
  [{ write: ["ok", "ok", "!"], send: [refusal({ after: 300 })] }, result()],
  [{ read: "!" }, result()],
  [{ settled: "!" }, result()],
  [{ settled: "!", read: "!" }, result()],
  [{ settled: "!", saved: saved("sent") }, result()],
];
async function delivery([script, given, retry]) {
  now = START;
  const log = [];
  const deliver = createGroupResultDelivery(ports(script, log));
  const error = await deliver(given, retry).then(() => null, (it) => it.message);
  return { kind: "delivery", script, given, retry: retry ?? false, log, error, inFlight: deliver.isInFlight(given.id) };
}

// A thrown value that is no Error: the port's type has no such case.
async function thrown(value) {
  now = START;
  const log = [];
  const deliver = createGroupResultDelivery(ports({ send: [{ thrown: value }] }, log));
  await deliver(result());
  return { kind: "difference", what: "send throws no Error", value, lastError: log.at(-2)[1].lastError };
}

// Two callers. The send waits at a gate; `during` is what is seen while it waits.
async function joined(second, settles) {
  now = START;
  const log = [];
  const doubles = ports({ settled: settles }, log);
  let open;
  const gate = new Promise((resolve) => (open = resolve));
  const reached = new Promise((resolve) => {
    const send = doubles.send;
    doubles.send = async (it) => {
      const answer = await send(it);
      resolve();
      await gate;
      return answer;
    };
  });
  let inFlightAtSettled;
  const onSettled = doubles.onSettled;
  doubles.onSettled = async () => {
    inFlightAtSettled ??= deliver.isInFlight("d1");
    await onSettled();
  };
  const deliver = createGroupResultDelivery(doubles);
  const first = deliver(result());
  await reached;
  const other = deliver(second, true);
  const during = {
    samePromise: first === other,
    inFlight: deliver.isInFlight("d1"),
    projected: deliver.project(saved("unknown")).status,
    projectedOther: deliver.project(saved("unknown", { id: "d9" })).status,
  };
  open();
  const outcome = (it) => it.then(() => null, (error) => error.message);
  const errors = [await outcome(first), await outcome(other)];
  return {
    kind: "joined", second, settled: settles ?? "ok", during, errors, inFlightAtSettled,
    sends: log.filter(([name]) => name === "send").map(([, it]) => it.id),
    projectedAfter: deliver.project(saved("unknown")).status,
  };
}

// commitMessageFileScope.ts. Each file of the `files` row has one of its three paths set to a name of
// interest; `kept` holds the numbers of the files that stay.
const { filterCommitMessageFilesByCurrentSession } = await import(`${SRC}/git/commitMessageFileScope.ts`);
const names = [
  "a.ts", "src/a.ts", "pkg/a.ts", "pkg/src/a.ts", "pkg/pkg/a.ts", "./a.ts", "/a.ts", "a.ts/", " a.ts ", "src\\a.ts",
  "repo/pkg/a.ts", "/repo/pkg/a.ts", "../a.ts", "..a.ts", "other/b.ts", "", ".", "pkg", "pkg/.", "cwd/a.ts",
  "pkg/../a.ts", "\u0085a.ts", "deep/pkg/a.ts",
];
const files = names.map((name, at) => ["path", "repoRelativePath", "workspaceRelativePath"].map((_, place) => (at % 3 === place ? name : "zz")));
const change = ([path, repoRelativePath, workspaceRelativePath]) => ({ path, repoRelativePath, workspaceRelativePath });
const places = {
  nested: { workspacePath: "/repo/pkg", repoRoot: "/repo", workspaceInRepoPath: "pkg" },
  root: { workspacePath: "/repo", repoRoot: "/repo", workspaceInRepoPath: "" },
  dot: { workspacePath: "/repo", repoRoot: "/repo/", workspaceInRepoPath: "." },
  slashes: { workspacePath: "/repo/pkg/", repoRoot: "/repo", workspaceInRepoPath: "./pkg//" },
  backslash: { workspacePath: "/repo/deep/pkg", repoRoot: "/repo", workspaceInRepoPath: "deep\\pkg" },
  relative: { workspacePath: "pkg", repoRoot: "", workspaceInRepoPath: "pkg" },
};
const sessions = [
  undefined, [], [""], ["  ", "\ufeff\u00a0"], ["a.ts"], [" a.ts "], ["\ufeffa.ts\u00a0"], ["\u0085a.ts"], ["./a.ts"], ["././a.ts"], ["a.ts//"],
  ["src\\a.ts"], ["\\a.ts"], ["pkg/a.ts"], ["pkg\\a.ts"], ["pkg"], ["../a.ts"], ["..a.ts"], ["."], ["./"], ["/"], ["//"],
  ["/repo/a.ts"], ["/repo/pkg/a.ts"], ["/repo/pkg/src/a.ts/"], ["/repo/pkg/../a.ts"], ["/repo"], ["/repo/pkg"], ["/repo/..a.ts"],
  ["/repo/\\a.ts"], ["/repo/src\\a.ts"], ["/other/b.ts"], ["/cwd/a.ts"], ["/cwd/pkg/a.ts"], ["/a.ts"],
  ["a.ts", "", "/repo/other/b.ts"], ["none"], ["", "/"],
];
const scope = (place, paths) => ({
  kind: "scope", place, paths,
  kept: filterCommitMessageFilesByCurrentSession({
    files: files.map((it, at) => ({ ...change(it), at })), ...places[place], currentSessionFilePaths: paths,
  }).map((it) => it.at),
});

if (mode === "small") {
  rows.push(await delivery(deliveries[0]), await thrown("text"), await joined(result({ text: "second" })), scope("relative", ["/cwd/a.ts"]));
} else {
  for (const it of deliveries) rows.push(await delivery(it));
  for (const it of ["text", null, { message: "field" }]) rows.push(await thrown(it));
  rows.push(await joined(result({ text: "second" })), await joined(result(), "!"));
  rows.push({ kind: "files", files, places });
  for (const place of Object.keys(places)) for (const paths of sessions) rows.push(scope(place, paths));
}

const text = rows
  .map((row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`))
  .join("\n");
if (mode === "small") console.log(text);
else if (mode !== "record" || existsSync(out)) console.log("nothing written: the mode is no record, or the record stands");
else {
  writeFileSync(out, `${text}\n`);
  const kinds = {};
  for (const { kind } of rows) kinds[kind] = (kinds[kind] ?? 0) + 1;
  console.log(JSON.stringify(kinds));
}

// Rows of the original for two files of group F: runtime-tools/runtimeToolResolver.ts and
// zcode-agent/zcodeV4HostCommand.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_f_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_f_probe.mjs record
//
// Every path, id and text is invented. A case's own directory below target/t26/probe-scratch stands
// as ROOT, this machine's platform and processor as KEY, U+2014 as @EM@, a random id as its form.
import { chmodSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./group_f_probe.out", import.meta.url);

// runtime-tools/runtimeToolResolver.ts
const tools = await import(`${SERVICES}/runtime-tools/runtimeToolResolver.ts`);
const KEY = `${process.platform}-${process.arch}`;
const scratch = fileURLToPath(new URL("../../../target/t26/probe-scratch/runtime-tools", import.meta.url));
for (const [current, entries] of [
  [undefined, []], ["", []], [undefined, ["/a"]], ["/a:/b", []], ["/a:/b", ["/c"]], ["/a:/b:/a", ["/c", "/b"]], [":/a::/b:", ["", "/c", "/c"]], ["/a", ["/a"]], ["/a/", ["/a"]], [" ", ["b", "./b"]],
]) {
  rows.push({ kind: "path-entries", name: "prepend", current, entries, answer: tools.prependPathEntries(current, entries) });
  rows.push({ kind: "path-entries", name: "append", current, entries, answer: tools.appendPathEntries(current, entries) });
}
// A file is [path, mode]; the working directory of a case is ROOT/work.
const FULL = 0o755;
const own = (tool, name = tool) => `work/bundled-tools/KEY/${tool}/${name}`;
const packed = (tool, name = tool) => `work/packages/desktop/bundled-tools/KEY/${tool}/${name}`;
const beside = (tool, name = tool) => `desktop/bundled-tools/KEY/${tool}/${name}`;
const CASES = [
  { files: [], env: {} },
  { files: [["bin/bfs", FULL], ["bin/rg", FULL], ["bin/ugrep", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [["bin/bfs", 0o644], ["later/bfs", FULL]], env: { PATH: "ROOT/bin:ROOT/later" } },
  { files: [["bin/bfs", FULL], ["later/bfs", FULL]], env: { PATH: ":ROOT/none:ROOT/later:ROOT/bin" } },
  { files: [["bin/bfs", FULL]], env: { PATH: "" } },
  { files: [["bin/bfs/inside", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [["work/near/bfs", FULL]], env: { PATH: "near" } },
  { files: [["work/bfs", FULL]], env: { PATH: "." } },
  { files: [["work/bfs", FULL]], env: { PATH: "./sub/..//" } },
  { files: [["bin/ripgrep", FULL], ["bin/rg.exe", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [[own("bfs"), FULL], [packed("bfs"), FULL], [beside("bfs"), FULL], ["bin/bfs", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [[packed("bfs"), FULL], [beside("bfs"), FULL], ["bin/bfs", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [[beside("bfs"), FULL], ["bin/bfs", FULL]], env: { PATH: "ROOT/bin" } },
  { files: [[own("bfs"), 0o644], [packed("bfs"), FULL]], env: {} },
  { files: [[packed("bfs"), FULL], [packed("ugrep"), FULL]], env: { PATH: "ROOT/user-bin" } },
  { files: [[packed("ripgrep", "rg"), FULL]], env: { PATH: "ROOT/user-bin:ROOT/user-bin" } },
  { files: [["own/tool", FULL], ["bin/bfs", FULL]], env: { ZCODE_BFS_BINARY: "ROOT/own/tool", PATH: "ROOT/bin" } },
  { files: [["own/tool", FULL], ["bin/bfs", FULL]], env: { ZCODE_BFS_BINARY: "  ROOT/own/tool\n", PATH: "ROOT/bin" } },
  { files: [["own/tool", 0o644], ["bin/bfs", FULL]], env: { ZCODE_BFS_BINARY: "ROOT/own/tool", PATH: "ROOT/bin" } },
  { files: [["bin/bfs", FULL]], env: { ZCODE_BFS_BINARY: "ROOT/none", PATH: "ROOT/bin" } },
  { files: [["bin/bfs", FULL]], env: { ZCODE_BFS_BINARY: " ", PATH: "ROOT/bin" } },
  { files: [["work/tool", FULL]], env: { ZCODE_BFS_BINARY: "tool" } },
  { files: [["own/dir/inside", FULL]], env: { ZCODE_BFS_BINARY: "ROOT/own/dir" } },
  { files: [["run/tools/bfs/bfs", FULL], ["res/tools/bfs/bfs", FULL], [own("bfs"), FULL]], env: { ZCODE_SERVER_RUNTIME_ROOT: " ROOT/run " }, resources: "ROOT/res" },
  { files: [["res/tools/bfs/bfs", FULL], [own("bfs"), FULL]], env: { ZCODE_SERVER_RUNTIME_ROOT: "ROOT/run" }, resources: "ROOT/res" },
  { files: [["work/run/tools/ripgrep/rg", FULL]], env: { ZCODE_SERVER_RUNTIME_ROOT: "run" } },
  { files: [["work/res/tools/ugrep/ugrep", FULL], ["bin/bfs", FULL]], env: { PATH: "ROOT/bin" }, resources: "res" },
  { files: [[own("bfs"), FULL]], env: { ZCODE_SERVER_RUNTIME_ROOT: "  " }, resources: "" },
];
const start = process.cwd();
CASES.forEach(({ files, env, resources }, index) => {
  const root = `${scratch}/${index}`;
  const real = (text) => text.replaceAll("ROOT", root).replaceAll("KEY", KEY);
  const masked = (text) => text.replaceAll(root, "ROOT").replaceAll(KEY, "KEY");
  mkdirSync(`${root}/work`, { recursive: true });
  for (const [path, mode] of files) {
    const file = real(`ROOT/${path}`);
    mkdirSync(dirname(file), { recursive: true });
    if (!existsSync(file)) writeFileSync(file, "x");
    chmodSync(file, mode);
  }
  process.chdir(`${root}/work`);
  if (resources === undefined) delete process.resourcesPath;
  else process.resourcesPath = real(resources);
  const given = Object.fromEntries(Object.entries(env).map(([name, value]) => [name, real(value)]));
  const found = ["bfs", "ripgrep", "ugrep"].map((tool) => [tool, tools.findRuntimeToolBinary(tool, given)]);
  const patch = (ids) => Object.entries(tools.buildRuntimeToolEnvPatch(ids, given)).map(([name, value]) => [name, masked(value)]);
  rows.push({
    kind: "tool-case", files, env, resources, found: found.map(([tool, path]) => [tool, path === null ? null : masked(path)]),
    patch: patch(["bfs", "ripgrep", "ugrep"]), reversed: patch(["ugrep", "ripgrep", "bfs"]), none: patch([]),
  });
});
process.chdir(start);
delete process.resourcesPath;

// zcode-agent/zcodeV4HostCommand.ts
const host = await import(`${SERVICES}/zcode-agent/zcodeV4HostCommand.ts`);
const protocol = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/zcode-protocol-v4/command.ts");
const V7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const form = (id) => (id === host.getHostV4ClientId() ? "HOST" : V7.test(id) ? "V7" : id.replace(/^host-services-/, "") !== id && V7.test(id.slice(14)) ? "HOST-FORM" : id);
rows.push({ kind: "host-client", form: V7.test(host.getHostV4ClientId().slice(14)) && host.getHostV4ClientId().startsWith("host-services-"), same: host.getHostV4ClientId() === host.getHostV4ClientId() });
for (const now of [0, 1, 1700000000123, 281474976710655, 281474976710656, -1]) {
  const id = host.uuidv7(now);
  rows.push({ kind: "uuid", now, time: id.slice(0, 13), form: V7.test(id), other: host.uuidv7(now) !== id });
}
const said = (error) => ({ name: error.name, code: error.code, message: error.message.replaceAll("\u2014", "@EM@") });
const envelope = (input) => {
  try {
    const before = Date.now();
    const answer = host.createHostCommandEnvelope(input);
    const inTime = answer.issuedAt >= before && answer.issuedAt <= Date.now();
    return { keys: Object.keys(answer), answer: { ...answer, commandId: form(answer.commandId), clientId: form(answer.clientId), issuedAt: inTime ? "NOW" : "OTHER" } };
  } catch (error) {
    return { error: said(error) };
  }
};
const TYPES = protocol.commandTypeSchema.options;
rows.push({ kind: "types", types: TYPES });
for (const type of TYPES) {
  for (const over of [{}, { baseRevision: 0 }, { baseLogEpoch: "epoch" }, { baseRevision: 7, baseLogEpoch: "epoch" }, { baseRevision: 7, baseLogEpoch: "" }]) {
    const input = { type, payload: { a: 1 }, sessionId: "s", ...over };
    rows.push({ kind: "envelope", input, ...envelope(input) });
  }
}
for (const over of [{ sessionId: null }, { commandId: "own" }, { commandId: "" }, { clientId: "own" }, { clientId: "" }, { payload: {} }, { baseRevision: 1.5 }]) {
  const input = { type: "stop", payload: { a: 1 }, sessionId: "s", ...over };
  rows.push({ kind: "envelope", input, ...envelope(input) });
}
for (const status of ["accepted", "duplicate", "noop", "rejected", "stale", "failed"]) {
  for (const over of [{}, { reasonCode: "code" }, { message: "why" }, { reasonCode: "code", message: "why" }, { reasonCode: "", message: "" }]) {
    const ack = { commandId: "c", status, revisionAtDecision: 3, ...over };
    let answer;
    try {
      answer = { same: host.assertV4CommandAckOk("stop", ack, "context") === ack };
    } catch (error) {
      answer = { error: said(error), type: error.commandType, same: error.ack === ack };
    }
    rows.push({ kind: "ack", ack, ...answer });
  }
}
// A script holds what the sender answers in turn: a status with its revision, or "throw".
const CAS = TYPES.filter((type) => protocol.COMMANDS_REQUIRING_BASE_REVISION.has(type) && !protocol.ROW_TARGETING_COMMANDS.has(type))[0];
const ROW = TYPES.filter((type) => protocol.ROW_TARGETING_COMMANDS.has(type))[0];
for (const [script, maxAttempts, type = CAS] of [
  [[["accepted", 1]]], [[["stale", 5], ["accepted", 6]]], [[["stale", 5], ["stale", 9], ["stale", 12], ["noop", 13]]], [[["stale", 1], ["stale", 2], ["stale", 3], ["stale", 4], ["accepted", 5]]],
  [[["stale", 5], ["rejected", 6]]], [[["failed", 0]]], [[["duplicate", 0]]], [["throw"]], [[["stale", 5], "throw"]], [[["stale", 5], ["accepted", 6]], 1], [[["accepted", 1]], 0], [[["stale", 5], ["stale", 6], ["accepted", 7]], 2],
  [[["accepted", 1]], undefined, ROW], [[["accepted", 1]], undefined, "stop"],
]) {
  const sent = [];
  const send = async (given) => {
    const step = script[sent.length];
    sent.push(given);
    if (step === "throw") throw new Error("the sender's own");
    return { commandId: given.commandId, status: step[0], revisionAtDecision: step[1] };
  };
  let answer;
  try {
    const ack = await host.sendHostCasCommandV4({ send, type, payload: { a: 1 }, sessionId: "s", contextMessage: "context", maxAttempts });
    answer = { answer: { ...ack, commandId: ack.commandId === sent.at(-1).commandId ? "LAST" : "OTHER" } };
  } catch (error) {
    const ack = error.ack && { ...error.ack, commandId: error.ack.commandId === sent.at(-1)?.commandId ? "LAST" : error.ack.commandId };
    answer = { error: { ...said(error), ack } };
  }
  rows.push({ kind: "cas", script, maxAttempts, type, revisions: sent.map((it) => it.baseRevision), sessions: sent.map((it) => it.sessionId), ids: new Set(sent.map((it) => it.commandId)).size, ...answer });
}

const KINDS = ["path-entries", "tool-case", "host-client", "uuid", "types", "envelope", "ack", "cas"];
const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of KINDS) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(kind === "tool-case" ? 14 : 3, all.length - 1)]).slice(0, 900));
  }
  console.log("rows that name the machine:", rows.filter((it) => /home|media|NVMe|x64|linux/.test(JSON.stringify(it))).length, "with the banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

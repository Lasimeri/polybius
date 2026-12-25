// Rows of the original for three files of group I: cua-permission-broker/cuaAgentAdmissionGate.ts,
// gen-ui/adapters/files.ts, hooks/workspaceHookSettingsModel.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_i_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_i_probe.mjs record
//
// Every id and text is invented. A field that is absent in a row is `undefined` in the original.
// In the `document` rows "@" stands for the directory of the case; an answer names it SCRATCH.
import { chmodSync, existsSync, mkdirSync, symlinkSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const BUILD = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./group_i_probe.out", import.meta.url);
const failure = (error) => ({ name: error.name, message: error.message });

// cuaAgentAdmissionGate.ts. `lines[i]` is what step i answered and what it brought about.
const { CuaAgentAdmissionGate } = await import(`${BUILD}/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts`);
const flush = () => new Promise((resolve) => setImmediate(resolve));
const wait = (id, signal = null) => ({ op: "wait", id, signal });
const step = (op, epoch, error) => ({ op, epoch, error });
const abort = (signal) => ({ op: "abort", signal });
const BEGIN = { op: "begin" };
const IS = { op: "recovering" };
for (const steps of [
  [IS, wait("a"), step("commit", 1), step("fail", 0, "x"), IS],
  [BEGIN, IS, BEGIN, step("commit", 1), IS, BEGIN, IS],
  [BEGIN, wait("a"), wait("b"), step("commit", 1), wait("c")],
  [BEGIN, wait("a"), step("commit", 2), step("commit", 0), step("fail", 2, "x"), IS, step("commit", 1)],
  [BEGIN, wait("a"), wait("b"), step("fail", 1, "helper broke"), IS, wait("c"), BEGIN, IS],
  [BEGIN, wait("a", "s"), abort("s"), wait("b"), step("commit", 1)],
  [abort("s"), wait("a", "s"), BEGIN, wait("b", "s")],
  [BEGIN, wait("a", "s"), step("commit", 1), abort("s"), wait("b", "s")],
  [BEGIN, wait("a", "s"), step("fail", 1, "helper broke"), abort("s")],
  [BEGIN, wait("a", "s"), wait("b", "s"), wait("c", "t"), abort("s"), step("fail", 1, "helper broke")],
  [BEGIN, step("commit", 1), step("commit", 1), step("fail", 1, "x"), BEGIN, wait("a"), step("commit", 1), step("commit", 2)],
]) {
  const gate = new CuaAgentAdmissionGate();
  const signals = {};
  const signal = (name) => (signals[name] ??= new AbortController());
  const lines = [];
  for (const it of steps) {
    const line = [];
    lines.push(line);
    if (it.op === "begin") line.push(["answer", gate.beginRecovery()]);
    if (it.op === "recovering") line.push(["answer", gate.isRecovering()]);
    if (it.op === "commit") line.push(["answer", gate.commitRecovery(it.epoch)]);
    if (it.op === "fail") line.push(["answer", gate.failRecovery(it.epoch, new Error(it.error))]);
    if (it.op === "abort") signal(it.signal).abort();
    if (it.op === "wait") {
      const own = it.signal ? signal(it.signal).signal : undefined;
      gate.waitForSpawnAdmission({ workspaceKey: "key", signal: own }).then(
        () => lines.at(-1).push([it.id, "admitted"]),
        (error) => lines.at(-1).push([it.id, own?.aborted && error === own.reason ? "cancelled" : error.message]),
      );
    }
    await flush();
  }
  rows.push({ kind: "gate", steps, lines });
}

// gen-ui/adapters/files.ts.
const { assertGenUiFragment, readGenUiDocument } = await import(`${BUILD}/services/src/gen-ui/adapters/files.ts`);
for (const [unit, count = 1] of [
  [""], ["<div>a</div>"], ["<html>"], ["<HTML lang=en>"], ["a</html>"], ["<html/>"], ["<htmlx>"], ["< html>"],
  ["<head>"], ["<header>"], ["<head\n>"], ["</head >"], ["<body\u00a0>"], ["<body\ufeff>"], ["<body"], ["<body>"],
  ["<!doctype html>"], ["<!DocType>"], ["<!doctypes>"], ["<!doctype"], ["</!doctype>"], ["<!doctype\u017f>"], ["<!-- <body> -->"],
  ["a", 5_000_000], ["a", 5_000_001], ["\u00e4", 2_500_000], ["\u00e4", 2_500_001], ["\u20ac", 1_666_667],
]) {
  let error = null;
  try { assertGenUiFragment(unit.repeat(count)); } catch (it) { error = failure(it); }
  rows.push({ kind: "fragment", unit, count, error });
}
const base = fileURLToPath(new URL("../../../target/t26/probe-scratch/group-i/", import.meta.url));
const dir = (path) => ["dir", path];
const file = (path, text) => ["file", path, text];
const bytes = (path, hex) => ["bytes", path, hex];
const big = (path, count) => ["big", path, count];
const link = (path, target) => ["link", path, target];
const PAGE = [dir("ws"), dir("out/s"), file("out/s/chart.html", '<div id="chart">Hello</div>')];
const at = (path, more = {}) => ({ path, ...more });
const cases = [
  [PAGE, at("@/out/s/chart.html")],
  [PAGE, at("@/out/s/chart.html", { sessionId: "forked", workspaceIdentity: "ssh:other:/workspace" })],
  [PAGE, at("@/out/s/chart.html", { workspacePath: "@" })],
  [PAGE, at("@/out//s/./chart.html")],
  [PAGE, at("@/out/s/chart.html"), "@/ws/../out/"],
  [PAGE, at("@/out/s/chart.html"), "out"],
  [PAGE, at("@/out/s/chart.html", { workspacePath: "ws" })],
  [PAGE, at("C:\\out\\s\\chart.html")],
  [PAGE, at("\\\\host\\out\\chart.html")],
  [PAGE, at("out/s/chart.html")],
  [PAGE, at("@/out/../out/s/chart.html")],
  [PAGE, at("@/out/s/Chart.html")],
  [PAGE, at("@/out/s/chart.html", { sessionId: "" })],
  [PAGE, at("@/out/s/chart.html", { other: 1 })],
  [PAGE, at("@/out/s/none.html")],
  [PAGE, at("@/out/none/chart.html")],
  [PAGE, at("@/none/s/chart.html"), "@/none"],
  [PAGE, at("@/out/s/chart.html/chart.html")],
  [[...PAGE, file("ws/chart.html", "outside")], at("@/ws/chart.html")],
  [[...PAGE, dir("out-two"), file("out-two/chart.html", "outside")], at("@/out-two/chart.html")],
  [[dir("page.html")], at("@/page.html"), "@/page.html"],
  [[dir("ws"), dir("out"), file("ws/chart.html", "outside"), link("out/chart.html", "@/ws/chart.html")], at("@/out/chart.html")],
  [[dir("ws"), dir("out"), file("ws/chart.html", "outside"), link("out/s", "../ws")], at("@/out/s/chart.html")],
  [[dir("out"), link("out/chart.html", "gone")], at("@/out/chart.html")],
  [[dir("ws/s"), file("ws/s/chart.html", "aliased"), link("alias", "ws")], at("@/alias/s/chart.html"), "@/alias"],
  [[link("loop", "loop")], at("@/loop/chart.html"), "@/loop"],
  [[dir("out/chart.html")], at("@/out/chart.html")],
  [[dir("out"), big("out/chart.html", 5_000_000)], at("@/out/chart.html")],
  [[dir("out"), big("out/chart.html", 5_000_001)], at("@/out/chart.html")],
  [[dir("out"), file("out/chart.html", "<html><body>x</body></html>")], at("@/out/chart.html")],
  [[dir("out"), file("out/chart.html", "")], at("@/out/chart.html")],
  [[dir("out"), bytes("out/chart.html", "61ff62")], at("@/out/chart.html")],
  [[dir("out"), bytes("out/chart.html", "61e282")], at("@/out/chart.html")],
  [[dir("out"), bytes("out/chart.html", "eda080")], at("@/out/chart.html")],
  [[dir("out"), bytes("out/chart.html", "efbbbf61efbbbf0062")], at("@/out/chart.html")],
  [[dir("out/s \u00e4"), file("out/s \u00e4/chart.html", "\u20ac")], at("@/out/s \u00e4/chart.html")],
  [[dir("out"), file("out/chart.html", "a"), ["mode", "out/chart.html", 0]], at("@/out/chart.html")],
];
for (const [index, [tree, target, outputRoot = "@/out"]] of cases.entries()) {
  const root = `${base}case-${index}`;
  const full = (it) => (typeof it === "string" && it.startsWith("@") ? root + it.slice(1) : it);
  if (!existsSync(root)) {
    mkdirSync(root, { recursive: true });
    for (const [what, name, value] of tree) {
      const path = `${root}/${name}`;
      if (what === "dir") mkdirSync(path, { recursive: true });
      if (what === "file") writeFileSync(path, value);
      if (what === "bytes") writeFileSync(path, Buffer.from(value, "hex"));
      if (what === "big") writeFileSync(path, "a".repeat(value));
      if (what === "link") symlinkSync(full(value), path);
      if (what === "mode") chmodSync(path, value);
    }
  }
  const input = { workspacePath: "@/ws", sessionId: "session", ...target };
  const raw = Object.fromEntries(Object.entries(input).map(([key, value]) => [key, full(value)]));
  const row = { kind: "document", tree, target: input, outputRoot };
  try {
    const { path, html } = await readGenUiDocument(raw, full(outputRoot));
    row.answer = { path, length: html.length, start: html.slice(0, 40) };
  } catch (error) {
    row.error = failure(error);
  }
  rows.push(JSON.parse(JSON.stringify(row).replaceAll(root, "SCRATCH")));
}

// hooks/workspaceHookSettingsModel.ts.
const model = await import(`${BUILD}/services/src/hooks/workspaceHookSettingsModel.ts`);
const { resolveWorkspaceHookEntries } = await import(`${BUILD}/shared/src/workspace-hook-discovery.ts`);
const EVENTS = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "PostToolUseFailure", "Stop"];
const answer = (run) => { try { return { answer: run() }; } catch (error) { return { error: failure(error) }; } };
const source = (hooks, canonicalPath = "/work/app/config.json", editable = true) =>
  ({ canonicalPath, baseDir: "/work/app", discoveryOrder: 0, configFileKind: "explicit", explicitProjectConfig: true, editable, hooks });
const ROOT = { enabled: true, timeoutMs: 60000, maxOutputBytes: 32768 };
const OFF = { ...ROOT, enabled: false };
const command = (more = {}) => ({ type: "command", command: "echo a", ...more });
const program = (more = {}) => ({ type: "process", command: "run", ...more });
const one = (hook, matcher) => ({ events: { PreToolUse: [{ ...(matcher === undefined ? {} : { matcher }), hooks: [hook] }] } });
const DEFINITIONS = [
  command(), command({ enabled: false }), command({ async: true }), command({ async: false }),
  command({ shell: true }), command({ shell: "/bin/zsh" }), command({ statusMessage: "busy" }), command({ statusMessage: "" }),
  command({ timeout: 5 }), command({ timeoutMs: 1500 }), command({ timeoutMs: 1500.4 }), command({ timeout: 5, timeoutMs: 1500 }),
  command({ zeta: 1, 7: "seven", 2: "two", alpha: { b: null } }), command({ args: ["x"] }),
  program(), program({ args: [] }), program({ args: ["a", "b"] }), program({ timeoutMs: 2500 }), program({ timeout: 5 }),
  program({ async: true, shell: "x", own: [1] }),
];
const SOURCES = [
  ...DEFINITIONS.map((hook) => source(one(hook))),
  source(one(command(), "Bash")), source(one(command(), "")), source({ enabled: false, ...one(command()) }),
  source({ enabled: true, ...one(command()) }), source({}), source(one(command()), "/config.json", false),
  source({ events: { Stop: [{ hooks: [command(), program()] }, { matcher: "a", hooks: [command({ command: "b" })] }], SessionStart: [{ hooks: [command()] }] } }),
];
const USER = { source: "zcode", scope: "user", directoryPath: "/home/dev/.config" };
for (const it of [undefined, ...SOURCES]) for (const runtimeRoot of [ROOT, OFF]) {
  const input = { source: it, runtimeRoot, workspacePath: "/work/app", location: USER };
  rows.push({ kind: "user", input, ...answer(() => model.fromUserZCodeSource(input)) });
}
const snapshotOf = (sources, change = (it) => it) => ({
  schemaVersion: 1, workspaceIdentity: "identity", discoveredAt: "2026-01-02T03:04:05.006Z", sourceFiles: [],
  hooks: resolveWorkspaceHookEntries({ workspacePath: "/work/app", sources, runtimeRoot: ROOT }).map(change),
  digestAlgorithm: "sha256", bundleDigest: "bundle",
});
const TWO = [SOURCES.at(-1), source(one(command({ own: true }), "Bash"), "/work/app/sub/hooks.json", false)];
const digest = snapshotOf(TWO).hooks[1].hookDeclarationDigest;
for (const [sources, snapshot, trusted] of [
  [TWO, undefined], [TWO, snapshotOf(TWO)], [TWO, snapshotOf(TWO), []], [TWO, snapshotOf(TWO), [digest, "other"]],
  [[], snapshotOf([])], [TWO.slice(0, 1), snapshotOf(TWO)],
  [TWO, snapshotOf(TWO, (it) => ({ ...it, hookIndex: 9 }))], [TWO, snapshotOf(TWO, (it) => ({ ...it, matcherIndex: 9 }))],
  [TWO, snapshotOf(TWO, (it) => ({ ...it, event: "PostToolUse" }))], [[source({}), source({})], snapshotOf(TWO)],
]) {
  const input = { sources, snapshot, workspaceIdentity: "workspace", workspacePath: "/work/app" };
  rows.push({ kind: "project", input, trusted, ...answer(() => model.fromProjectSnapshot({ ...input, persistentTrustedDigests: trusted && new Set(trusted) })) });
}
const CLAUDE = { source: "claude", scope: "project", directoryPath: "/work/app/.claude", projectPath: "/work/app" };
const legacy = (hook) => ({ hooks: { Stop: [{ hooks: [hook] }] } });
for (const legacyConfig of [
  null, {}, { hooks: null }, { hooks: {} }, { hooks: [] }, { hooks: "Stop" }, { hooks: 5 }, { hooks: { Stop: null } }, { hooks: { Stop: {} } },
  { hooks: { Stop: [] } }, { hooks: { Stop: [null] } }, { hooks: { Stop: [5] } }, { hooks: { Stop: ["text"] } }, { hooks: { Stop: [[]] } }, { hooks: { Stop: [{}] } },
  { hooks: { Stop: [{ hooks: null }] } }, { hooks: { Stop: [{ hooks: {} }] } }, { hooks: { Stop: [{ hooks: 5 }] } }, { hooks: { Stop: [{ hooks: true }] } }, { hooks: { Stop: [{ hooks: "ab" }] } },
  { hooks: { Stop: [{ hooks: [null] }] } }, { hooks: { Stop: [{ hooks: [5, "x", [], {}] }] } },
  { hooks: { Notification: [{ hooks: [command()] }], Stop: [{ matcher: "x", hooks: [command(), program()] }], SessionStart: [{ hooks: [command({ command: "c" })] }] } },
  { hooks: { Notification: [null], Stop: [{ hooks: [command()] }] } },
  { hooks: { Stop: [{ matcher: "", hooks: [command()] }] } }, { hooks: { Stop: [{ matcher: null, hooks: [command()] }] } }, { hooks: { Stop: [{ matcher: 5, hooks: [command()] }] } },
  ...DEFINITIONS.map(legacy),
  ...[
    { command: "a" }, { type: "prompt", command: "a" }, { type: "command" }, command({ command: "" }), command({ command: 5 }), command({ command: null }),
    command({ timeout: null, timeoutMs: 1500 }), command({ timeout: 0, timeoutMs: 1500 }), command({ timeoutMs: 1499 }), command({ timeoutMs: 2500 }), command({ timeoutMs: -1500 }),
    command({ timeoutMs: null }), command({ timeoutMs: "2500" }), command({ timeoutMs: "x" }), command({ timeout: "5" }), command({ timeout: 1.5 }),
    command({ async: null }), command({ async: "yes" }), command({ shell: null }), command({ shell: false }), command({ statusMessage: 5 }), command({ statusMessage: null }),
    { type: 5, command: "a" }, command({ command: 0 }), command({ command: true }), command({ command: ["a"] }),
    command({ timeout: false }), command({ timeoutMs: "" }), command({ timeoutMs: true }), command({ timeoutMs: [2500] }), command({ timeoutMs: {} }), command({ timeoutMs: "0x10000" }),
    command({ async: 0 }), command({ shell: 5 }), command({ shell: "" }), command({ statusMessage: 0 }), command({ statusMessage: false }), command({ statusMessage: ["a"] }), command({ args: 5 }),
    program({ args: {} }), program({ args: 0 }), program({ args: null }), program({ args: "x" }), program({ args: [1, "b"] }), program({ async: true, shell: true }),
  ].map(legacy),
]) rows.push({ kind: "legacy", legacyConfig, location: CLAUDE, ...answer(() => model.fromLegacyHooksConfig({ legacyConfig, location: CLAUDE, isHookEvent: (it) => EVENTS.includes(it) })) });
const hook = (more = {}) => ({ id: "h", event: "Stop", type: "command", command: "a", enabled: true, ...more });
const state = (declarationEnabled, configuredEnabled) => ({ sourceRootEnabled: true, declarationEnabled, runtimeHooksEnabled: true, configuredEnabled, sourcePath: "/c" });
const LISTS = [
  [], [hook()], [hook({ enabled: false })],
  ...[[true, true], [true, false], [false, true], [false, false]].flatMap((it) => [true, false].map((enabled) => [hook({ enabled, configuredState: state(...it) })])),
  [hook({ async: true, shell: true, timeout: 5, statusMessage: "busy", args: ["x"] })],
  [hook({ type: "process", async: true, shell: "x", timeout: 1.5, statusMessage: "busy", args: ["x"] })],
  [hook({ async: false, shell: "", timeout: 0, statusMessage: "" })], [hook({ type: "process", timeout: 0, args: [] })], [hook({ type: "process" })],
  [hook({ type: "process", timeout: 0.0015 })], [hook({ timeout: 1.25 })],
  [hook({ custom: { zeta: 1, 7: "seven", alpha: null } })], [hook({ custom: { command: "other", own: 1, enabled: "x", timeout: 9 } })], [hook({ custom: {} })],
  [hook({ matcher: "a" }), hook({ command: "b" }), hook({ matcher: "a", command: "c" }), hook({ command: "d" })],
  [hook({ matcher: "" }), hook({ matcher: "", command: "b" }), hook({ command: "c" })],
  [hook(), hook({ matcher: "", command: "b" }), hook({ command: "c" })],
  [hook({ event: "Stop" }), hook({ event: "PreToolUse" }), hook({ event: "SessionStart" }), hook({ event: "Stop", command: "b" })],
];
for (const hooks of LISTS) rows.push({ kind: "events", hooks, answer: JSON.stringify(model.toZCodeHooksEvents(hooks)) });
for (const hooks of LISTS) for (const existing of [undefined, true, false]) rows.push({ kind: "root-enabled", hooks, existing, answer: model.resolveNextRootEnabled(existing, hooks) });

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(kind, all.length, "errors", all.filter((it) => it.error).length, ascii(all[Math.min(2, all.length - 1)]).slice(0, 900));
  }
  for (const row of rows.filter((it) => it.kind === "document" && it.error)) console.log(row.target.path, "|", ascii(row.error).slice(0, 170));
  for (const row of rows.filter((it) => it.kind === "legacy" && it.error)) console.log(ascii(row.legacyConfig), "|", row.error.name, row.error.message);
  console.log("rows that name the machine:", rows.filter((it) => /media|NVMe/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

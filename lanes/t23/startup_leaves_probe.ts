// Lane t23 run 18: two small files of the ORIGINAL that create-app.ts calls.
// kind "gate": app/dynamic-workflow-gate.ts, collectDynamicWorkflowDisabledSkillPaths over root
// paths: { kind, name, paths, answer }. Pure; no directory is looked at.
// kind "retention": log-retention.ts, scheduleStartupLogRetentionCleanup with a factory
//   "without"  no member scheduleLogRetentionCleanup,
//   "value"    a member of that name that is no function,
//   "with"     a function that notes what it is given,
//   "throws"   a function that fails,
//   "node"     the original's own createNodeLoggerFactory (nothing is written: its level is above
//              every record, and the timer is a stand-in that notes the delay and never fires);
// { kind, name, factory, calls, events }. `calls`: how often the function is called in a row.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/startup_leaves_probe.ts
import { writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { collectDynamicWorkflowDisabledSkillPaths } = await import(`${PACKAGES}/bootstrap/src/app/dynamic-workflow-gate.ts`);
const { scheduleStartupLogRetentionCleanup } = await import(`${PACKAGES}/bootstrap/src/log-retention.ts`);
const { createNodeLoggerFactory } = await import(`${PACKAGES}/adapters/src/logging/index.ts`);

const LOG: string[] = [];
const add = (row: unknown) =>
  LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const gates: [string, string[]][] = [
  ["none", []],
  ["one", ["/packs/skills"]],
  ["two-in-order", ["/z/skills", "/a/skills"]],
  ["the-same-twice", ["/a", "/a"]],
  ["trailing-separator", ["/packs/skills/"]],
  ["double-separators", ["//packs///skills//"]],
  ["dots", ["/packs/./x/../skills"]],
  ["above-the-root", ["/../../x"]],
  ["root", ["/"]],
  ["relative", ["packs/skills"]],
  ["relative-above", ["../packs"]],
  ["relative-dot", ["./packs"]],
  ["empty", [""]],
  ["dot", ["."]],
  ["space-and-wide", ["/a b/\u00e9\u4e2d"]],
  ["backslash", ["C:\\packs"]],
];
for (const [name, paths] of gates) {
  const roots = paths.map((path) => ({ path, scope: "system", source: "zcode", priority: 0 }));
  add({ kind: "gate", name, paths, answer: collectDynamicWorkflowDisabledSkillPaths(roots) });
}

const realSetTimeout = globalThis.setTimeout;
const run = (name: string, factory: string, calls: number) => {
  const events: unknown[] = [];
  const logger = (label: string): unknown => ({
    debug: (message: string, context: unknown) => events.push(["debug", label, message, context]),
    info: (message: string, context: unknown) => events.push(["info", label, message, context]),
    warn: (message: string, context: unknown) => events.push(["warn", label, message, context]),
    error: (message: string) => events.push(["error", label, message]),
    child: (context: unknown) => {
      events.push(["child", label, context]);
      return logger(`${label}.child`);
    },
    label,
  });
  const base = { createLogger: () => logger("created"), withContext: () => logger("context"), setLevel: () => {} };
  const schedule = (options: { logger: { label: string } }) => {
    events.push(["schedule", Object.keys(options), options.logger.label]);
    if (factory === "throws") throw new Error("the scheduler failed");
    return "a timer";
  };
  const made =
    factory === "without" ? base
    : factory === "value" ? { ...base, scheduleLogRetentionCleanup: "text" }
    : factory === "node" ? createNodeLoggerFactory({ env: {}, logDir: "/logs", minLevel: 99 })
    : { ...base, scheduleLogRetentionCleanup: schedule };
  globalThis.setTimeout = ((_callback: () => void, delay: number) => {
    events.push(["timer", delay]);
    return { unref: () => events.push(["unref"]) };
  }) as never;
  try {
    for (let call = 0; call < calls; call += 1) {
      try {
        const answer = scheduleStartupLogRetentionCleanup(made, logger("app"));
        events.push(["answer", answer === undefined ? "undefined" : answer]);
      } catch (error) {
        events.push(["threw", (error as Error).message]);
      }
    }
  } finally {
    globalThis.setTimeout = realSetTimeout;
  }
  add({ kind: "retention", name, factory, calls, events });
};
run("without", "without", 1);
run("value", "value", 1);
run("with", "with", 1);
run("with-twice", "with", 2);
run("throws", "throws", 1);
run("node", "node", 1);
run("node-twice", "node", 2);

writeFileSync(`${REPO}/lanes/t23/startup_leaves_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} cases`);
process.exit(0);

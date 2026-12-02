// Lane t4, part 2: pins the ORIGINAL configuration port (adapters config/index.ts: get, has, set,
// subscriptions, sources, merge) and the file edits the original writes on an explicit action
// (file-config.adapter.ts: /locale and the plugin commands), with their error texts. Every file
// lives under lanes/t4/scratch/port/<stamp>; HOME is a scratch directory (guard.ts).
// Printout: lanes/t4/scratch/port-out/<stamp>.txt; stdout: the line count and the printout path.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/port_probe.ts
import { appendFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { PK, scratch } from "./guard.ts";

const A = `${PK}/bootstrap/node_modules/@zcode/adapters/src/config`;
const { createConfigPort } = await import(`${A}/index.ts`);
const F = await import(`${A}/file-config.adapter.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/port/${stamp}`;
const outDir = `${scratch}/port-out`;
mkdirSync(outDir, { recursive: true });
mkdirSync(root, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
let lines = 0;
const out = (label: string, value: unknown) => {
  lines += 1;
  const s = typeof value === "string" ? value : JSON.stringify(value) ?? "undefined";
  appendFileSync(outFile, `${label}\t${s.split(root).join("<ROOT>")}\n`);
};
const attempt = (label: string, f: () => unknown) => {
  try {
    out(label, f());
  } catch (error) {
    out(label, `THROWS ${(error as Error).message}`);
  }
};

// (P) the port
const port = createConfigPort();
attempt("P.get.httpProxy", () => port.get("network.httpProxy"));
attempt("P.get.skill", () => port.get("skill"));
attempt("P.get.mode", () => port.get("permission.mode"));
out("P.has", ["network.httpProxy", "skill", "command", "permission.mode", "hooks"].map((k) => [k, port.has(k)]));
const calls: unknown[] = [];
const off = port.observe().subscribe("permission.mode", (value: unknown, prev: unknown) => calls.push(["key", value, prev ?? "UNDEF"]));
const offAll = port.observe().subscribeAll((key: string, value: unknown, prev: unknown) => calls.push(["all", key, value, prev ?? "UNDEF"]));
port.set("permission.mode", "plan");
port.set("network.httpProxy", "http://127.0.0.1:1");
off();
port.set("permission.mode", "edit");
offAll();
port.set("permission.mode", "yolo");
out("P.calls", calls);
out("P.sources.mode", port.getSources("permission.mode"));
out("P.sources.none", port.getSources("network.noProxy"));
port.merge({ modelAnomalyGuard: { toolCallWarningThreshold: 5 } }, "user");
port.merge({ hooks: { enabled: true } }, "user");
port.merge({ storage: { dir: "", sessionDbPath: "/x/db" }, permission: { mode: "" }, logging: { level: "" } }, "user");
out("P.getAll", port.getAll());
out("P.sources.guard", port.getSources("modelAnomalyGuard"));
const empty = createConfigPort({});
attempt("P.empty.get.skill", () => empty.get("skill"));
out("P.empty.getAll", empty.getAll());

// (W) file edits
const show = (label: string, path: string) => {
  out(`${label}.file`, existsSync(path) ? readFileSync(path, "utf8") : "MISSING");
  if (existsSync(path)) out(`${label}.mode`, (statSync(path).mode & 0o777).toString(8));
};
const run = async (label: string, initial: string | undefined, f: (path: string) => Promise<unknown>) => {
  const dir = `${root}/${label}`;
  mkdirSync(dir, { recursive: true });
  const path = `${dir}/config.json`;
  if (initial !== undefined) writeFileSync(path, initial);
  try {
    out(`${label}.result`, await f(path));
  } catch (error) {
    out(`${label}.result`, `THROWS ${(error as Error).message} | cause ${String((error as { cause?: Error }).cause?.message ?? "none")}`);
  }
  show(label, path);
};
await run("W.locale-new", undefined, (p) => F.updateUiLocaleInFileConfig(p, "zh-CN"));
await run("W.locale-keep", "{\"b\":1,\"ui\":{\"theme\":\"dark\",\"locale\":\"en-US\"},\"a\":[1]}", (p) => F.updateUiLocaleInFileConfig(p, "fa-IR"));
await run("W.locale-ui-not-object", "{\"ui\":5}", (p) => F.updateUiLocaleInFileConfig(p, "auto"));
await run("W.locale-array", "[1]", (p) => F.updateUiLocaleInFileConfig(p, "zh-CN"));
await run("W.locale-badjson", "{ bad", (p) => F.updateUiLocaleInFileConfig(p, "zh-CN"));
await run("W.locale-nested-dir", undefined, (p) => F.updateUiLocaleInFileConfig(p.replace("config.json", "a/b/config.json"), "zh-CN"));
await run("W.enabled-legacy", "{\"plugins\":{\"enabledPlugins\":{\"zcode-cua@zcode-plugins-official\":true,\"x@m\":false}}}", (p) => F.updatePluginEnabledInFileConfig(p, "zcode-cua@zcode-plugins-official", false));
await run("W.enabled-new", "{}", (p) => F.updatePluginEnabledInFileConfig(p, "x@m", true));
await run("W.options", "{\"plugins\":{\"options\":{\"zcode-cua@zcode-plugins-official\":{\"a\":1,\"s\":\"secret\",\"c\":true},\"y@m\":{\"k\":1}}}}", (p) => F.updatePluginOptionsInFileConfig(p, "computer-use@zcode-plugins-official", { b: 2 }, ["c"]));
await run("W.remove", "{\"plugins\":{\"enabledPlugins\":{\"x@m\":true,\"y@m\":true},\"options\":{\"x@m\":{\"a\":1}}}}", (p) => F.removePluginFromFileConfig(p, "x@m"));
await run("W.remove-none", "{\"plugins\":{}}", (p) => F.removePluginFromFileConfig(p, "x@m"));
await run("W.remove-enabled", "{\"plugins\":{\"enabledPlugins\":{\"computer-use@zcode-plugins-official\":true},\"options\":{\"computer-use@zcode-plugins-official\":{\"a\":1}}}}", (p) => F.removePluginEnabledFromFileConfig(p, "zcode-cua@zcode-plugins-official"));
await run("W.suppress-add", "{\"plugins\":{\"suppressedBuiltins\":[\"zcode-cua@zcode-plugins-official\",5,\"b@m\"]}}", (p) => F.addSuppressedBuiltinInFileConfig(p, "computer-use@zcode-plugins-official"));
await run("W.suppress-add-idem", "{\"plugins\":{\"suppressedBuiltins\":[\"b@m\"]}}", (p) => F.addSuppressedBuiltinInFileConfig(p, "b@m"));
await run("W.suppress-remove", "{\"plugins\":{\"suppressedBuiltins\":[\"b@m\",\"c@m\"]}}", (p) => F.removeSuppressedBuiltinInFileConfig(p, "b@m"));
await run("W.suppress-remove-none", "{\"plugins\":{\"suppressedBuiltins\":[\"c@m\"]}}", (p) => F.removeSuppressedBuiltinInFileConfig(p, "b@m"));
await run("W.by-default", "{\"plugins\":{\"enabledPlugins\":{\"a@m\":false}}}", (p) => F.enablePluginsByDefaultInFileConfig(p, ["a@m", "b@m", "c@m"]));
await run("W.by-default-empty", "{}", (p) => F.enablePluginsByDefaultInFileConfig(p, []));
out("W.defaultPath", F.getDefaultConfigPath().split(process.env.HOME!).join("<HOME>"));
out("W.resolvePath", [F.resolvePath("~/x/y").split(process.env.HOME!).join("<HOME>"), F.resolvePath("/a/../b/./c"), F.resolvePath("~")  === `${process.cwd()}/~`]);
console.log(`lines ${lines}\tprintout\tlanes/t4/scratch/port-out/${stamp}.txt`);

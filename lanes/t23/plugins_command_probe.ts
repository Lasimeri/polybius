// Lane t23 run 13: the ORIGINAL's cli/src/plugins-command.ts with plugins-command-shared.ts,
// plugins-command-format.ts and plugins-marketplace-command.ts, with fixed answers of the ten
// bootstrap functions (their own dependency seams).
// One JSON object per line:
//   { case, args, flags, options, deps, stdin, answers, exit, stdout, stderr, calls }
//   answers: function -> its answers in the order of the calls, the last one is repeated;
//     { error: text } throws an Error, { text } throws a string.
//   calls: [ function, its input without env ] in their order.
//   stdin: null (no terminal) or the text a terminal gives before it ends.
//   exit "pending": the command never came back (300 ms).
//   A stack (option verbose) is recorded as its first line and STACK.
// The working directory is /w/project; nothing is read or written there. The record is ASCII.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugins_command_probe.ts
import { writeFileSync } from "node:fs";
import { PassThrough } from "node:stream";
type Json = any;
Bun.plugin({
  name: "bun has no node:sea",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src";
const { runPluginsCommand } = await import(`${SRC}/plugins-command.ts`);

const plugin = (id: string, more: Json = {}) => {
  const [name, marketplace] = id.split("@");
  return {
    id, name, marketplace, enabled: true, source: "cache", rootPath: `/p/${name}`, dataPath: `/d/${name}`, manifestPath: `/p/${name}/plugin.json`, commandRootCount: 1,
    components: [], declaredMcpServerNames: [], mcpServerNames: [], hookDetails: [], skillCount: 2, skillRootCount: 1, ...more,
  };
};
const A = plugin("a@m"), OFF = plugin("off@m", { enabled: false });
const RICH = plugin("rich@inline", {
  source: "inline", description: "does \u00fc", version: "1.2.3", mcpServerNames: ["s1", "s2"], declaredMcpServerNames: ["s1", "s2", "s3"], author: "someone", homepage: "/h",
  hookDetails: [
    { command: "echo 1", event: "PreToolUse", runnable: true, sourcePath: "/p/rich/hooks.json", type: "command" },
    { args: ["x"], async: false, command: "echo 2", event: "Stop", matcher: "", runnable: false, shell: "bash", sourcePath: "/p/rich/hooks.json", statusMessage: "", timeout: 1.5, timeoutMs: 1500, type: "command" },
  ],
});
const HOLLOW = plugin("hollow@m", { description: "", version: "" });
const warning = { code: "plugin_mcp_invalid", severity: "warning", message: "bad server", pluginId: "a@m", path: "/p/a/.mcp.json" };
const plain = { code: "plugin_skill_root_empty", severity: "warning", message: "no skill" };
const broken = { code: "plugin_manifest_invalid", severity: "error", message: "bad manifest", pluginId: "a@m" };
const orphan = { code: "plugin_root_not_found", severity: "error", message: "not there", pluginId: "gone@m", path: "/p/gone" };
const nameless = { code: "plugin_root_not_found", severity: "error", message: "nobody's", pluginId: "", path: "" };
const list = (plugins: Json[], ...diagnostics: Json[]) => ({ plugins, diagnostics, commandRoots: [], hooks: {}, mcpServers: {}, skillRoots: [] });
const available = (id: string, more: Json = {}) => ({ id, name: id.split("@")[0], marketplace: id.split("@")[1], installed: false, ...more });
const installed = (id: string, more: Json = {}) => ({ id, name: id.split("@")[0], marketplace: id.split("@")[1], enabled: true, scope: "user", ...more });
const FULL = installed("a@m", { version: "2.0.0", description: "about a", componentTypes: ["skills"], installPath: "/i/a", installedAt: "2025-01-01T00:00:00.000Z", updateStatus: "none", latestVersion: "2.0.0" });
const market = (id: string, source: Json, more: Json = {}) => ({ id, name: `the ${id}`, source, pluginCount: 2, isOfficial: false, ...more });
const M = market("m", { source: "github", repo: "o/r" });
const MARKETS = [
  M, market("url", { source: "url", url: "http://127.0.0.1/x" }, { isOfficial: true, description: "official", lastUpdated: "2025-01-01T00:00:00.000Z", featured: ["a"] }),
  market("dir", { source: "directory", path: "/dir" }, { pluginCount: 0, description: "", lastUpdated: "" }), market("npm", { source: "npm", package: "pkg", version: "1" }), market("two", { source: "git", repo: "", path: "/x", url: "git@h:r" }),
  market("empty-locator", { source: "git", url: "", repo: "o/r" }), market("strange", { kind: "x" }), market("numbers", { source: 1, url: 2, repo: "r" }),
  market("failed", { source: "github", repo: "o/r" }, { refreshFailure: { code: "E", failedAt: "2025-01-01T00:00:00.000Z", message: "no answer" } }),
];
const overview = (more: Json = {}) => ({ marketplaces: [], availablePlugins: [], installedPlugins: [], restorableBuiltins: [], diagnostics: [], ...more });
const STORE = [available("a@m", { installed: true, version: "1.0.0", description: "about a", componentTypes: ["skills", "mcp"] }), available("b@m"), available("b@n", { version: "", description: "" }), available("c@n")];
const change = (more: Json = {}) => ({ dependencyClosure: ["a@m"], installedPlugins: [FULL], diagnostics: [], ...more });
const set = (one: Json, enabled: boolean) => ({ enabled, path: "/u/config.json", plugin: { ...one, enabled } });
const fail = { error: "it broke" };
const human: Json = {}, asJson = { json: true }, verbose = { verbose: true };

type Case = [string, string[], Json?, Json?, Json?, Json?, (string | null)?];
const cases: Case[] = [];
/** One case for the human form and one for the JSON form. */
const both = (name: string, args: string[], answers: Json = {}, flags: Json = {}, more: Json = {}) => {
  cases.push([name, args, answers, flags, { ...human, ...more }], [`${name}-json`, args, answers, flags, { ...asJson, ...more }]);
};
// The usage.
for (const args of [["other"], [""], ["list", "x"], ["install"], ["install", ""], ["install", " \ufeff"], ["install", "a", "b"], ["uninstall"], ["enable"], ["disable"], ["update"], ["validate"], ["validate", "a", "b"], ["marketplace"], ["marketplace", ""], ["marketplace", "other"], ["marketplace", "add"], ["marketplace", "add", "a", "b"], ["marketplace", "list", "x"], ["marketplace", "remove"], ["marketplace", "update", "a", "b"]])
  cases.push([`usage ${args.join(" ")}`, args]);
for (const scope of ["local", "nonsense", ""])
  for (const args of [["install", "a@m"], ["uninstall", "a@m"], ["enable", "a@m"], ["disable", "a@m"], ["update", "a@m"], ["marketplace", "add", "x"], ["marketplace", "add"]]) cases.push([`scope ${scope} ${args.join(" ")}`, args, {}, { scope }]);
cases.push(["disable-all-and-one", ["disable", "a@m"], {}, { all: true }], ["disable-all-scope", ["disable"], {}, { all: true, scope: "user" }], ["disable-two", ["disable", "a", "b"]]);
// The lists.
both("list-none", ["list"], { listPlugins: [list([])] });
both("list-default", [], { listPlugins: [list([A])] });
both("list", ["list"], { listPlugins: [list([A, OFF, RICH, HOLLOW], warning, plain)] });
both("list-verbose", ["list"], { listPlugins: [list([A, RICH], warning, plain)] }, {}, verbose);
both("list-none-verbose", ["list"], { listPlugins: [list([], plain)] }, {}, verbose);
both("list-own-error", ["list"], { listPlugins: [list([A], broken)] });
both("list-orphans", ["list"], { listPlugins: [list([A], warning, broken, orphan, nameless)] });
both("list-fail", ["list"], { listPlugins: [fail] });
cases.push(["list-fail-verbose", ["list"], { listPlugins: [fail] }, {}, verbose], ["list-fail-text", ["list"], { listPlugins: [{ text: "only a text" }] }, {}, verbose]);
both("list-available", ["list"], { listPlugins: [list([A], warning, orphan)], getPluginsOverview: [overview({ availablePlugins: STORE, diagnostics: [plain] })] }, { available: true });
both("list-available-none", ["list"], { listPlugins: [list([])], getPluginsOverview: [overview()] }, { available: true });
both("list-available-fail", ["list"], { listPlugins: [list([A])], getPluginsOverview: [fail] }, { available: true });
// Installing.
both("install", ["install", " a@m "], { installPlugin: [change()] });
both("install-project", ["install", "a@m"], { installPlugin: [change()] }, { scope: "project" });
both("install-several", ["install", "a@m"], { installPlugin: [change({ dependencyClosure: ["b@m", "a@m"], installedPlugins: [installed("b@m", { enabled: false, scope: undefined }), FULL, installed("c@m", { version: "" })], diagnostics: [warning, plain] })] });
both("install-errors", ["install", "a@m"], { installPlugin: [change({ dependencyClosure: [], installedPlugins: [], diagnostics: [warning, broken] })] });
both("install-nothing", ["install", "a@m"], { installPlugin: [change({ dependencyClosure: [], installedPlugins: [] })] });
both("install-fail", ["install", "a@m"], { installPlugin: [fail] });
for (const name of ["c", "b", "none", "@m", "a@", "a@b@m"]) cases.push([`install-name ${name}`, ["install", name], { getPluginsOverview: [overview({ availablePlugins: STORE })], installPlugin: [change()] }]);
// Switching.
both("enable", ["enable", " a "], { setPluginEnabled: [set(A, true)] });
both("enable-user", ["enable", "a@m"], { setPluginEnabled: [set(RICH, true)] }, { scope: "user" });
both("disable-project", ["disable", "a@m"], { setPluginEnabled: [set(A, false)] }, { scope: "project" });
both("disable-fail", ["disable", "a@m"], { setPluginEnabled: [fail] });
both("disable-all", ["disable"], { listPlugins: [list([A, OFF, RICH]), list([OFF])], setPluginEnabled: [set(A, false), set(RICH, false)] }, { all: true });
both("disable-all-none", ["disable"], { listPlugins: [list([OFF])] }, { all: true });
both("disable-all-mixed", ["disable"], { listPlugins: [list([A, HOLLOW, RICH]), list([HOLLOW, RICH])], setPluginEnabled: [set(A, false), fail, set(RICH, false)] }, { all: true });
both("disable-all-error-only", ["disable"], { listPlugins: [list([A, RICH]), list([])], setPluginEnabled: [{ text: "only a text" }, set(RICH, false)] }, { all: true });
both("disable-all-empty-error", ["disable"], { listPlugins: [list([A]), list([])], setPluginEnabled: [{ error: "" }] }, { all: true });
both("disable-all-fail", ["disable"], { listPlugins: [fail] }, { all: true });
// Updating.
const update = (previousVersion: string, more: Json = {}) => ({ ...change(more), previousVersion });
both("update", ["update", "a@m"], { updatePlugin: [update("1.0.0")] });
both("update-same", ["update", "a@m"], { updatePlugin: [update("2.0.0", { diagnostics: [warning] })] });
both("update-unknown", ["update", "a@m"], { updatePlugin: [update("", { installedPlugins: [installed("a@m")] })] });
both("update-gone", ["update", "a@m"], { updatePlugin: [update("1.0.0", { installedPlugins: [] })] });
both("update-errors", ["update", "a@m"], { updatePlugin: [update("1.0.0", { diagnostics: [plain, orphan] })] });
both("update-fail", ["update", "a@m"], { updatePlugin: [fail] });
for (const [name, plugins] of [["a", [A, OFF]], ["a", [A, plugin("a@n")]], ["none", [A]], ["@m", [A]], ["a@", [A]]] as [string, Json[]][]) cases.push([`update-name ${name} of ${plugins.length}`, ["update", name], { listPlugins: [list(plugins)], updatePlugin: [update("1.0.0")] }]);
cases.push(["update-project", ["update", "a@m"], { updatePlugin: [update("1.0.0")] }, { scope: "project" }]);
// Uninstalling.
const forced = { force: true };
both("uninstall-forced", ["uninstall", "a@m"], { uninstallPlugin: [FULL] }, {}, forced);
both("uninstall-keep", ["uninstall", "a@m"], { uninstallPlugin: [FULL] }, { keepData: true }, forced);
both("uninstall-missing", ["uninstall", "a@m"], { uninstallPlugin: [null] }, {}, forced);
both("uninstall-fail", ["uninstall", "a@m"], { uninstallPlugin: [fail] }, {}, forced);
both("uninstall-name", ["uninstall", "a"], { listPlugins: [list([A])], uninstallPlugin: [{ ...FULL, id: "other@m" }] }, {}, forced);
both("uninstall-refused", ["uninstall", "a@m"], { uninstallPlugin: [FULL] });
both("uninstall-name-unknown", ["uninstall", "a"], { listPlugins: [list([])] });
for (const answer of ["y\n", "Y\n", "yes\n", "YES\r\n", " yEs \n", "n\n", "\n", "yep\n", "yy\n", "y", "n\ny\n", "\ufeffy\u00a0\n", ""]) cases.push([`uninstall-asked ${JSON.stringify(answer)}`, ["uninstall", "a@m"], { uninstallPlugin: [FULL] }, {}, {}, {}, answer]);
cases.push(["uninstall-asked-json", ["uninstall", "a@m"], { uninstallPlugin: [FULL] }, {}, asJson, {}, "y\n"], ["uninstall-forced-terminal", ["uninstall", "a@m"], { uninstallPlugin: [FULL] }, {}, forced, {}, "n\n"]);
// Validating.
both("validate", ["validate", " ./x "], { validatePluginPath: [[]] });
both("validate-warnings", ["validate", "x"], { validatePluginPath: [[warning, plain]] });
both("validate-errors", ["validate", "x"], { validatePluginPath: [[warning, broken]] });
both("validate-fail", ["validate", "x"], { validatePluginPath: [fail] });
// Marketplaces.
both("marketplace-add", ["marketplace", "add", " o/r "], { addMarketplace: [M] });
both("marketplace-add-sparse", ["marketplace", "add", "o/r"], { addMarketplace: [MARKETS[8]] }, { sparse: ["x", "y"], scope: "project" });
both("marketplace-add-sparse-none", ["marketplace", "add", "o/r"], { addMarketplace: [MARKETS[2]] }, { sparse: [] });
both("marketplace-add-fail", ["marketplace", "add", "o/r"], { addMarketplace: [fail] });
both("marketplace-list", ["marketplace", "list"], { getPluginsOverview: [overview({ marketplaces: MARKETS, diagnostics: [orphan] })] });
both("marketplace-list-none", ["marketplace", "list"], { getPluginsOverview: [overview()] });
both("marketplace-list-fail", ["marketplace", "list"], { getPluginsOverview: [fail] });
both("marketplace-remove", ["marketplace", "remove", " m "], { removeMarketplace: [null] });
both("marketplace-remove-fail", ["marketplace", "remove", "m"], { removeMarketplace: [fail] });
both("marketplace-update", ["marketplace", "update"], { updateMarketplace: [{ marketplaces: MARKETS, diagnostics: [plain] }] });
both("marketplace-update-one", ["marketplace", "update", " m "], { updateMarketplace: [{ marketplaces: [M], diagnostics: [] }] });
both("marketplace-update-blank", ["marketplace", "update", "  "], { updateMarketplace: [{ marketplaces: [], diagnostics: [] }] });
both("marketplace-update-errors", ["marketplace", "update"], { updateMarketplace: [{ marketplaces: [M], diagnostics: [plain, orphan] }] });
both("marketplace-update-fail", ["marketplace", "update"], { updateMarketplace: [fail] });
cases.push(["deps", ["list"], { listPlugins: [list([])] }, {}, {}, { userConfigPath: "/u/own.json", skipUserConfig: true }]);

const FUNCTIONS = ["addMarketplace", "getPluginsOverview", "installPlugin", "listPlugins", "removeMarketplace", "setPluginEnabled", "uninstallPlugin", "updateMarketplace", "updatePlugin", "validatePluginPath"];
const SYNCHRONOUS = new Set(["getPluginsOverview", "listPlugins"]);
const LOG: string[] = [];
for (const [name, args, answers = {}, flags = {}, options = {}, deps = {}, stdin = null] of cases) {
  let [stdout, stderr] = ["", ""];
  const calls: Json[] = [];
  const seams = Object.fromEntries(FUNCTIONS.map((key) => {
    let at = 0;
    const answer = ({ env, ...input }: Json) => {
      calls.push([key, input]);
      const given = answers[key];
      if (!given) throw new Error(`no answer for ${key}`);
      const next = given[Math.min(at++, given.length - 1)];
      if (next && "error" in next && !("id" in next)) throw new Error(next.error);
      if (next && "text" in next) throw next.text;
      return structuredClone(next);
    };
    return [key, SYNCHRONOUS.has(key) ? answer : async (input: Json) => answer(input)];
  }));
  const input: Json = new PassThrough();
  input.isTTY = stdin !== null;
  input.end(stdin ?? "");
  const output: Json = new PassThrough();
  output.write = (text: string) => { stdout += text; return true; };
  const ctx = { argv: ["plugins", ...args], stdin: input, stdout: output, stderr: { write: (text: string) => { stderr += text; return true; } } };
  const exit = await Promise.race([
    runPluginsCommand(ctx, options, { cwd: () => "/w/project", env: {}, ...seams, ...deps }, args, flags),
    new Promise((done) => setTimeout(() => done("pending"), 300)),
  ]);
  stderr = stderr.replace(/(\n {4}at .*)+/, "\nSTACK");
  const row = { case: name, args, flags, options, deps, stdin, answers, exit, stdout, stderr, calls };
  LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
}
const missing = LOG.filter((line) => line.includes("no answer for")).map((line) => JSON.parse(line).case);
writeFileSync(`${process.cwd()}/lanes/t23/plugins_command_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters, without an answer: ${missing.join(", ") || "none"}`);
process.exit(0);

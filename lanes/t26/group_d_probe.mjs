// Rows of the original for five files of group D: plugin-sync/pluginSyncPath.ts,
// plugins/installedPluginRoots.ts, runtime-tools/agentProxyEnv.ts, runtime-tools/clientPlatform.ts
// and session/taskChangeSummary.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_d_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_d_probe.mjs record
//
// Every path, address and name is invented; the working directory stands as /cwd. The one file that
// the probe writes for the reader of installed plugins lies under target/t26/probe-scratch.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];
const CWD = process.cwd();
const masked = (text) => text.replaceAll(CWD, "/cwd");
const attempt = (work) => {
  try {
    return { answer: masked(work()) };
  } catch (error) {
    return { error: masked(error.message) };
  }
};

// plugin-sync/pluginSyncPath.ts
const sync = await import(`${SERVICES}/plugin-sync/pluginSyncPath.ts`);
const PATHS = [
  "a", "a/b", "a/b/", "a/b//", "/a", "//a", "/", "", ".", "..", "a/..", "a/./b", "a//b", "../a", "a/../..", "a\\b", "\\a", "C:/a", "c:a", "C:", "1:/a",
  "...", "..a", "a/..b", " ", " a", "a ", "a\nb", "\u00e9/\u4e2d", "a:b", "~/a", "\ta", "a/b/c.txt",
];
for (const path of PATHS) {
  rows.push({ kind: "sync-normalize", path, ...attempt(() => sync.normalizePluginSyncRelativePath(path)) });
  for (const root of ["/r/plugin", "/r/plugin/", "/", "rel/root", "", "/r/../s"]) {
    rows.push({ kind: "sync-within", root, path, ...attempt(() => sync.resolvePluginSyncPathWithin(root, path)) });
  }
}
rows.push({ kind: "sync-normalize", path: "/a", label: "own label", ...attempt(() => sync.normalizePluginSyncRelativePath("/a", { unsafePathLabel: "own label" })) });
rows.push({ kind: "sync-normalize", path: "/a", label: "", ...attempt(() => sync.normalizePluginSyncRelativePath("/a", { unsafePathLabel: "" })) });
rows.push({ kind: "sync-within", root: "/r", path: "..", label: "own label", ...attempt(() => sync.resolvePluginSyncPathWithin("/r", "..", { unsafePathLabel: "own label" })) });

// plugins/installedPluginRoots.ts; raw null is a file that is not there.
const { readInstalledPluginRoots } = await import(`${SERVICES}/plugins/installedPluginRoots.ts`);
const scratch = fileURLToPath(new URL("../../../target/t26/probe-scratch/installed-plugins", import.meta.url));
mkdirSync(scratch, { recursive: true });
const plugin = (over) => ({ id: "p", marketplace: "m", installPath: "/i/p", ...over });
const list = (...plugins) => JSON.stringify({ plugins });
const RAWS = [
  null, "", "{", "[]", "null", "1", "{}", '{"plugins":{}}', '{"plugins":null}', '{"plugins":[]}', `\ufeff${list(plugin({}))}`, ` ${list(plugin({}))}\n`,
  list(plugin({})), list(plugin({ id: " p " }), plugin({ marketplace: "\tm\n" }), plugin({ installPath: " /i/q " })),
  list(plugin({ id: "" }), plugin({ id: " " }), plugin({ id: 1 }), plugin({ id: undefined }), plugin({ id: null }), plugin({ id: "last" })),
  list(plugin({ marketplace: "" }), plugin({ marketplace: ["m"] }), plugin({ marketplace: "last" })),
  list(plugin({ installPath: "" }), plugin({ installPath: "i/p" }), plugin({ installPath: "./i" }), plugin({ installPath: "~/i" }), plugin({ installPath: "C:\\i" }), plugin({ installPath: "/" })),
  list(null, 1, "p", [plugin({})], {}, plugin({ enabled: true, version: "1" })), list(plugin({}), plugin({})),
  '{"plugins":[],"plugins":[{"id":"p","marketplace":"m","installPath":"/i/\\u00e9"}]}',
];
for (const raw of RAWS) {
  if (raw !== null) writeFileSync(`${scratch}/installed_plugins.json`, raw);
  rows.push({ kind: "installed", raw, answer: await readInstalledPluginRoots(raw === null ? `${scratch}/none` : scratch) });
}

// runtime-tools/agentProxyEnv.ts; an absent value is a row without the member.
const proxy = await import(`${SERVICES}/runtime-tools/agentProxyEnv.ts`);
const VALUES = [
  undefined, "", "   ", "http://127.0.0.1:7890", "127.0.0.1:7890", "socks5://127.0.0.1:1080", " 127.0.0.1:1 ", "HTTPS://h:1", "h://", "h:/x", "1h://x", "a+b.c-d://x", "a_b://x",
  "://x", "user:invented@h:1", " localhost, 127.0.0.1 ,.example.com ", ",", " , ,", "a,,b", "*", "\ufeffa\u00a0,b", "/c/root-ca.pem", " /c/root-ca.pem ", "https://origin.example", " remote:ssh:host:/repo ",
];
for (const [name, call] of Object.entries({
  proxy: proxy.buildAgentProxyEnv, caCert: proxy.buildAgentCaCertEnv, noProxy: proxy.buildAgentNoProxyEnv,
  endpointOrigin: proxy.buildAgentEndpointOriginEnv, workspaceIdentity: proxy.buildAgentWorkspaceIdentityEnv,
})) {
  for (const value of VALUES) rows.push({ kind: "agent-env", name, value, answer: Object.entries(call(value)) });
}
for (const input of [
  {}, { httpProxy: "http://127.0.0.1:7890", noProxy: "localhost,127.0.0.1", caCertPath: "/c/root-ca.pem" }, { httpProxy: "http://127.0.0.1:7890" },
  { caCertPath: " /c/root-ca.pem " }, { noProxy: "a, b" }, { httpProxy: " ", noProxy: ",", caCertPath: "" },
]) {
  rows.push({ kind: "agent-runtime-env", input, answer: Object.entries(proxy.buildAgentRuntimeEnv(input)) });
}

// runtime-tools/clientPlatform.ts; `env` holds the override variables that are set.
const client = await import(`${SERVICES}/runtime-tools/clientPlatform.ts`);
const [TARGET, ARCH, CLIENT] = ["ZCODE_TEST_RELEASE_TARGET", "ZCODE_TEST_RELEASE_ARCH", "ZCODE_TEST_CLIENT_CONFIG_PLATFORM"];
for (const env of [{}, { [TARGET]: " own " }, { [ARCH]: "own" }, { [CLIENT]: "own-own" }, { [TARGET]: "", [ARCH]: "  ", [CLIENT]: "\t" }, { [TARGET]: "t", [ARCH]: "a" }]) {
  for (const name of [TARGET, ARCH, CLIENT]) {
    if (env[name] === undefined) delete process.env[name];
    else process.env[name] = env[name];
  }
  for (const [platform, arch] of [["linux", "x64"], ["darwin", "arm64"], ["win32", "ia32"], ["freebsd", "riscv64"], ["", ""], ["constructor", "toString"]]) {
    rows.push({
      kind: "client-platform", env, platform, arch,
      target: String(client.resolveReleaseTarget(platform)), releaseArch: String(client.resolveReleaseArch(arch)), client: client.resolveClientConfigPlatform(platform, arch),
    });
  }
}

// session/taskChangeSummary.ts
const task = await import(`${SERVICES}/session/taskChangeSummary.ts`);
const snap = (path, beforeContent, afterContent, writeCount = 1) => ({ path, beforeContent, afterContent, writeCount });
const turn = (turnIndex, ...snapshots) => ({ turnIndex, snapshots });
const A = "/repo/src/a.ts";
const B = "/repo/src/b.ts";
for (const changes of [
  undefined, [], [turn(0)], [turn(0), turn(1)],
  [turn(0, snap(A, "line1\nline2\n", "line1\nline2\nline3\n")), turn(1, snap(A, "line1\nline2\nline3\n", "line0\nline1\nline2\nline3\n", 2), snap(B, null, "new file\n"))],
  [turn(0, snap(A, "same\n", "changed\n")), turn(1, snap(A, "changed\n", "same\n"))],
  [turn(0, snap(A, "line1\n", "line1\nline2\n"), snap(A, "line1\nline2\n", "line1\nline2\nline3\n"))],
  [turn(0, snap(A, "same\n", "same\n"))],
  [turn(3, snap(B, "x\n", "")), turn(1), turn(2, snap(A, null, ""))],
  [turn(1, snap(A, null, "1\n")), turn(0, snap(A, "1\n", "1\n2\n")), turn(1, snap(B, null, "1\n2\n3\n"))],
  [turn(0, ...["/b", "/B", "/a", "/A", "/a-b", "/a_b", "/ab", "/a/b", "/a.b", "/\u00e9", "/e", "/f", "/10", "/9", "", " ", "/a b", "/\u4e2d"].map((path) => snap(path, null, "1\n")))],
]) {
  rows.push({
    kind: "task-changes", ...(changes ? { changes } : {}),
    perTurn: [...task.buildPerTurnChangeSummaries(changes)], whole: task.buildTaskChangeSummary(changes) ?? null,
  });
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = new URL("./group_d_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const kind of ["sync-normalize", "sync-within", "installed", "agent-env", "agent-runtime-env", "client-platform", "task-changes"]) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(4, all.length - 1)]).slice(0, 700));
  }
  console.log("rows that name the machine:", rows.filter((it) => /home|media|NVMe/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

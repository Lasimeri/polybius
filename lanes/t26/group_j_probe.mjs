// Rows of the original for six files of group J: providers/api/apiKeyHeaders.ts,
// providers/api/networkErrorClassifier.ts, remote-projects/validation.ts,
// session/automationIntervalCarrier.ts, session/claude-native/importedClaudeTaskFileFilter.ts,
// session/mcpWorkspaceScope.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_j_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_j_probe.mjs record
//
// Every key, address and text is invented. SCRATCH stands for a directory that exists.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./group_j_probe.out", import.meta.url);

// apiKeyHeaders.ts
const { normalizeApiKeyForHeader } = await import(`${SRC}/providers/api/apiKeyHeaders.ts`);
for (const value of [
  "", "   ", "plain-key", "  plain-key  ", "Bearer plain-key", "bearer\tplain-key", "BEARER   plain-key",
  "Bearer", "Bearer ", "Bearerplain", "Bearer Bearer plain-key", "\u00a0Bearer\u3000plain-key\ufeff",
  "abcdefgh.ijklmnop", "abcdefg.ijklmnop", "abcdefgh.ijklmno", "abcdefgh.ijklmnop.qrstuvwx",
  "abc.abcdefgh.ijklmnop", "my key is abcdefgh.ijklmnop, keep it", "Bearer abcdefgh.ijklmnop\u5907\u6ce8",
  "\u5907\u6ce8abcdefgh.ijklmnop", "plain-key\u5907\u6ce8", "\u5907\u6ce8plain-key", "plain key", "plain\nkey",
  "a!\"#$%&'()*+,/:;<=>?@[]^`{|}~z", "plain\u007fkey", "plain\u00e9key", "\u0001plain", "ab_cd-ef.gh_ij-kl",
  "x abcdefgh. abcdefgh.ijklmnop",
]) rows.push({ kind: "api-key", value, answer: normalizeApiKeyForHeader(value) });

// networkErrorClassifier.ts: a spec is the error's own JSON form.
const net = await import(`${SRC}/providers/api/networkErrorClassifier.ts`);
const judge = (error) => ({
  codes: net.getNetworkErrorCodes(error),
  failure: net.isNetworkFailure(error),
  retryable: net.isRetryableConnectionEstablishmentError(error),
});
const CODES = [
  "UND_ERR_CONNECT_TIMEOUT", "UND_ERR_CONNECT_ERROR", "ENOTFOUND", "ETIMEDOUT", "ENETUNREACH", "EHOSTUNREACH",
  "ECONNREFUSED", "ECONNRESET", "UND_ERR_HEADERS_TIMEOUT", "UND_ERR_BODY_TIMEOUT", "UND_ERR_SOCKET", "EPIPE",
  "ECONNABORTED", "ABORT_ERR", "ERR_INVALID_URL", "CERT_HAS_EXPIRED", "econnreset", "",
];
const TLS = "Client network socket disconnected before secure TLS connection was established";
for (const error of [
  ...CODES.map((code) => ({ code })),
  ...CODES.map((code) => ({ message: "fetch failed", cause: { code, message: "the cause" } })),
  { code: "ETIMEDOUT", message: "connect ETIMEDOUT 127.0.0.1:443" },
  { code: "ETIMEDOUT", message: "CONNECT etimedout" },
  { code: "ETIMEDOUT", message: "All connection attempts timed out" },
  { code: "ETIMEDOUT", message: "read ETIMEDOUT" },
  { code: "ETIMEDOUT", message: "connect  ETIMEDOUT" },
  { message: "connect ETIMEDOUT 127.0.0.1:443" },
  { message: "connection attempts timed out", cause: { code: "ETIMEDOUT" } },
  { code: "ETIMEDOUT", message: TLS },
  { code: "ECONNRESET", message: TLS },
  { code: "ECONNRESET", message: TLS.toUpperCase() },
  { code: "ECONNRESET", message: "read ECONNRESET" },
  { code: "ECONNRESET", message: "connect ETIMEDOUT" },
  { errors: [{ code: "ENETUNREACH" }, { code: "ETIMEDOUT" }, { code: "ENETUNREACH" }] },
  { code: "EPIPE", errors: [{ cause: { errors: [{ code: "ECONNREFUSED" }] } }] },
  { code: "b", cause: { code: "B", cause: { code: "a", cause: { code: "_" } } } },
  { code: 1, message: 2 }, { code: null, cause: null }, { cause: "ECONNRESET" }, { errors: "ECONNRESET" },
  { errors: { code: "ECONNRESET" } }, { errors: ["ECONNRESET", null, 1] }, {}, [], [{ code: "ECONNRESET" }],
  null, "ECONNRESET", 1, true,
]) rows.push({ kind: "net-error", error, ...judge(error) });
{
  // The same tree with a link back to its root: `error` is the row without that link.
  const error = { code: "EPIPE", cause: { code: "ECONNRESET", message: TLS } };
  const looped = structuredClone(error);
  looped.cause.cause = looped;
  looped.cause.errors = [looped.cause, looped];
  rows.push({ kind: "net-error", looped: true, error, ...judge(looped) });
}

// remote-projects/validation.ts
const schemas = await import(`${SRC}/remote-projects/validation.ts`);
const check = (name, schema, input) => {
  const result = schema.safeParse(input);
  rows.push({
    kind: "schema", name, input,
    ...(result.success
      ? { value: result.data }
      : { issues: result.error.issues.map((it) => ({ code: it.code, path: it.path, message: it.message })) }),
  });
};
for (const input of ["a", "  a  ", "", "   ", "\u3000a\ufeff", 1, null]) check("text", schemas.text, input);
const SSH = { kind: "ssh", host: "host.example", username: "user" };
for (const input of [
  SSH, { ...SSH, host: " host.example " }, { ...SSH, host: " " }, { kind: "ssh" }, { ...SSH, port: 1 },
  { ...SSH, port: 65535 }, { ...SSH, port: 0 }, { ...SSH, port: 65536 }, { ...SSH, port: 22.5 }, { ...SSH, port: "22" },
  { ...SSH, sshConfigAlias: "", privateKeyPath: " key " }, { ...SSH, passwordCredentialKey: "" },
  { ...SSH, privateKeyPassphraseCredentialKey: " ref " }, { ...SSH, assetInstallMode: "remote-download" },
  { ...SSH, assetInstallMode: "local-download-upload" }, { ...SSH, assetInstallMode: "other" },
  { ...SSH, resourcePackages: {} }, { ...SSH, resourcePackages: { selectedPackageIds: ["", "a"] } },
  { ...SSH, resourcePackages: { selectedPackageIds: [1] } }, { ...SSH, resourcePackages: { other: 1 } },
  { ...SSH, other: 1, another: 2 }, { ...SSH, port: null },
  { kind: "wsl" }, { kind: "wsl", distro: " Debian ", user: "user" }, { kind: "wsl", distro: "" }, { kind: "wsl", host: "a" },
  { kind: "docker", container: " box " }, { kind: "docker" }, { kind: "docker", container: "" },
  { kind: "server", url: "http://127.0.0.1:8080/path" }, { kind: "server", url: " http://127.0.0.1 " },
  { kind: "server", url: "ws://127.0.0.1" }, { kind: "server", url: "127.0.0.1:8080" }, { kind: "server", url: "" },
  { kind: "server", url: "not a url" }, { kind: "server" },
  { kind: "server", url: "http://127.0.0.1", name: " n ", workspacePath: "/w", serverId: "id", tokenCredentialKey: "ref" },
  { kind: "server", url: "http://127.0.0.1", name: "" }, { kind: "other" }, { host: "a" }, {}, [], null, "ssh",
]) check("target", schemas.targetSchema, input);
const root = (rootPath, position, isPrimary) => ({ rootPath, position, isPrimary });
for (const input of [
  root("/a", 0, true), root(" /a ", 3, false), root("", 0, true), root("/a", -1, true), root("/a", 1.5, true),
  root("/a", "0", true), root("/a", 0, 1), { rootPath: "/a" }, { ...root("/a", 0, true), other: 1 }, null,
]) check("root", schemas.rootSchema, input);
const cache = (...roots) => ({ projectId: "project", name: "name", roots });
for (const input of [
  cache(), cache(root("/a", 0, true)), cache(root("/a", 0, false)), cache(root("/a", 0, true), root("/b", 1, false)),
  cache(root("/a", 0, true), root("/b", 1, true)), cache(root("/a", 0, true), root("/a", 1, false)),
  cache(root("/a", 0, true), root(" /a ", 1, false)), cache(root("", 0, false)), { ...cache(), name: " " },
  { ...cache(root("/a", 0, false)), other: 1 }, { projectId: "project", name: "name" }, null,
]) check("cache", schemas.cacheSchema, input);

// automationIntervalCarrier.ts: NaN and the infinities are written as their names.
const carrier = await import(`${SRC}/session/automationIntervalCarrier.ts`);
const RULE = { unit: "hour", interval: 2, hour: 0, minute: 0, anchorAt: 0 };
const number = (it) => (typeof it === "string" ? Number(it) : it);
for (const input of [
  {}, { intervalUnit: "hour" }, { interval: 1 }, { interval: 0 }, { intervalUnit: "hour", interval: 1 },
  { intervalUnit: "hour", interval: 200 }, { intervalUnit: "hour", interval: 201 }, { intervalUnit: "hour", interval: 0 },
  { intervalUnit: "hour", interval: -1 }, { intervalUnit: "hour", interval: 1.5 }, { intervalUnit: "hour", interval: "NaN" },
  { intervalUnit: "hour", interval: "Infinity" }, { intervalUnit: "hour", interval: 1, relativeDelayMinutes: 0 },
  { intervalUnit: "hour", interval: 1, relativeDelayMinutes: 5, scheduleRule: RULE },
  { intervalUnit: "hour", interval: 1, scheduleRule: RULE }, { intervalUnit: "hour", interval: 1, scheduleRule: null },
  { intervalUnit: "hour", interval: 1, scheduleRule: null, recurring: false },
  { intervalUnit: "hour", interval: 1, recurring: false }, { intervalUnit: "hour", interval: 1, recurring: true },
  { intervalUnit: "hour", interval: 1, recurring: false, maxRuns: 1 }, { intervalUnit: "hour", interval: 1, maxRuns: 0 },
  { intervalUnit: "hour", interval: 1, maxRuns: "NaN" }, { intervalUnit: "hour", interval: 1, maxRuns: null },
  { intervalUnit: "hour", interval: 300, relativeDelayMinutes: 5 },
  { scheduleRule: RULE, relativeDelayMinutes: 5, recurring: false, maxRuns: 3 }, { scheduleRule: null, maxRuns: 1 },
]) {
  const given = { ...input };
  for (const key of ["interval", "maxRuns"]) if (key in given) given[key] = number(given[key]);
  let error = null;
  try {
    carrier.assertValidAutomationIntervalCarrier(given);
  } catch (it) {
    error = { name: it.name, message: it.message };
  }
  rows.push({ kind: "carrier", input, error });
}
for (const params of [
  {}, { title: "title", recurring: false, maxRuns: 3 }, { maxRuns: null, recurring: true },
  { intervalUnit: "day", interval: 3, scheduleRule: null, endAt: null, prompt: "prompt" },
]) rows.push({ kind: "force", params, answer: carrier.forceIntervalCarrierRecurring(params) });

// importedClaudeTaskFileFilter.ts: `text` is the answer's JSON, for the order of its keys.
const filter = await import(`${SRC}/session/claude-native/importedClaudeTaskFileFilter.ts`);
const PATHS = filter.DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS;
rows.push({ kind: "filter-paths", paths: PATHS });
const TASK = {
  id: "task", meta: { a: 1, mode: "m", model: "x", provider: "p", b: 2, c: 3 },
  messages: [{ id: 1, model: "x", text: "t", end: true }, { model: null }, "model", [{ model: "x" }], null], tail: 0,
};
const LETTERS = { a: 1, b: { c: [{ d: 1, e: 2, f: 3 }, { d: 4 }], g: 5 }, "": { h: 6 }, "i[]": 7, j: [[{ k: 8 }]], l: 9 };
for (const [input, paths] of [
  [TASK, PATHS], [{ meta: null, messages: {} }, PATHS], [{ meta: [1], messages: "model" }, PATHS], [[TASK], PATHS],
  [null, PATHS], ["text", PATHS], [1, PATHS], [LETTERS, []],
  ...["", "a", "b", "b.c", "b.c[].d", "b.c[]", "b.c.d", "b.c.0", "b[].g", ".h", "[]", "[].h", "i[]", "j[].k", "j[][].k",
    "j[].[]", "a.x", "x.y", "b.", "b..g", "b.g.", "b.toString", "b.c[].x"].map((path) => [LETTERS, [path]]),
  [LETTERS, ["a", "b.c[].e", "b.g", "a"]],
]) {
  const before = JSON.stringify(input);
  const text = JSON.stringify(filter.filterImportedClaudeTaskFilePaths(input, paths));
  rows.push({ kind: "filter", input, paths, text, untouched: JSON.stringify(input) === before });
}

// mcpWorkspaceScope.ts
const { appendWorkspaceToFilesystemMcpServers } = await import(`${SRC}/session/mcpWorkspaceScope.ts`);
const scratch = fileURLToPath(new URL("./scratch/home", import.meta.url));
const PACKAGE = "@modelcontextprotocol/server-filesystem";
const swap = (value, from, to) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value).replaceAll(from, to)));
const local = (args, name = "filesystem") => ({ name, command: "npx", args, env: [] });
const remote = { name: "filesystem", type: "http", url: "http://127.0.0.1/mcp", headers: [] };
for (const [servers, workspace] of [
  [undefined, "SCRATCH"], [[], "SCRATCH"], [[local(["-y", PACKAGE, "/fixture/desktop"])], "SCRATCH"],
  [[local(["-y", PACKAGE, "SCRATCH"])], "SCRATCH"], [[local(["-y", PACKAGE, "SCRATCH/"])], "SCRATCH"],
  [[local(["-y", PACKAGE, " SCRATCH//// "])], "SCRATCH"], [[local([PACKAGE, "SCRATCH/x/.."])], "SCRATCH"],
  [[local([PACKAGE, "SCRATCH\\"])], "SCRATCH"], [[local([PACKAGE, "SCRATCH/x"])], "SCRATCH"],
  [[local([PACKAGE])], "SCRATCH/"], [[local([PACKAGE, "SCRATCH"])], "\u3000SCRATCH/./ "], [[local([PACKAGE])], "  SCRATCH\ufeff"],
  [[local([`${PACKAGE}@1.0.0`])], "SCRATCH"], [[local(["other"])], "SCRATCH"], [[local([])], "SCRATCH"],
  [[local([PACKAGE], "Filesystem")], "SCRATCH"], [[remote], "SCRATCH"],
  [[remote, local([PACKAGE]), local(["other"], "other"), local([PACKAGE, "SCRATCH"])], "SCRATCH"],
  [[{ ...local([PACKAGE]), env: [{ name: "NAME", value: "value" }], timeoutMs: 5 }], "SCRATCH"],
  [[local([PACKAGE])], ""], [[local([PACKAGE])], "  "], [[local([PACKAGE])], "SCRATCH/missing"], [[local([PACKAGE])], "SCRATCH\u0000x"],
  [[local([PACKAGE, "/"])], "/"], [[local([PACKAGE, ""])], "/"], [[local([PACKAGE, "./"])], "."], [[local([PACKAGE, ""])], "."],
]) {
  const given = swap(servers, "SCRATCH", scratch);
  const answer = appendWorkspaceToFilesystemMcpServers(given, workspace.replaceAll("SCRATCH", scratch));
  rows.push({ kind: "mcp-scope", servers: servers ?? null, workspace, same: answer === given, answer: swap(answer, scratch, "SCRATCH") ?? null });
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(2, all.length - 1)]).slice(0, 700));
  }
  console.log("rows that name the machine:", rows.filter((it) => /\/home|media|NVMe/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

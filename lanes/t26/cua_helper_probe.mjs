// Rows of the original for packages/zcode-cua/{broker-helper-constants,broker,broker-server}.js and
// packages/services/src/cua-permission-broker/cuaHelperInstaller.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/cua_helper_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/cua_helper_probe.mjs record
//
// Nothing is installed and nothing is started: the readers and the factories are doubles. Every
// path and text is invented. A field that is absent in a row is `undefined` in the original.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const BUILD = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./cua_helper_probe.out", import.meta.url);
const failure = (error) => ({ name: error.name, message: error.message, code: error.code, details: error.details });
const constants = await import(`${BUILD}/zcode-cua/broker-helper-constants.js`);
const broker = await import(`${BUILD}/zcode-cua/broker.js`);
const server = await import(`${BUILD}/zcode-cua/broker-server.js`);
const service = await import(`${BUILD}/services/src/cua-permission-broker/cuaHelperInstaller.ts`);

const outcome = async (call) => {
  try {
    return { answer: await call() };
  } catch (error) {
    return { error: failure(error) };
  }
};
const take = async (kind, module, name, ...args) => rows.push({ kind, name, args, ...(await outcome(() => module[name](...args))) });

for (const [name, value] of Object.entries(constants)) rows.push({ kind: "constant", name, value });
for (const name of ["BROKER_SOCKET_ENV", "BROKER_UNAVAILABLE_ENV"]) rows.push({ kind: "constant", name, value: broker[name] });
for (const name of ["HELPER_ADDON_ENV", "WINDOWS_DEV_CONTROL_PROTOCOL"]) rows.push({ kind: "constant", name, value: server[name] });

// broker.js: the errors.
for (const type of ["BrokerError", "CuaHelperError"]) {
  for (const args of [[], ["text"], [""], ["text", { code: "own" }], ["text", { code: "" }], ["text", { code: "own", details: { a: 1 } }], ["text", { details: null }]]) {
    const error = new broker[type](...args);
    rows.push({ kind: "error", name: type, args, is: broker.isCuaHelperError(error), error: failure(error) });
  }
}
rows.push({ kind: "error", name: "Error", args: ["text"], is: broker.isCuaHelperError(new Error("text")), error: failure(new Error("text")) });
for (const name of ["notAuthorized", "notSelectable", "notSettable", "elementUnavailable", "actionUnavailable", "foregroundRequired"]) {
  for (const args of [[], ["text"], ["", [1]]]) rows.push({ kind: "factory", name, args, error: failure(broker[name](...args)) });
}

// broker.js: the functions.
await take("broker", broker, "callBrokerMethod", { socketPath: "/s", method: "click" });
await take("broker", broker, "probeHelperHealth", "/s", {});
await take("broker", broker, "dispatchRequest", {}, { method: "click" });
await take("broker", broker, "handleRequestLine", {}, "{}");
for (const line of ["", "{}", '{"method":"click"}']) await take("broker", broker, "parseRequestLine", line);
for (const method of ["", "click", "health"]) {
  await take("broker", broker, "isBrokerMethod", method);
  await take("broker", broker, "isReadOnlyBrokerMethod", method);
}
const line = (name, args, response) => rows.push({ kind: "response", name, args, line: broker.serializeResponse(response) });
for (const args of [[], [null], [1.5], [1e21], [{ z: 1, 7: "x", a: [null, true] }], ["\u2028\u00e4\"\\\n\u0001"]]) line("okResponse", args, broker.okResponse(...args));
for (const args of [["text"], ["", { code: "own" }], ["text", { code: "" }]]) line("errorResponse", args, broker.errorResponse(...args));
line("errorResponseFromException", ["text"], broker.errorResponseFromException(new broker.BrokerError("text", { code: "own" })));

// broker.js: the socket path. The random name is held by its form.
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/;
const inside = (processEnv, call) => {
  for (const name of ["TMPDIR", "TMP", "TEMP", broker.BROKER_SOCKET_ENV]) delete process.env[name];
  Object.assign(process.env, processEnv);
  return call().replace(UUID, "UUID");
};
const NAMED = { [broker.BROKER_SOCKET_ENV]: "/named.sock" };
for (const processEnv of [{}, { TMPDIR: "/work/" }, { TMPDIR: "/work", ...NAMED }]) {
  for (const options of [undefined, {}, { dir: "/own" }, { dir: "/own//a/../b/" }, { dir: "" }, { env: {} }, { env: NAMED }, { dir: "/own", env: { [broker.BROKER_SOCKET_ENV]: " /spaced " } }, { dir: "/own", env: { [broker.BROKER_SOCKET_ENV]: " \ufeff" } }]) {
    for (const name of ["mintBrokerSocketPath", "resolveBrokerSocketPath"]) {
      rows.push({ kind: "socket", name, processEnv, options, answer: inside(processEnv, () => broker[name](options)) });
    }
  }
}

// broker-server.js: the inert functions.
const SERVERS = [{ name: "a", command: "b" }, {}];
for (const [name, ...args] of [
  ["buildHelperOpenArgs", { app: "/a" }, 7], ["resolveHelperPermissionSubjectIdentity", "/a"], ["isCuaLocalDevelopmentRuntime", {}, true],
  ["cuaBrokerRefreshMarkerPath", "/s"], ["publishCuaBrokerRefreshMarker", "/s", {}], ["loadRealNativeAddon"], ["resolvePackagedNativeAddonPath"],
  ["resolveInTreeAddonPath"], ["createAxReadOnlyMethods", {}], ["roleToKind", "button"], ["isOfficialCuaPluginEnabledForWorkspace", {}],
  ["waitForCuaHelperStartup", "handle", 5], ["isPotentialZCodeCuaAgentMcpServer", { name: "computer-use" }], ["isScreenCaptureProbeSuccess", { ok: true }],
  ["markCuaProductHelperAgentEnvUnavailable", {}], ["hasCuaProductHelperAgentEnvUnavailable", {}], ["clearCuaProductHelperAgentEnvUnavailable", {}],
  ["reapOrphanedHelpers", {}], ["requestHelperAccessibilityPermissionViaLaunchServices"], ["requestHelperScreenRecordingPermissionViaLaunchServices"],
  ["resolveHelperAppName", {}], ["resolveCuaHelperInstallRoot", {}], ["standaloneHelperCandidatePaths", {}],
  ["injectPermissionBrokerAgentMcpServers", SERVERS, {}], ["injectPermissionBrokerAgentMcpServers"],
]) await take("server", server, name, ...args);
rows.push({ kind: "server", name: "ROLE_TO_KIND", args: [], answer: server.ROLE_TO_KIND });
for (const name of Object.keys(server.defaultCuaHelperVerifierDependencies)) await take("verifier", server.defaultCuaHelperVerifierDependencies, name, "/a");
for (const name of ["ensureInstalled", "verifyInstalled"]) await take("own-installer", server.createCuaHelperInstaller({}), name, "/a");

const host = server.createProductCuaHelperHost({});
for (const name of ["running", "socketPath", "pluginAuthority", "reservedTransport", "restartAfterCurrentStartPreservingTransport"]) rows.push({ kind: "host-member", name, answer: host[name] });
for (const name of Object.keys(host).filter((it) => typeof host[it] === "function")) await take("host", host, name);
const resolver = server.createCuaProductMcpServerResolver(host, {});
await take("resolver", resolver, "resolveMcpServers", SERVERS, {});
await take("resolver", resolver, "resolveMcpServers");
await take("resolver", resolver, "restart");
await take("resolver", resolver, "restartAfterPermissionGrant", "id");

// broker-server.js: the lifecycle. `calls` holds what each step handed to the dispose function.
const acquire = (create, admitted) => ({ op: "acquire", create, admitted });
const dispose = (managed) => ({ op: "dispose", managed });
for (const [disposer, steps] of [
  ["works", [acquire("a"), acquire("b"), dispose()]], ["works", [acquire("a"), acquire(undefined), dispose()]],
  ["works", [acquire("a"), acquire("b", false), dispose("c")]], ["works", [acquire("a", true), dispose(), dispose(), acquire("b")]],
  ["works", [dispose()]], ["absent", [acquire("a"), dispose()]], ["fails", [acquire("a"), dispose()]],
]) {
  let calls = [];
  const taken = (managed) => {
    calls.push(managed ?? null);
    if (disposer === "fails") throw new Error("the disposer failed");
  };
  const manager = new server.CuaHelperLifecycleManager(disposer === "absent" ? undefined : taken);
  const lines = [];
  for (const step of steps) {
    calls = [];
    let created = 0;
    const result = await outcome(() =>
      step.op === "dispose"
        ? manager.dispose(step.managed)
        : manager.acquire({ create: () => (created++, step.create), isAdmitted: step.admitted === undefined ? undefined : () => step.admitted }),
    );
    lines.push({ ...result, created, calls, peek: manager.peek(), disposed: manager.disposed });
  }
  rows.push({ kind: "lifecycle", disposer, steps, lines });
}

// cuaHelperInstaller.ts.
const ARCHS = ["x86_64", "X86_64", " amd64\n", "x64", "AMD64", "arm64", "aarch64", "AArch64 ", "arm64e", " i386 ", "PPC", "", "  ", "\ufeffx64\u00a0", "\u0085x64", "x86-64", "x86_64 arm64"];
for (const raw of ARCHS) rows.push({ kind: "arch", raw, answer: service.normalizeCuaHelperArch(raw) });
const LISTS = [[], ["x86_64", "arm64"], ["x86_64", "x64", "amd64"], ["arm64", "", " ", "aarch64", "arm64e"], ["PPC", "ppc", "PPC "], ARCHS];
for (const archs of LISTS) rows.push({ kind: "archs", archs, answer: service.normalizeCuaHelperArchs(archs) });
for (const archs of [undefined, ...LISTS.slice(1, 4), "fails"]) {
  const asked = [];
  const readExecutableArchs = async (path) => {
    asked.push(path);
    if (archs === "fails") throw new Error("the reader failed");
    return archs;
  };
  const verifyCodeSignature = async () => {};
  const options = { env: { A: "b" }, bundledAppPath: "/bundled", plan: { step: 1 } };
  if (archs !== undefined) options.dependencies = { readExecutableArchs, verifyCodeSignature };
  let given;
  const installer = service.createCanonicalCuaHelperInstaller(options, (it) => {
    given = it;
    return { ensureInstalled: async () => "/installed", verifyInstalled: async () => {} };
  });
  rows.push({
    kind: "installer", archs,
    given: { env: given.env, bundledAppPath: given.bundledAppPath, plan: given.plan, dependencies: Object.keys(given.dependencies) },
    keepsSignature: given.dependencies.verifyCodeSignature === (archs === undefined ? undefined : verifyCodeSignature),
    installed: await installer.ensureInstalled(),
    read: await outcome(() => given.dependencies.readExecutableArchs("/a")), asked,
    unasked: await outcome(() => service.createCanonicalCuaHelperInstaller(options).ensureInstalled()),
  });
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(kind, all.length, "errors", all.filter((it) => it.error).length, ascii(all.at(-1)).slice(0, 600));
  }
  console.log("rows that name the machine:", rows.filter((it) => /media|NVMe|home/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "again-before-its-commit" || (process.argv[2] === "record" && !existsSync(out))) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

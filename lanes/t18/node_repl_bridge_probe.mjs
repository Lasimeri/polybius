// Lane t18: the browser's bridge of the original's node_repl host (packages/node-repl-host/src/
// browser-bridge.ts) against a scripted broker on a socket of the probe's own. The file is bundled by
// esbuild with the options of the original's build script, into target/t18/probe-scratch. The rows hold
// errors of node's sockets and of its engine: node 24.14.0, which the original pins, is not measured.
//
// A row holds what the bridge was asked (`call`), the variables it saw (`env`, SOCKET is the peer's path),
// what the peer did (`peer`, a list of steps; ID in a text is the id of the request), the line that
// arrived (`request`, its id as ID), the outcome, and what the session was told (`session`).
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_bridge_probe.mjs one|record
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("node_repl_bridge_probe");
const mode = process.argv[2];
if (mode !== "one" && mode !== "record") {
  console.error("node_repl_bridge_probe: one or record");
  process.exit(1);
}
const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const host = `${built}/apps/zcode-cli/packages/node-repl-host`;
const scratch = `${base}/target/t18/probe-scratch/node_repl_bridge`;
mkdirSync(`${scratch}/tmp`, { recursive: true });
process.env.TMPDIR = `${scratch}/tmp`;
const { build } = await import(pathToFileURL(`${built}/node_modules/esbuild/lib/main.js`).href);
const outfile = `${scratch}/browser-bridge.mjs`;
await build({
  bundle: true,
  entryPoints: [`${host}/src/browser-bridge.ts`],
  format: "esm",
  legalComments: "none",
  outfile,
  platform: "node",
  target: "node24",
});
const { createBrowserBridgeGlobals } = await import(pathToFileURL(outfile).href);

const versionOf = (path) => JSON.parse(readFileSync(`${path}/package.json`, "utf8")).version;
const facts = {
  runtime: "node",
  runtime_version: process.versions.node,
  not_measured: "node 24.14.0, which the original pins",
  original: "source bundled by the probe with esbuild",
  host_version: versionOf(host),
  esbuild_version: versionOf(`${built}/node_modules/esbuild`),
  zod_version: versionOf(createRequire(`${built}/packages/shared/package.json`).resolve("zod/package.json").replace(/\/package\.json$/, "")),
};
const SOCKET = "ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET";
const TOKEN = "ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN";
const socketPath = `${scratch}/p.sock`;
const plainFile = `${scratch}/plain`;
writeFileSync(plainFile, "");
const places = { SOCKET: socketPath, PLAIN: plainFile, NOWHERE: `${scratch}/nowhere.sock`, LONG: `${scratch}/${"x".repeat(200)}` };
const masked = (text) =>
  Object.entries(places)
    .sort(([, left], [, right]) => right.length - left.length)
    .reduce((it, [name, path]) => it.replaceAll(path, name), text);

const later = (ms) => new Promise((done) => setTimeout(done, ms));

async function run({ meta = { session_id: "s" }, call = { op: "list" }, env = { [SOCKET]: "SOCKET", [TOKEN]: "T" }, peer = [], abort, stale, generation = 1 }) {
  for (const name of [SOCKET, TOKEN]) {
    const value = env[name];
    if (value === undefined) delete process.env[name];
    else process.env[name] = value.replace(/SOCKET|PLAIN|NOWHERE|LONG/, (place) => places[place]);
  }
  const controller = new AbortController();
  let active = { generation, requestMeta: meta, signal: controller.signal };
  const told = [];
  const session = {
    recordBrowserScreenshot: (image) => told.push({ screenshot: image }),
    mergeResponseMeta: (it) => told.push({ meta: JSON.stringify(it) }),
  };
  const globals = createBrowserBridgeGlobals({
    documentationRoot: "docs",
    generation: 1,
    getActiveCall: () => active,
    session: () => session,
  });
  const symbols = Object.getOwnPropertySymbols(globals);
  const bridge = globals[symbols[0]];
  let request;
  const server = createServer((socket) => {
    let text = "";
    socket.on("error", () => {});
    const play = async () => {
      const line = text.slice(0, text.indexOf("\n"));
      const { id } = JSON.parse(line);
      request = line.replace(id, "ID");
      if (stale) active = undefined;
      if (abort === "waiting") controller.abort(new Error("the caller's own reason"));
      for (const step of peer) {
        if (step.write !== undefined) socket.write(step.write.replaceAll("ID", id));
        if (step.write_hex) socket.write(Buffer.from(step.write_hex, "hex"));
        if (step.fill) socket.write("x".repeat(step.fill));
        if (step.pause) await later(step.pause);
        if (step.end) socket.end();
        if (step.destroy) socket.destroy();
      }
    };
    if (peer[0]?.at_once) {
      socket.destroy();
      return;
    }
    socket.on("data", (chunk) => {
      const before = text.includes("\n");
      text += chunk.toString("utf8");
      if (!before && text.includes("\n")) void play();
    });
  });
  await new Promise((done, failed) => server.once("error", failed).listen(socketPath, done));
  if (abort === "before") controller.abort();
  if (generation === 0) active = undefined;
  let outcome;
  const limit = later(10_000).then(() => {
    throw new Error("PROBE: no outcome within 10 s");
  });
  try {
    const work =
      call.op === "assertAvailable"
        ? (async () => (bridge.assertAvailable() ? "available" : "nothing"))()
        : call.op === "list"
          ? bridge.list()
          : bridge.execute(call.browserId, call.browserGeneration, call.command);
    outcome = { value: JSON.stringify(await Promise.race([work, limit])) };
  } catch (error) {
    outcome = { throws: { name: error.name, message: masked(error.message) } };
  }
  limit.catch(() => {});
  await later(20);
  server.close();
  return { ...(request ? { request } : {}), outcome, session: told };
}

const said = (it) => [{ write: `${JSON.stringify({ id: "ID", ok: true, ...it })}\n` }];
const meta = { browserUse: true, backendType: "iab", browserId: "b", browserGeneration: 3, openTabIds: ["t1", "t2"], tabId: "t1", currentUrl: "https://example.com/a" };
const command = (it, peer) => ({ call: { op: "execute", browserId: "b", browserGeneration: 3, command: it }, peer });
const answered = (it, result = {}) => command(it, said({ result: { ok: true, elapsedMs: 5, meta, ...result } }));
const image = { base64: "QUJD", mimeType: "image/png" };
const locator = (operation) => ({ method: "playwright", tabId: "t1", action: { name: "locator", operation, selector: "a" } });
const uuid = "123e4567-e89b-42d3-a456-426614174000";

const cases = {
  request: {
    list: { peer: said({ browsers: [] }) },
    execute_with_all_metadata: {
      ...answered({ method: "navigate", url: "https://example.com/", tabId: "t1" }),
      meta: { session_id: " s ", turn_id: "turn", trace_id: "trace", span_id: "span", parent_span_id: "parent", runtime_scope: "subagent", other: 1 },
    },
    trace_alone: { meta: { session_id: "s", trace_id: "trace", turn_id: " ", span_id: 5 }, peer: said({ browsers: [] }) },
    span_without_a_trace: { meta: { session_id: "s", span_id: "span", runtime_scope: "other" }, peer: said({ browsers: [] }) },
    a_command_of_no_known_kind: command({ method: 5, 2: "b", 1: "a", nested: { z: null, a: [1.5, "x"] } }, [{ write: '{"id":"ID","ok":false,"error":"refused"}\n' }]),
    no_session: { meta: {} },
    a_blank_session: { meta: { session_id: "  " } },
    a_session_that_is_a_number: { meta: { session_id: 7 } },
    no_socket_in_the_environment: { env: { [TOKEN]: "T" } },
    no_token_in_the_environment: { env: { [SOCKET]: "SOCKET" } },
    a_blank_token: { env: { [SOCKET]: "SOCKET", [TOKEN]: "  " } },
    blanks_around_both: { env: { [SOCKET]: " SOCKET ", [TOKEN]: " T " }, peer: said({ browsers: [] }) },
  },
  answer: {
    browsers_left_out: { peer: said({}) },
    a_browser: { peer: said({ browsers: [{ id: "b", type: "iab", name: "Browser", generation: 3, capabilities: { browser: [], tab: [] } }] }) },
    no_result: command({ method: "list" }, said({})),
    a_result_without_meta: command({ method: "screenshot" }, said({ result: { ok: true, elapsedMs: 5, image } })),
    refused: { peer: [{ write: '{"id":"ID","ok":false,"error":"Browser is not here"}\n' }] },
    refused_with_an_empty_text: { peer: [{ write: '{"id":"ID","ok":false,"error":""}\n' }] },
    another_id: { peer: [{ write: `{"id":"${uuid}","ok":true}\n` }] },
    refused_with_another_id: { peer: [{ write: `{"id":"${uuid}","ok":false,"error":"no"}\n` }] },
    an_id_that_is_null: { peer: [{ write: '{"id":null,"ok":false,"error":"no"}\n' }] },
    an_unknown_member: { peer: said({ more: 1 }) },
    no_ok: { peer: [{ write: '{"id":"ID"}\n' }] },
    a_list: { peer: [{ write: "[]\n" }] },
    no_json: { peer: [{ write: "nonsense\n" }] },
    half_of_json: { peer: [{ write: '{"id":\n' }] },
    an_empty_line: { peer: [{ write: "\n" }] },
    two_lines: { peer: [{ write: '{"id":"ID","ok":true,"browsers":[]}\nnonsense\n' }] },
    in_two_parts: { peer: [{ write: '{"id":"ID","ok":true,' }, { pause: 30 }, { write: '"browsers":[]}\n' }] },
    a_character_in_two_parts: { peer: [{ write: '{"id":"ID","ok":false,"error":"' }, { write_hex: "c3" }, { pause: 30 }, { write_hex: "a9" }, { write: '"}\n' }] },
    too_much: { peer: [{ fill: 32 * 1024 * 1024 + 1 }] },
    exactly_the_limit: { peer: [{ fill: 32 * 1024 * 1024 }, { end: true }] },
    a_long_line_that_is_no_json: { peer: [{ write: `{"id":"ID","ok":true,"browsers":[}${"y".repeat(60)}\n` }] },
    a_byte_that_is_no_text: { peer: [{ write: '{"id":"ID","ok":false,"error":"' }, { write_hex: "ff" }, { write: '"}\n' }] },
    a_carriage_return: { peer: [{ write: '{"id":"ID","ok":true,"browsers":[]}\r\n' }] },
    browsers_null: { peer: said({ browsers: null }) },
    a_result_that_is_null: command({ method: "list" }, said({ result: null })),
    a_meta_that_is_null: command({ method: "click" }, said({ result: { ok: true, elapsedMs: 5, meta: null } })),
    a_value_and_a_dialog_that_are_null: command({ method: "evaluate" }, said({ result: { ok: true, elapsedMs: 5, value: null, dialog: null } })),
    a_result_in_another_order: command({ method: "evaluate" }, said({ result: { elapsedMs: 5.5, meta, value: { b: 1, a: [null] }, ok: true } })),
    a_line_without_its_end: { peer: [{ write: '{"id":"ID","ok":true}' }, { end: true }] },
    closed_without_a_word: { peer: [{ end: true }] },
    destroyed_without_a_word: { peer: [{ destroy: true }] },
  },
  socket: {
    not_there: { env: { [SOCKET]: "NOWHERE", [TOKEN]: "T" } },
    a_plain_file: { env: { [SOCKET]: "PLAIN", [TOKEN]: "T" } },
    a_path_that_is_too_long: { env: { [SOCKET]: "LONG", [TOKEN]: "T" } },
  },
  guard: {
    available: { call: { op: "assertAvailable" } },
    no_call: { call: { op: "assertAvailable" }, generation: 0 },
    another_generation: { call: { op: "assertAvailable" }, generation: 2 },
    list_without_a_call: { generation: 0 },
    stale_when_the_answer_comes: { stale: true, peer: said({ browsers: [] }) },
    stale_and_no_result: { ...command({ method: "list" }, said({})), stale: true },
    stale_and_refused: { stale: true, peer: [{ write: '{"id":"ID","ok":false,"error":"no"}\n' }] },
    aborted_before: { abort: "before", peer: said({ browsers: [] }) },
    aborted_while_it_waits: { abort: "waiting" },
    no_call_and_no_session: { generation: 0, meta: {} },
    no_session_and_no_environment: { meta: {}, env: {} },
    aborted_before_and_no_environment: { abort: "before", env: {} },
  },
  meta: {
    click_with_an_image: answered({ method: "click", tabId: "t1" }, { image }),
    screenshot: answered({ method: "screenshot", tabId: "t1" }, { image }),
    screenshot_that_failed: answered({ method: "screenshot", tabId: "t1" }, { ok: false, image, error: { code: "timeout", message: "late" } }),
    click: answered({ method: "click", tabId: "t1" }),
    click_that_failed: answered({ method: "click", tabId: "t1" }, { ok: false, error: { code: "timeout", message: "late" } }),
    finalize: answered({ method: "finalizeTabs" }),
    finalize_that_failed: answered({ method: "finalizeTabs" }, { ok: false, error: { code: "timeout", message: "late" } }),
    no_tab_and_no_url: answered({ method: "navigate" }, { meta: { ...meta, tabId: undefined, currentUrl: undefined } }),
    an_empty_tab_and_an_empty_url: answered({ method: "navigate" }, { meta: { ...meta, tabId: "", currentUrl: "" } }),
    ...Object.fromEntries(
      ["back", "forward", "reload", "fill", "type", "press", "scroll", "hover", "select", "check", "drag", "handleDialog", "close", "evaluate", "domSnapshot",
        "capabilities", "list", "listUserTabs", "browserVisibilityGet", "browserVisibilitySet", "cancelRequest", "closeSession", "nameSession", "turnEnded"]
        .map((method) => [`method_${method}`, answered({ method, tabId: "t1" })]),
    ),
    ...Object.fromEntries(
      ["click", "dblclick", "downloadMedia", "fill", "press", "selectOption", "setChecked", "textContent"]
        .map((operation) => [`locator_${operation}`, answered(locator(operation))]),
    ),
    playwright_evaluate: answered({ method: "playwright", tabId: "t1", action: { name: "evaluate", expression: "1" } }),
  },
};
// One small case of each kind: what the script prints of them are fields, never a row.
const small = ["execute_with_all_metadata", "a_browser", "not_there", "aborted_while_it_waits", "screenshot", "exactly_the_limit"];

const rows = [];
for (const [kind, named] of Object.entries(cases)) {
  for (const [name, it] of Object.entries(named)) {
    if (mode === "one" && !small.includes(name)) continue;
    rows.push(asLine({ kind, name, ...it, ...(await run(it)), ...facts }));
  }
}
if (mode === "one") {
  for (const row of rows) {
    const { kind, name, request, outcome, session } = JSON.parse(row);
    console.log(`${kind} ${name}: request of ${request?.length ?? 0}, session told ${session.length}`);
    if (request) console.log(`  request ${request.slice(0, 330)}`);
    console.log(`  outcome ${JSON.stringify(outcome).slice(0, 260)}`);
    for (const told of session) console.log(`  told ${JSON.stringify(told).slice(0, 330)}`);
  }
} else {
  writeFileSync(`${here}/node_repl_bridge_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows`);
}
process.exit(0);

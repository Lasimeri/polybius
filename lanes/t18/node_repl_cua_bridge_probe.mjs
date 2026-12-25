// Lane t18: the computer-use bridge of the original's node_repl host (packages/node-repl-host/src/
// cua-bridge.ts) against a scripted broker on a socket of the probe's own. The file is bundled by esbuild with
// the options of the original's build script, into target/t18/probe-scratch. The rows hold errors of node's
// sockets and of its engine: node 24.14.0, which the original pins, is not measured.
//
// A row holds the metadata of the call (`meta`), the method and the input (`method`, `input`), what the peer
// did (`peer`, a list of steps; ID in a text is the id of the request), the line that arrived (`request`, its
// id as ID), the outcome, and what the session was told (`session`). `broker` false: the bridge has none.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_cua_bridge_probe.mjs one|record
import { mkdirSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("node_repl_cua_bridge_probe");
const mode = process.argv[2];
if (mode !== "one" && mode !== "record") {
  console.error("node_repl_cua_bridge_probe: one or record");
  process.exit(1);
}
const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const host = `${built}/apps/zcode-cli/packages/node-repl-host`;
const place = `${base}/target/t18/probe-scratch/node_repl_cua_bridge`;
mkdirSync(place, { recursive: true });
// A name that is short enough for the address of a socket.
const scratch = `/proc/self/fd/${openSync(place, "r")}`;
const { build } = await import(pathToFileURL(`${built}/node_modules/esbuild/lib/main.js`).href);
const outfile = `${place}/cua-bridge.mjs`;
await build({
  bundle: true,
  entryPoints: [`${host}/src/cua-bridge.ts`],
  format: "esm",
  legalComments: "none",
  outfile,
  platform: "node",
  target: "node24",
});
const { createComputerUseBridgeGlobals } = await import(pathToFileURL(outfile).href);
const contract = await import(pathToFileURL(`${built}/packages/zcode-cua/host-display-contract.js`).href);
const KEY = contract.CUA_APP_ASSOCIATIONS_META_KEY;

const versionOf = (path) => JSON.parse(readFileSync(`${path}/package.json`, "utf8")).version;
const facts = {
  runtime_version: process.versions.node,
  not_measured: "node 24.14.0, which the original pins",
  original: "source bundled by the probe with esbuild",
  host_version: versionOf(host),
  cua_version: versionOf(`${built}/packages/zcode-cua`),
  esbuild_version: versionOf(`${built}/node_modules/esbuild`),
};
const socketPath = `${scratch}/p.sock`;
const later = (ms) => new Promise((done) => setTimeout(done, ms));
const reasons = {
  none: [],
  timeout: [new DOMException("The operation was aborted due to timeout", "TimeoutError")],
  own_error: [new Error("the caller's own reason")],
  null: [null],
};

async function run({ meta = { session_id: "s", workspace_key: "w" }, method = "click", input, broker = true, socket = "p", peer = [], abort, reason = "none", stale, generation = 1, ask = "call" }) {
  const controller = new AbortController();
  let active = generation === 0 ? undefined : { generation, requestMeta: meta, signal: controller.signal };
  const told = [];
  const session = {
    recordCuaAppIdentity: (app) => told.push({ app: JSON.stringify(app) }),
    mergeResponseMeta: (it) => told.push({ meta: JSON.stringify(it) }),
  };
  const globals = createComputerUseBridgeGlobals({
    ...(broker ? { broker: { socketPath: `${scratch}/${socket}.sock`, token: "T" } } : {}),
    generation: 1,
    getActiveCall: () => active,
    session: () => session,
    documentationRoot: "docs",
  });
  const [symbol] = Object.getOwnPropertySymbols(globals);
  const bridge = globals[symbol];
  let request;
  const server = createServer((guest) => {
    let text = "";
    guest.on("error", () => {});
    const play = async () => {
      const line = text.slice(0, text.indexOf("\n"));
      const { id } = JSON.parse(line);
      request = line.replace(id, "ID");
      if (stale) active = undefined;
      if (abort === "waiting") controller.abort(...reasons[reason]);
      for (const step of peer) {
        if (step.write !== undefined) guest.write(step.write.replaceAll("ID", id));
        if (step.write_hex) guest.write(Buffer.from(step.write_hex, "hex"));
        if (step.fill) guest.write("x".repeat(step.fill));
        if (step.pause) await later(step.pause);
        if (step.end) guest.end();
      }
    };
    guest.on("data", (chunk) => {
      const before = text.includes("\n");
      text += chunk.toString("utf8");
      if (!before && text.includes("\n")) void play();
    });
  });
  await new Promise((done, failed) => server.once("error", failed).listen(socketPath, done));
  if (abort === "before") controller.abort(...reasons[reason]);
  let outcome;
  const limit = later(10_000).then(() => {
    throw new Error("PROBE: no outcome within 10 s");
  });
  limit.catch(() => {});
  try {
    const work = ask === "assertAvailable" ? (async () => bridge.assertAvailable() ?? "available")() : bridge.call(method, input);
    outcome = { value: JSON.stringify(await Promise.race([work, limit])) };
  } catch (error) {
    outcome = { throws: { name: error.name, message: error.message.replaceAll(scratch, "SCRATCH") } };
  }
  await later(20);
  server.close();
  return { symbol: Symbol.keyFor(symbol), root: bridge.documentationRoot, ...(request ? { request } : {}), outcome, session: told };
}

const answer = (it) => [{ write: `${JSON.stringify({ id: "ID", ok: true, ...it })}\n` }];
const plain = { content: [{ type: "text", text: "a" }] };
const good = { peer: answer({ result: plain }) };
const raw = (text) => ({ peer: [{ write: text }] });
const app = (associations) => ({ peer: answer({ result: { ...plain, _meta: { [KEY]: associations } } }) });
const primary = (it) => app({ kind: "primary", primary: it });
const everything = {
  other: 1,
  parent_span_id: " parent ",
  span_id: " span ",
  trace_id: " trace ",
  delivery_kind: " d ",
  client_mode: " c ",
  turn_id: " turn ",
  remote_session_id: " r ",
  workspace_key: " w ",
  workspace_identity: " i ",
  workspace_path: " /p ",
  session_id: " s ",
};

const cases = {
  request: {
    an_input: { ...good, input: { b: 1, 2: "b", 1: [null] } },
    no_input: good,
    an_input_that_is_null: { ...good, input: null },
    all_metadata: { ...good, meta: everything },
    the_identity_for_the_key: { ...good, meta: { session_id: "s", workspace_path: "/p", workspace_identity: "i", workspace_key: " " } },
    the_path_for_the_key: { ...good, meta: { session_id: "s", workspace_path: "/p", workspace_identity: null } },
    the_client_mode_for_the_delivery: { ...good, meta: { session_id: "s", workspace_key: "w", client_mode: "web-remote-replayable" } },
    a_span_without_a_trace: { ...good, meta: { session_id: "s", workspace_key: "w", span_id: "span", runtime_scope: "other" } },
    a_trace_alone: { ...good, meta: { session_id: "s", workspace_key: "w", trace_id: "trace", span_id: 5 } },
    what_javascript_trims: { ...good, meta: { session_id: "\ufeff\u00a0s\u0085", workspace_key: "\u0085" } },
    no_session: { meta: { workspace_key: "w" } },
    a_blank_session: { meta: { session_id: " ", workspace_key: "w" } },
    a_session_that_is_a_number: { meta: { session_id: 5, workspace_key: "w" } },
    no_workspace: { meta: { session_id: "s", workspace_key: 5 } },
    no_session_and_no_workspace: { meta: {} },
  },
  answer: {
    the_library_of_this_build: { peer: answer({ result: { content: [{ type: "text", text: "Computer Use is not available in this build." }], isError: true } }) },
    refused: raw('{"id":"ID","ok":false,"error":"Computer Use broker request is invalid"}\n'),
    refused_with_an_empty_text: raw('{"id":"ID","ok":false,"error":""}\n'),
    refused_without_a_text: raw('{"id":"ID","ok":false}\n'),
    refused_with_a_null: raw('{"id":"ID","ok":false,"error":null}\n'),
    refused_with_an_object: raw('{"id":"ID","ok":false,"error":{"message":"m"}}\n'),
    refused_without_its_id: raw('{"id":null,"ok":false,"error":"Computer Use broker request is not authorized"}\n'),
    another_id: raw('{"id":"other","ok":true,"result":{}}\n'),
    ok_that_is_a_number: raw('{"id":"ID","ok":1,"result":{}}\n'),
    no_ok: raw('{"id":"ID","result":{}}\n'),
    no_result: raw('{"id":"ID","ok":true}\n'),
    a_result_that_is_null: raw('{"id":"ID","ok":true,"result":null}\n'),
    a_result_that_is_false: raw('{"id":"ID","ok":true,"result":false}\n'),
    a_result_that_is_zero: raw('{"id":"ID","ok":true,"result":0}\n'),
    a_result_that_is_an_empty_text: raw('{"id":"ID","ok":true,"result":""}\n'),
    a_result_that_is_a_text: raw('{"id":"ID","ok":true,"result":"text"}\n'),
    a_result_that_is_a_list: raw('{"id":"ID","ok":true,"result":[]}\n'),
    an_unknown_member: raw('{"id":"ID","ok":true,"more":1,"result":{"z":1,"2":"b","1":"a"}}\n'),
    null_alone: raw("null\n"),
    a_number: raw("5\n"),
    no_json: raw("nonsense\n"),
    an_empty_line: raw("\n"),
    two_lines: raw('{"id":"ID","ok":true,"result":{}}\nnonsense\n'),
    in_two_parts: { peer: [{ write: '{"id":"ID","ok":true,' }, { pause: 30 }, { write: '"result":{}}\n' }] },
    a_character_in_two_parts: { peer: [{ write: '{"id":"ID","ok":false,"error":"' }, { write_hex: "c3" }, { pause: 30 }, { write_hex: "a9" }, { write: '"}\n' }] },
    too_much: { peer: [{ fill: 32 * 1024 * 1024 + 1 }] },
    exactly_the_limit: { peer: [{ fill: 32 * 1024 * 1024 }, { end: true }] },
    a_line_without_its_end: { peer: [{ write: '{"id":"ID","ok":true}' }, { end: true }] },
    closed_without_a_word: { peer: [{ end: true }] },
    not_there: { socket: "nowhere" },
    a_path_that_is_too_long: { socket: "x".repeat(200) },
  },
  meta: {
    a_response_meta: { peer: answer({ result: plain, responseMeta: { b: 1, 2: "b", 1: "a" } }) },
    an_empty_response_meta: { peer: answer({ result: plain, responseMeta: {} }) },
    a_response_meta_that_is_null: { peer: answer({ result: plain, responseMeta: null }) },
    a_response_meta_that_is_zero: { peer: answer({ result: plain, responseMeta: 0 }) },
    a_response_meta_that_is_a_text: { peer: answer({ result: plain, responseMeta: "text" }) },
    a_response_meta_and_an_app: { peer: answer({ responseMeta: { a: 1 }, result: { ...plain, _meta: { [KEY]: { primary: { appKey: "k" } } } } }) },
    a_meta_that_is_null: { peer: answer({ result: { ...plain, _meta: null } }) },
    a_meta_that_is_a_text: { peer: answer({ result: { ...plain, _meta: "text" } }) },
    no_associations: { peer: answer({ result: { ...plain, _meta: { other: 1 } } }) },
    associations_that_are_null: app(null),
    associations_that_are_a_list: app([{ primary: { appKey: "k" } }]),
    items: app({ kind: "items", items: [{ appKey: "k" }] }),
    a_primary_that_is_null: primary(null),
    a_primary_that_is_a_list: primary([{ appKey: "k" }]),
    a_primary_that_is_a_text: primary("k"),
    a_key: primary({ appKey: " k ", icon: "x" }),
    a_key_and_a_name: primary({ displayName: " Name ", appKey: "k" }),
    a_key_and_a_blank_name: primary({ appKey: "k", displayName: " " }),
    a_key_and_a_name_that_is_null: primary({ appKey: "k", displayName: null }),
    a_name_alone: primary({ displayName: "Name" }),
    a_blank_key: primary({ appKey: " ", displayName: "Name" }),
    a_key_that_is_a_number: primary({ appKey: 5 }),
  },
  guard: {
    available: { ask: "assertAvailable" },
    not_available_without_a_call: { ask: "assertAvailable", generation: 0 },
    not_available_without_a_broker: { ask: "assertAvailable", broker: false },
    not_available_in_a_subagent: { ask: "assertAvailable", meta: { runtime_scope: "subagent" } },
    another_generation: { generation: 2 },
    stale_and_a_subagent: { generation: 2, meta: { runtime_scope: "subagent" }, broker: false },
    a_subagent: { meta: { runtime_scope: "subagent", session_id: "s", workspace_key: "w" }, ...good },
    a_subagent_without_a_broker: { meta: { runtime_scope: "subagent" }, broker: false },
    no_broker_and_no_session: { meta: {}, broker: false },
    stale_when_the_answer_comes: { stale: true, peer: answer({ result: plain, responseMeta: { a: 1 } }) },
    stale_and_refused: { stale: true, ...raw('{"id":"ID","ok":false,"error":"no"}\n') },
  },
  abort: Object.fromEntries(
    ["before", "waiting"].flatMap((abort) => Object.keys(reasons).map((reason) => [`${abort}_${reason}`, { abort, reason, ...(abort === "before" ? good : {}) }])),
  ),
};

// One small case of each kind: what the script prints of them are fields, never a row.
const small = ["all_metadata", "the_library_of_this_build", "a_response_meta_and_an_app", "a_subagent", "waiting_timeout"];
const rows = [];
for (const [kind, named] of Object.entries(cases)) {
  for (const [name, it] of Object.entries(named)) {
    if (mode === "record" || small.includes(name)) rows.push({ kind, name, ...it, ...(await run(it)), ...facts });
  }
}
if (mode === "one") {
  for (const { kind, name, symbol, root, request, outcome, session } of rows) {
    console.log(`${kind} ${name}: ${symbol} ${root}, session told ${JSON.stringify(session).slice(0, 200)}`);
    console.log(`  request ${String(request).slice(0, 420)}\n  outcome ${JSON.stringify(outcome).slice(0, 260)}`);
  }
} else {
  writeFileSync(`${here}/node_repl_cua_bridge_probe.out`, `${rows.map(asLine).join("\n")}\n`);
  console.log(`${rows.length} rows`);
}
process.exit(0);

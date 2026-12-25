// Lane t18: the computer-use broker of the original's node_repl host (packages/node-repl-host/src/
// cua-broker.ts), asked over its socket by a scripted client. The file is bundled by esbuild with the options
// of the original's build script, into target/t18/probe-scratch. The rows hold errors of node's sockets and of
// its engine: node 24.14.0, which the original pins, is not measured.
//
// A row of kind life tells how the broker starts and ends. Every other row holds the runtime behind the
// broker (`runtime`: stub is the original's own library, packages/zcode-cua/index.js; echo gives { done:
// true }; throws and throws_text fail; waits ends only when its signal fires), the steps of the client
// (`client`; TOKEN in a text is the broker's token), what the runtime was handed (`saw`, as text), whether its
// signal fired (`aborted`), all that the client read (`answer`) and what the logger was told (`log`).
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_cua_broker_probe.mjs one|record
import { existsSync, mkdirSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("node_repl_cua_broker_probe");
const mode = process.argv[2];
if (mode !== "one" && mode !== "record") {
  console.error("node_repl_cua_broker_probe: one or record");
  process.exit(1);
}
const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const host = `${built}/apps/zcode-cli/packages/node-repl-host`;
const place = `${base}/target/t18/probe-scratch/node_repl_cua_broker`;
mkdirSync(place, { recursive: true });
process.chdir(place);
// A name that is short enough for the address of a socket.
const scratch = `/proc/self/fd/${openSync(place, "r")}`;
const { build } = await import(pathToFileURL(`${built}/node_modules/esbuild/lib/main.js`).href);
const outfile = `${place}/cua-broker.mjs`;
await build({
  bundle: true,
  entryPoints: [`${host}/src/cua-broker.ts`],
  format: "esm",
  legalComments: "none",
  outfile,
  platform: "node",
  target: "node24",
});
const { createNodeReplCuaBroker } = await import(pathToFileURL(outfile).href);
const { createComputerUseRuntime } = await import(pathToFileURL(`${built}/packages/zcode-cua/index.js`).href);

const versionOf = (path) => JSON.parse(readFileSync(`${path}/package.json`, "utf8")).version;
const facts = {
  runtime_version: process.versions.node,
  not_measured: "node 24.14.0, which the original pins",
  original: "source bundled by the probe with esbuild",
  host_version: versionOf(host),
  cua_version: versionOf(`${built}/packages/zcode-cua`),
  esbuild_version: versionOf(`${built}/node_modules/esbuild`),
};
const masked = (text) =>
  text
    .replaceAll(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, "RANDOM-ID")
    .replaceAll(scratch, "SCRATCH")
    .replaceAll("x".repeat(200), "LONG");
const later = (ms) => new Promise((done) => setTimeout(done, ms));
const within = (promise) =>
  Promise.race([promise, later(10_000).then(() => Promise.reject(new Error("PROBE: not within 10 s")))]);

function brokerWith(runtime, more = {}) {
  const log = [];
  const told = (level) => (message, ...rest) =>
    log.push({
      level,
      message,
      ...(rest.length > 1 ? { error: masked(rest[0].message) } : {}),
      context: rest.at(-1),
    });
  const logger = { debug: told("debug"), info: told("info"), warn: told("warn"), error: told("error") };
  return { broker: createNodeReplCuaBroker({ runtime, logger, ...more }), log };
}

async function run({ runtime, client }) {
  const saw = [];
  let aborted = false;
  let reached;
  const called = new Promise((done) => (reached = done));
  const stub = createComputerUseRuntime();
  const { broker, log } = brokerWith({
    execute: async (input) => {
      const { signal, ...rest } = input;
      saw.push(JSON.stringify(rest));
      signal.addEventListener("abort", () => (aborted = true));
      reached();
      if (runtime === "stub") return await stub.execute(input);
      if (runtime === "echo") return { done: true };
      if (runtime === "null") return null;
      if (runtime === "throws") throw new Error("the runtime failed");
      if (runtime === "throws_text") throw "a plain text";
      return await new Promise((_, failed) => signal.addEventListener("abort", () => failed(new Error("gone"))));
    },
  });
  await broker.ready;
  const { socketPath, token } = broker.connection;
  const socket = connect(socketPath);
  let answer = "";
  socket.on("data", (chunk) => (answer += chunk.toString("utf8")));
  socket.on("error", () => {});
  const closed = new Promise((done) => socket.once("close", done));
  await new Promise((done) => socket.once("connect", done));
  for (const step of client) {
    if (step.write !== undefined) socket.write(step.write.replaceAll("TOKEN", token));
    if (step.write_hex) socket.write(Buffer.from(step.write_hex, "hex"));
    if (step.fill) socket.write("x".repeat(step.fill));
    if (step.pause) await later(step.pause);
    if (step.until_called) await called;
    if (step.end) socket.end();
    if (step.destroy) socket.destroy();
  }
  await within(closed);
  await within(broker.close());
  return { saw, aborted, answer: answer.replaceAll(token, "TOKEN"), log };
}

const context = { sessionId: "s", workspaceKey: "w" };
const asked = (more, runtime = "echo") => ({
  runtime,
  client: [{ write: `${JSON.stringify({ id: "1", token: "TOKEN", method: "click", input: { x: 1 }, context, ...more })}\n` }],
});
const line = (text) => ({ runtime: "echo", client: [{ write: text }] });
const without = (name) => asked({ [name]: undefined });
const within_context = (it) => asked({ context: { ...context, ...it } });

const cases = {
  call: {
    stub: asked({}, "stub"),
    echo: asked({}),
    a_result_that_is_null: asked({}, "null"),
    a_runtime_that_throws: asked({}, "throws"),
    a_runtime_that_throws_a_text: asked({}, "throws_text"),
    no_input: without("input"),
    an_input_that_is_null: asked({ input: null }),
    an_empty_id_and_an_empty_method: asked({ id: "", method: "" }),
    an_unknown_member: asked({ more: 1 }),
  },
  refusal: {
    no_token: without("token"),
    a_token_that_is_null: asked({ token: null }),
    a_token_that_is_a_number: asked({ token: 5 }),
    a_short_token: asked({ token: "short" }),
    another_token_of_the_same_length: asked({ token: "a".repeat(64) }),
    no_token_and_no_id: line("{}\n"),
    no_id: without("id"),
    an_id_that_is_null: asked({ id: null }),
    an_id_that_is_a_number: asked({ id: 1 }),
    no_method: without("method"),
    a_method_that_is_null: asked({ method: null }),
    no_id_and_no_context: asked({ id: undefined, context: undefined }),
    null_alone: line("null\n"),
    a_number: line("5\n"),
    a_list: line("[]\n"),
    a_text: line('"text"\n'),
    no_json: line("nonsense\n"),
    an_empty_line: line("\n"),
  },
  context: {
    none: without("context"),
    null_context: asked({ context: null }),
    a_text: asked({ context: "text" }),
    an_empty_text: asked({ context: "" }),
    a_list: asked({ context: [] }),
    no_session: within_context({ sessionId: undefined }),
    a_blank_session: within_context({ sessionId: "  " }),
    a_session_that_is_a_number: within_context({ sessionId: 5 }),
    blanks_around_the_session: within_context({ sessionId: " s " }),
    no_workspace: within_context({ workspaceKey: undefined }),
    a_blank_workspace: within_context({ workspaceKey: " ", workspacePath: " ", workspaceIdentity: 5 }),
    the_identity_for_the_key: within_context({ workspaceKey: undefined, workspaceIdentity: " i ", workspacePath: "/p" }),
    the_path_for_the_key: within_context({ workspaceKey: null, workspacePath: " /p " }),
    all_members: within_context({
      trace: { traceId: "t", 2: "b", 1: "a" },
      deliveryKind: "desktop-continuous",
      clientMode: "web-remote-replayable",
      turnId: " turn ",
      remoteSessionId: " r ",
      workspaceIdentity: "i",
      workspacePath: "/p",
      workspaceKey: " w ",
      runtimeScope: "subagent",
      sessionId: "s",
      other: 1,
    }),
    empty_texts: within_context({ turnId: "", remoteSessionId: "", clientMode: "", deliveryKind: "" }),
    nulls: within_context({ turnId: null, remoteSessionId: null, clientMode: null, deliveryKind: null, trace: null, runtimeScope: null }),
    other_words: within_context({ clientMode: "other", deliveryKind: "other", trace: "text", runtimeScope: "other" }),
    the_other_two_words: within_context({ clientMode: "desktop-continuous", deliveryKind: "web-remote-replayable" }),
    a_trace_that_is_a_list: within_context({ trace: [1] }),
  },
  wire: {
    two_lines: { runtime: "echo", client: [{ write: `${asked({}).client[0].write}nonsense\n` }] },
    in_two_parts: { runtime: "echo", client: [{ write: '{"id":"1","token":"TOKEN",' }, { pause: 30 }, { write: `"method":"m","context":${JSON.stringify(context)}}\n` }] },
    a_character_in_two_parts: {
      runtime: "echo",
      client: [{ write: '{"token":"TOKEN","method":"m","id":"' }, { write_hex: "c3" }, { pause: 30 }, { write_hex: "a9" }, { write: `","context":${JSON.stringify(context)}}\n` }],
    },
    a_byte_that_is_no_text: { runtime: "echo", client: [{ write: '{"token":"TOKEN","method":"m","id":"' }, { write_hex: "ff" }, { write: `","context":${JSON.stringify(context)}}\n` }] },
    too_much: { runtime: "echo", client: [{ fill: 1024 * 1024 + 1 }] },
    exactly_the_limit: { runtime: "echo", client: [{ fill: 1024 * 1024 - 1 }, { write: "\n" }] },
    ends_after_the_line: { runtime: "stub", client: [...asked({}).client, { end: true }] },
    ends_without_a_word: { runtime: "echo", client: [{ end: true }] },
    ends_in_the_line: { runtime: "echo", client: [{ write: '{"id":"1"' }, { end: true }] },
    ends_while_the_runtime_works: { runtime: "waits", client: [...asked({}).client, { until_called: true }, { end: true }] },
    leaves_while_the_runtime_works: { runtime: "waits", client: [...asked({}).client, { until_called: true }, { destroy: true }] },
  },
};

const outcomeOf = async (promise) => {
  try {
    await within(promise);
    return "done";
  } catch (error) {
    return { throws: { name: error.name, message: masked(error.message) } };
  }
};
const connects = (path) =>
  new Promise((done) => {
    const socket = connect(path);
    socket.once("connect", () => (socket.destroy(), done("connected")));
    socket.once("error", (error) => done(error.code));
  });
const at = async (directory, work) => {
  process.env.TMPDIR = directory;
  const { broker, log } = brokerWith(createComputerUseRuntime());
  return { ...(await work(broker)), log };
};
const life = {
  starts_and_closes: () =>
    at(scratch, async (broker) => {
      const { socketPath, token } = broker.connection;
      const ready = await outcomeOf(broker.ready);
      const open = { file: existsSync(socketPath), connects: await connects(socketPath) };
      const close = await outcomeOf(broker.close());
      const shut = { file: existsSync(socketPath), connects: await connects(socketPath) };
      const again = await outcomeOf(broker.close());
      return { path: masked(socketPath), token: /^[0-9a-f]{64}$/.test(token), ready, open, close, shut, again };
    }),
  waits_for_a_guest: () =>
    at(scratch, async (broker) => {
      await broker.ready;
      const guest = connect(broker.connection.socketPath);
      await new Promise((done) => guest.once("connect", done));
      await later(30);
      let isClosed = false;
      const closing = broker.close().then(() => (isClosed = true));
      await later(100);
      const while_it_stays = { closed: isClosed, file: existsSync(broker.connection.socketPath) };
      guest.destroy();
      await within(closing);
      return { while_it_stays, when_it_has_left: { closed: isClosed } };
    }),
  no_directory: () => at(`${scratch}/missing`, async (broker) => ({ ready: await outcomeOf(broker.ready), close: await outcomeOf(broker.close()) })),
  a_path_that_is_too_long: () => at(`${scratch}/${"x".repeat(200)}`, async (broker) => ({ ready: await outcomeOf(broker.ready), close: await outcomeOf(broker.close()) })),
  on_windows: async () => {
    process.env.TMPDIR = scratch;
    const { broker } = brokerWith(createComputerUseRuntime(), { platform: "win32" });
    const ready = await outcomeOf(broker.ready);
    return { path: masked(broker.connection.socketPath), ready, close: await outcomeOf(broker.close()) };
  },
};

// One small case of each kind: what the script prints of them are fields, never a row.
const small = ["stub", "another_token_of_the_same_length", "all_members", "ends_while_the_runtime_works", "starts_and_closes"];
const wanted = (name) => mode === "record" || small.includes(name);
const rows = [];
for (const [kind, named] of Object.entries(cases)) {
  for (const [name, it] of Object.entries(named)) {
    process.env.TMPDIR = scratch;
    if (wanted(name)) rows.push({ kind, name, ...it, ...(await run(it)), ...facts });
  }
}
for (const [name, work] of Object.entries(life)) {
  if (wanted(name)) rows.push({ kind: "life", name, ...(await work()), ...facts });
}
if (mode === "one") {
  for (const { kind, name, saw, aborted, answer, log, ready, open, close, shut, again, path } of rows) {
    console.log(`${kind} ${name}: aborted ${aborted}, log ${log.length}`);
    if (kind === "life") console.log(`  ${JSON.stringify({ path, ready, open, close, shut, again })}`);
    else console.log(`  saw ${String(saw[0]).slice(0, 420)}\n  answer ${JSON.stringify(answer).slice(0, 300)}`);
  }
} else {
  writeFileSync(`${here}/node_repl_cua_broker_probe.out`, `${rows.map(asLine).join("\n")}\n`);
  console.log(`${rows.length} rows`);
}
process.exit(0);

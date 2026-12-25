// Lane t18: the ORIGINAL's node_repl host under node, for the probes of step 4: its bundle, made by its own
// build script under target/t18/probe-scratch, and one call of `js` through one fresh host, spoken by the
// original's client library. (node_repl_late_change_probe.mjs is older and holds its own copy.)
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

/** `name` is the directory of this probe under target/t18/probe-scratch. */
export async function originalHost(name) {
  const base = resolve(import.meta.dirname, "../../..");
  const built = `${base}/ref/ZCodium-build`;
  const host = `${built}/apps/zcode-cli/packages/node-repl-host`;
  const scratch = `${base}/target/t18/probe-scratch/${name}`;
  mkdirSync(`${scratch}/tmp`, { recursive: true });
  process.env.TMPDIR = `${scratch}/tmp`;
  const entry = `${scratch}/server.mjs`;
  const { buildNodeReplHostBundle } = await import(pathToFileURL(`${host}/scripts/build.mjs`).href);
  await buildNodeReplHostBundle({ outfile: entry, cuaHelperBuildId: "" });
  const library = `${built}/node_modules/@modelcontextprotocol/client/dist/index.mjs`;
  const { Client } = await import(pathToFileURL(library).href);

  /** One host, one call; `answer` is taken from the wire, `pid` is the host's. */
  async function call(code, { env = {}, timeoutMs = 5_000, patience = 8_000, next = [] } = {}) {
    const child = spawn(process.execPath, [entry], {
      cwd: scratch,
      env: {
        HOME: process.env.HOME,
        PATH: "/usr/bin",
        TMPDIR: `${scratch}/tmp`,
        ZCODE_PLUGIN_ROOT: scratch,
        ...env,
      },
      stdio: ["pipe", "pipe", "pipe"],
    });
    const gone = new Promise((done) => child.once("exit", done));
    let stderr = "";
    child.stderr.setEncoding("utf8").on("data", (text) => (stderr += text));
    const wire = new Map();
    let lastCall;
    const transport = {
      async start() {
        createInterface({ input: child.stdout }).on("line", (line) => {
          const message = JSON.parse(line);
          if (message.id !== undefined) wire.set(message.id, message);
          transport.onmessage?.(message);
        });
      },
      async send(message) {
        if (message.method === "tools/call") lastCall = message.id;
        child.stdin.write(`${JSON.stringify(message)}\n`);
      },
      async close() {
        transport.onclose?.();
      },
    };
    const mcp = new Client(
      { name: "node-repl-host-client", version: "0.0.0" },
      { versionNegotiation: { mode: { pin: "2026-07-28" } } },
    );
    const answers = [];
    try {
      await mcp.connect(transport);
      // `next`: further codes for the same host, one after the other.
      for (const one of [code, ...next]) {
        const request = { name: "js", arguments: { code: one, timeout_ms: timeoutMs } };
        let client_throws;
        await mcp.callTool(request, { timeout: patience }).catch((thrown) => (client_throws = String(thrown)));
        const { result, error } = wire.get(lastCall) ?? {};
        const answer = result ? { result } : error ? { error } : { no_answer_within_ms: patience };
        answers.push({ answer, ...(client_throws ? { client_throws } : {}) });
      }
    } finally {
      child.kill("SIGKILL");
    }
    await gone;
    const [first, ...later] = answers;
    return {
      pid: child.pid,
      ...first,
      ...(next.length > 0 ? { next: later } : {}),
      ...(stderr ? { stderr } : {}),
    };
  }
  return {
    entry,
    scratch,
    call,
    masked: (text) =>
      text.replaceAll(scratch, "SCRATCH").replaceAll(built, "ORIGINAL").replaceAll(base, "PROJECT"),
    hostVersion: JSON.parse(readFileSync(`${host}/package.json`, "utf8")).version,
  };
}

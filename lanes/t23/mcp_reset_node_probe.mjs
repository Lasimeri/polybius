// Lane t23 run 53, item 2: what the original's remote MCP transports (adapters/src/mcp/index.ts 1958 to 1981) say for a
// connection that is ACCEPTED and then reset (RST) or closed (FIN), straight and behind the program's proxy. The rows of
// mcp_fetch_node_probe.out hold a server that is gone and a proxy that closes after the request, no reset.
// Two raw listeners on 127.0.0.1 stand for the server (TARGET) and the proxy (PROXY). Nothing leaves the machine.
//   mode: "reset at once" | "close at once" (before a byte is read) | "reset after the request" | "close after the request".
// Run: HOME=<lane scratch home> /usr/bin/node lanes/t23/mcp_reset_node_probe.mjs [case]
// Under /usr/bin/node, for the rows hold error texts of the engine; 24.14.0, the engine of the product, is not measured.
// With a case the answers are printed and no record is written. Each row is asked five times; `ends` holds every
// different end with the times it was seen, for a reset races with the client's own write.
// The members of a row are those of mcp_fetch_node_probe.out, with `ends` for `end`. ASCII.
import { existsSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";

const ADAPTERS =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/dist";
const OUT = new URL("./mcp_reset_node_probe.out", import.meta.url);
const only = process.argv[2];
if (process.versions.bun) throw new Error("this probe asks node");
if (only === undefined && existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { createMcpAdapter } = await import(`${ADAPTERS}/mcp/index.js`);

let mode = "";
let requests = [];
const listen = async (at) => {
  const server = createServer((socket) => {
    socket.on("error", () => {});
    const end = () => (mode.startsWith("reset") ? socket.resetAndDestroy() : socket.destroy());
    if (mode.endsWith("at once")) return end();
    socket.once("data", (bytes) => {
      requests.push({ at, line: bytes.toString("latin1").split("\r\n")[0] });
      end();
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
};
const target = await listen("TARGET");
const proxy = await listen("PROXY");
const port = (server) => server.address().port;
const mask = (text) =>
  text
    .replaceAll(`:${port(target)}`, ":TARGET")
    .replaceAll(`:${port(proxy)}`, ":PROXY")
    .replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

const limit = (work) =>
  Promise.race([
    work.then(
      () => ({ end: "resolved" }),
      (error) => ({
        end: "rejected",
        name: error?.name ?? null,
        code: error?.code ?? null,
        message: error?.message ?? String(error),
        cause: error?.cause ? { code: error.cause.code ?? null, message: error.cause.message } : null,
      }),
    ),
    new Promise((resolve) => setTimeout(() => resolve({ end: "no end in 10 s" }), 10000)),
  ]);

const PROXY = { ZCODE_HTTP_PROXY: `http://127.0.0.1:${port(proxy)}` };
const plain = `http://127.0.0.1:${port(target)}/mcp`;
const secure = `https://127.0.0.1:${port(target)}/mcp`;
const cases = [
  ["plain, straight", {}, plain],
  ["https, straight", {}, secure],
  ["plain, proxy", PROXY, plain],
  ["https, proxy", PROXY, secure],
];
const modes = ["reset at once", "close at once", "reset after the request", "close after the request"];
const rows = [];
for (const [name, env, url] of cases) {
  if (only !== undefined && name !== only) continue;
  for (const each of modes) {
    for (const type of ["http", "sse"]) {
      const ends = new Map();
      let asked;
      for (let time = 0; time < 5; time += 1) {
        const adapter = createMcpAdapter({ env });
        const config = { type, url, headers: { Authorization: "Bearer fixture" } };
        const { transport } = await adapter.createTransport(config, "one", 1);
        mode = each;
        requests = [];
        const end = await limit(
          type === "http"
            ? transport.start().then(() => transport.send({ jsonrpc: "2.0", id: 1, method: "ping" }))
            : transport.start(),
        );
        asked = requests.filter(({ line }) => /^[A-Z]+ /.test(line));
        await limit(transport.close());
        const text = JSON.stringify(end);
        ends.set(text, (ends.get(text) ?? 0) + 1);
      }
      const seen = [...ends].map(([text, times]) => ({ times, ...JSON.parse(text) }));
      rows.push(mask(JSON.stringify({ case: name, type, env, network: null, url, mode: each, requests: asked, ends: seen })));
    }
  }
}
if (only !== undefined) {
  for (const row of rows) {
    const { type, mode: how, ends } = JSON.parse(row);
    console.log(JSON.stringify([type, how, ends.map(({ times, message, cause }) => [times, message, cause])]));
  }
} else {
  writeFileSync(OUT, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows, ${rows.filter((row) => JSON.parse(row).ends.length > 1).length} with more than one end`);
}
process.exit(0);

// Where the first request of the original's HTTP transports goes (adapters/src/mcp/index.ts 1958 to
// 1981, createMcpTransportFetch of mcp/network.ts) for an environment and for network settings.
// The environment is a record handed to the adapter, never a variable of this process. Two
// listeners on 127.0.0.1 stand for the server (TARGET) and for the proxy (PROXY); each writes down
// the first request line, answers 404 and closes. The server's Authorization header keeps the
// adapter from building an auth provider, so no credential store is opened; each row says so.
// Run: HOME=<lane scratch home> ./x js lanes/t23/mcp_fetch_probe.ts [case]
// With a case the answer is printed and no record is written.
import { writeFileSync } from "node:fs";
import { createServer, type AddressInfo, type Server } from "node:net";
import { createMcpAdapter } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/index.ts";

type Network = { caCertFile?: string; httpProxy?: string; noProxy?: string };

const seen: Array<{ at: string; line: string }> = [];
const listen = async (at: string): Promise<Server> => {
  const server = createServer((socket) => {
    socket.on("error", () => {});
    socket.once("data", (data) => {
      seen.push({ at, line: data.toString("latin1").split("\r\n")[0]! });
      socket.end("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
};
const port = (server: Server) => (server.address() as AddressInfo).port;
const target = await listen("TARGET");
const proxy = await listen("PROXY");
const mask = (text: string) =>
  text.replaceAll(`:${port(target)}`, ":TARGET").replaceAll(`:${port(proxy)}`, ":PROXY");
const address = `http://127.0.0.1:${port(proxy)}`;

const cases: Array<[string, Record<string, string>, Network | undefined]> = [
  ["empty environment", {}, undefined],
  ["HTTP_PROXY", { HTTP_PROXY: address }, undefined],
  ["http_proxy", { http_proxy: address }, undefined],
  ["ALL_PROXY", { ALL_PROXY: address }, undefined],
  ["HTTPS_PROXY alone", { HTTPS_PROXY: address }, undefined],
  ["own proxy", { ZCODE_HTTP_PROXY: address }, undefined],
  ["own proxy, own no-proxy", { ZCODE_HTTP_PROXY: address, ZCODE_NO_PROXY: "127.0.0.1" }, undefined],
  ["own proxy, NO_PROXY", { ZCODE_HTTP_PROXY: address, NO_PROXY: "127.0.0.1" }, undefined],
  ["passthrough", { ZCODE_TOOL_ENV_PASSTHROUGH_JSON: JSON.stringify({ HTTP_PROXY: address }) }, undefined],
  ["settings alone", {}, { httpProxy: address }],
  ["settings with no-proxy", {}, { httpProxy: address, noProxy: "127.0.0.1" }],
];

const limit = (work: Promise<unknown>) =>
  Promise.race([
    work.then(
      () => "resolved",
      () => "rejected",
    ),
    new Promise((resolve) => setTimeout(() => resolve("no end in 5 s"), 5000)),
  ]);

const only = process.argv[2];
const rows: string[] = [];
for (const [name, env, network] of cases) {
  if (only !== undefined && name !== only) continue;
  for (const type of ["http", "sse"]) {
    const adapter = createMcpAdapter({ env, network }) as any;
    const config = {
      type,
      url: `http://127.0.0.1:${port(target)}/mcp`,
      headers: { Authorization: "Bearer fixture" },
    };
    const { transport } = await adapter.createTransport(config, "one", 1);
    seen.length = 0;
    const end =
      type === "http"
        ? await limit(
            transport
              .start()
              .then(() => transport.send({ jsonrpc: "2.0", id: 1, method: "ping" })),
          )
        : await limit(transport.start());
    await limit(transport.close());
    rows.push(
      mask(
        JSON.stringify({
          case: name,
          type,
          env,
          network: network ?? null,
          provider: transport._authProvider !== undefined,
          first: seen[0] ?? null,
          requests: seen.length,
          end,
        }),
      ),
    );
  }
}
if (only !== undefined) {
  console.log(rows.join("\n"));
} else {
  writeFileSync(`${import.meta.dir}/mcp_fetch_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows in mcp_fetch_probe.out`);
}
process.exit(0);

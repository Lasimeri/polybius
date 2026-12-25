// The environment that the original's MCP adapter hands to the transport of a stdio server
// (adapters/src/mcp/index.ts 1929 to 1940, buildMcpStdioEnv of mcp/network.ts), with and without
// network settings. The transport is built and NEVER started: no program runs, no address is
// opened. The SDK's own default variables, which it adds at the start, are not in these rows.
// Run: HOME=<lane scratch home> ./x js lanes/t23/mcp_network_probe.ts [case]
// With a case the answer is printed and no record is written.
import { writeFileSync } from "node:fs";
import { createMcpAdapter } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/index.ts";

type Env = Record<string, string>;
type Network = { caCertFile?: string; httpProxy?: string; noProxy?: string };

const plain: Env = { HOME: "/home/user", PATH: "/usr/bin", OTHER: "1" };
const usual: Env = {
  ...plain,
  HTTP_PROXY: "http://127.0.0.1:1",
  https_proxy: "http://127.0.0.1:2",
  NO_PROXY: "a.example",
  SSL_CERT_FILE: "/env.pem",
};
const own: Env = {
  ...plain,
  ZCODE_HTTP_PROXY: "http://127.0.0.1:3",
  ZCODE_NO_PROXY: "b.example",
  ZCODE_AGENT_CA_CERT: "/own.pem",
};
const passed: Env = {
  ...plain,
  ZCODE_TOOL_ENV_PASSTHROUGH_JSON: JSON.stringify({ HTTP_PROXY: "http://127.0.0.1:4", ODD: "x" }),
};
const settings: Network = {
  caCertFile: "/set.pem",
  httpProxy: "http://127.0.0.1:5",
  noProxy: "c.example",
};

const cases: Array<[string, Env, Network | undefined, Env | undefined]> = [
  ["plain, no settings", plain, undefined, undefined],
  ["usual variables, no settings", usual, undefined, undefined],
  ["own proxy, no settings", { ...plain, ZCODE_HTTP_PROXY: own.ZCODE_HTTP_PROXY! }, undefined, undefined],
  ["own no-proxy, no settings", { ...plain, ZCODE_NO_PROXY: own.ZCODE_NO_PROXY! }, undefined, undefined],
  ["own certificate, no settings", { ...plain, ZCODE_AGENT_CA_CERT: own.ZCODE_AGENT_CA_CERT! }, undefined, undefined],
  ["passthrough, no settings", passed, undefined, undefined],
  ["plain, settings", plain, settings, undefined],
  ["usual variables, settings", usual, settings, undefined],
  ["own variables, settings", own, settings, undefined],
  ["proxy without a scheme", plain, { httpProxy: "127.0.0.1:6" }, undefined],
  ["empty settings", usual, { caCertFile: "", httpProxy: "", noProxy: "" }, undefined],
  ["blank settings", own, { caCertFile: " ", httpProxy: " ", noProxy: " " }, undefined],
  ["the server's own variable wins", plain, settings, { HTTP_PROXY: "http://127.0.0.1:7", MINE: "2" }],
];

const only = process.argv[2];
const rows: string[] = [];
for (const [name, env, network, serverEnv] of cases) {
  if (only !== undefined && name !== only) continue;
  const adapter = createMcpAdapter({ env, network }) as any;
  const config = { type: "stdio", command: "never-started", ...(serverEnv ? { env: serverEnv } : {}) };
  const { transport } = await adapter.createTransport(config, "one", 1);
  rows.push(
    JSON.stringify({
      case: name,
      env,
      network: network ?? null,
      serverEnv: serverEnv ?? null,
      answer: transport._serverParams.env,
    }),
  );
}
if (only !== undefined) {
  console.log(rows.join("\n"));
} else {
  writeFileSync(`${import.meta.dir}/mcp_network_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows in mcp_network_probe.out`);
}

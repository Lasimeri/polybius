// What mcp_fetch_probe.ts does not hold of the original's HTTP transports (adapters/src/mcp/index.ts
// 1958 to 1981, createMcpTransportFetch of mcp/network.ts) behind the program's proxy: an https
// server, a proxy that refuses, a redirect, a CA file that is not there, and the requests of the
// token provider (index.ts 2051 to 2059). Under /usr/bin/node, for the rows hold error texts of the
// engine; the engine of the product, 24.14.0, is not measured.
// The environment is a record handed to the adapter, never a variable of this process. Two servers
// on 127.0.0.1 stand for the server (TARGET) and the proxy (PROXY); each writes down the request
// line. The proxy answers a request with an address as the target would, and opens a tunnel for a
// CONNECT, to the target only. No certificate is involved: an https target's row ends at the proxy.
// NOT HELD: an https server that answers, and a CA file with a certificate in it.
// Run: HOME=<lane scratch home> /usr/bin/node lanes/t23/mcp_fetch_node_probe.mjs [case]
// With a case the answer is printed and no record is written.
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { connect } from "node:net";

const ADAPTERS =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/dist";
const SCRATCH = "/path/to/polybius-dev/target/t23/probe-scratch/mcp_fetch_node";
mkdirSync(SCRATCH, { recursive: true });

await import("./node_ts_hooks.mjs");
const { createMcpAdapter } = await import(`${ADAPTERS}/mcp/index.js`);
const { createCredentialKeyPrefix } = await import(`${ADAPTERS}/mcp/oauth.js`);

const seen = [];
// How the proxy meets a request: "serve", "close", or a status it answers everything with.
let proxyMode = "serve";

const answer = (path, res) => {
  const json = (status, value) => {
    res.writeHead(status, { "content-type": "application/json", connection: "close" });
    res.end(JSON.stringify(value));
  };
  const origin = `http://127.0.0.1:${port(target)}`;
  if (path === "/redirect") {
    res.writeHead(307, { location: "/moved", connection: "close" });
    res.end();
  } else if (path.startsWith("/.well-known/oauth-protected-resource")) {
    json(200, { resource: `${origin}/mcp`, authorization_servers: [origin] });
  } else if (path.startsWith("/.well-known/oauth-authorization-server")) {
    json(200, {
      issuer: origin,
      authorization_endpoint: `${origin}/authorize`,
      token_endpoint: `${origin}/token`,
      response_types_supported: ["code"],
      code_challenge_methods_supported: ["S256"],
      token_endpoint_auth_methods_supported: ["none"],
    });
  } else if (path === "/token") {
    json(200, { access_token: "second", token_type: "Bearer", refresh_token: "r2", expires_in: 3600 });
  } else {
    res.writeHead(404, { "content-length": "0", connection: "close" });
    res.end();
  }
};

const listen = async (at) => {
  const note = (req) =>
    seen.push({
      at,
      line: `${req.method} ${req.url} HTTP/${req.httpVersion}`,
      proxyAuthorization: req.headers["proxy-authorization"] !== undefined,
      bearer: req.headers.authorization ?? null,
    });
  const server = createServer((req, res) => {
    note(req);
    req.resume();
    req.on("end", () => {
      if (at === "PROXY" && proxyMode === "close") {
        req.socket.destroy();
      } else if (at === "PROXY" && proxyMode !== "serve") {
        res.writeHead(proxyMode, { "content-type": "text/plain", connection: "close" });
        res.end("refused by the proxy");
      } else {
        answer(new URL(req.url, "http://127.0.0.1").pathname, res);
      }
    });
  });
  server.on("connect", (req, socket) => {
    note(req);
    socket.on("error", () => {});
    if (proxyMode === "close") {
      socket.destroy();
    } else if (proxyMode !== "serve") {
      socket.end(`HTTP/1.1 ${proxyMode} Refused\r\nContent-Length: 0\r\nConnection: close\r\n\r\n`);
    } else {
      const other = connect(port(target), "127.0.0.1", () => {
        socket.write("HTTP/1.1 200 Connection established\r\n\r\n");
        other.pipe(socket);
        socket.pipe(other);
      });
      other.on("error", () => socket.destroy());
    }
  });
  server.on("clientError", (_error, socket) => socket.destroy());
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return server;
};
const port = (server) => server.address().port;
const target = await listen("TARGET");
const proxy = await listen("PROXY");
const gone = await listen("GONE");
const gonePort = port(gone);
await new Promise((resolve) => gone.close(resolve));

const mask = (text) =>
  text
    .replaceAll(`:${port(target)}`, ":TARGET")
    .replaceAll(`:${port(proxy)}`, ":PROXY")
    .replaceAll(`:${gonePort}`, ":GONE")
    .replaceAll(SCRATCH, "SCRATCH")
    .replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

const PROXY = { ZCODE_HTTP_PROXY: `http://127.0.0.1:${port(proxy)}` };
const WITH_USER = { ZCODE_HTTP_PROXY: `http://fixture:invented@127.0.0.1:${port(proxy)}` };
const GONE = { ZCODE_HTTP_PROXY: `http://127.0.0.1:${gonePort}` };
const plain = `http://127.0.0.1:${port(target)}`;
const secure = `https://127.0.0.1:${port(target)}`;

// name, environment, network settings, address of the server, mode of the proxy, token provider
const cases = [
  ["plain, straight", {}, undefined, `${plain}/mcp`, "serve"],
  ["plain, straight, server gone", {}, undefined, `http://127.0.0.1:${gonePort}/mcp`, "serve"],
  ["plain, proxy", PROXY, undefined, `${plain}/mcp`, "serve"],
  ["plain, proxy with a user", WITH_USER, undefined, `${plain}/mcp`, "serve"],
  ["plain, proxy closes", PROXY, undefined, `${plain}/mcp`, "close"],
  ["plain, proxy answers 407", PROXY, undefined, `${plain}/mcp`, 407],
  ["plain, proxy answers 502", PROXY, undefined, `${plain}/mcp`, 502],
  ["plain, proxy gone", GONE, undefined, `${plain}/mcp`, "serve"],
  ["https, proxy closes", PROXY, undefined, `${secure}/mcp`, "close"],
  ["https, proxy with a user closes", WITH_USER, undefined, `${secure}/mcp`, "close"],
  ["https, settings, proxy closes", {}, { httpProxy: PROXY.ZCODE_HTTP_PROXY }, `${secure}/mcp`, "close"],
  ["https, proxy answers 407", PROXY, undefined, `${secure}/mcp`, 407],
  ["https, proxy answers 502", PROXY, undefined, `${secure}/mcp`, 502],
  ["https, proxy gone", GONE, undefined, `${secure}/mcp`, "serve"],
  ["https, CA file absent", {}, { caCertFile: `${SCRATCH}/absent.pem` }, `${secure}/mcp`, "serve"],
  ["redirect, straight", {}, undefined, `${plain}/redirect`, "serve"],
  ["redirect, proxy", PROXY, undefined, `${plain}/redirect`, "serve"],
  ["refresh, straight", {}, undefined, `${plain}/mcp`, "serve", true],
  ["refresh, proxy", PROXY, undefined, `${plain}/mcp`, "serve", true],
  ["refresh, settings", {}, { httpProxy: PROXY.ZCODE_HTTP_PROXY }, `${plain}/mcp`, "serve", true],
  ["refresh, proxy answers 502", PROXY, undefined, `${plain}/mcp`, 502, true],
  ["refresh, proxy gone", GONE, undefined, `${plain}/mcp`, "serve", true],
];

// A credential store in memory; its file path only places the lock of the refresh.
const memoryStore = (entries) => {
  const map = new Map(Object.entries(entries));
  const removeIf = (key, value) => map.get(key) === value && map.delete(key);
  return {
    filePath: `${SCRATCH}/credentials.json`,
    load: async (key) => map.get(key) ?? null,
    loadMany: async (keys) => Object.fromEntries(keys.map((key) => [key, map.get(key) ?? null])),
    save: async (key, value) => void map.set(key, value),
    saveMany: async (all) => Object.entries(all).forEach(([key, value]) => map.set(key, value)),
    saveReplacing: async (key, value, replaced) => {
      replaced.forEach((name) => map.delete(name));
      map.set(key, value);
    },
    delete: async (key) => void map.delete(key),
    deleteIfValue: async (key, value) => removeIf(key, value),
    deleteIfValues: async (all) =>
      Object.fromEntries(Object.entries(all).map(([key, value]) => [key, removeIf(key, value)])),
    deleteManyIfValue: async (guard, value, keys) => {
      if (map.get(guard) !== value) return false;
      keys.forEach((key) => map.delete(key));
      return true;
    },
  };
};

const limit = (work) =>
  Promise.race([
    work.then(
      () => ({ end: "resolved" }),
      (error) => ({
        end: "rejected",
        name: error?.name ?? null,
        code: error?.code ?? null,
        message: error?.message ?? String(error),
        cause: error?.cause?.message ?? null,
      }),
    ),
    new Promise((resolve) => setTimeout(() => resolve({ end: "no end in 10 s" }), 10000)),
  ]);

const only = process.argv[2];
const rows = [];
for (const [name, env, network, url, mode, refresh] of cases) {
  if (only !== undefined && name !== only) continue;
  for (const type of ["http", "sse"]) {
    const oauth = { type: "authorization_code", clientId: "fixture" };
    const config = refresh
      ? { type, url, oauth }
      : { type, url, headers: { Authorization: "Bearer fixture" } };
    // A record of version 2 counts only with its two mirrors beside it.
    const prefix = createCredentialKeyPrefix("one", url, oauth);
    const client = { client_id: "fixture" };
    const tokens = { access_token: "first", token_type: "Bearer", refresh_token: "r1", expires_in: 1 };
    const credentialStore = memoryStore({
      [`${prefix}:authorization_credentials`]: JSON.stringify({
        client_information: client,
        expires_at: 1,
        generation: "first",
        obtained_at: 0,
        published_by: "fixture",
        tokens,
        version: 2,
      }),
      [`${prefix}:client_information`]: JSON.stringify(client),
      [`${prefix}:tokens`]: JSON.stringify(tokens),
    });
    const adapter = createMcpAdapter({ env, network, mcpOAuth: { credentialStore } });
    const { transport } = await adapter.createTransport(config, "one", 1);
    seen.length = 0;
    proxyMode = mode;
    const end = await limit(
      type === "http"
        ? transport.start().then(() => transport.send({ jsonrpc: "2.0", id: 1, method: "ping" }))
        : transport.start(),
    );
    const requests = [...seen];
    await limit(transport.close());
    rows.push(
      mask(
        JSON.stringify({
          case: name,
          type,
          env,
          network: network ?? null,
          url,
          mode,
          refresh: refresh === true,
          provider: transport._authProvider !== undefined,
          requests,
          end,
        }),
      ),
    );
  }
}
if (only !== undefined) {
  console.log(rows.join("\n"));
} else {
  writeFileSync(new URL("./mcp_fetch_node_probe.out", import.meta.url), `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows in mcp_fetch_node_probe.out`);
}
process.exit(0);

// What the original's own createNetworkProxyFetch (adapters/src/network/proxy-fetch.ts) does with a
// redirecting answer, called directly, with a proxy and without one: how many requests leave and
// what comes back. Three rows more: a proxy that refuses a CONNECT, one that closes, one that is
// gone. Under /usr/bin/node over the compiled original; 24.14.0 is not measured. The environment is
// a record handed to the function; two servers on 127.0.0.1 stand for the server and the proxy.
// Run: HOME=<lane scratch home> /usr/bin/node lanes/t23/proxy_fetch_redirect_probe.mjs [case]
// With a case the answer is printed and no record is written.
import { writeFileSync } from "node:fs";
import { createServer } from "node:http";

await import("./node_ts_hooks.mjs");
const { createNetworkProxyFetch } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/dist/network/proxy-fetch.js"
);

const seen = [];
const listen = async (at) => {
  const server = createServer((req, res) => {
    seen.push({ at, line: `${req.method} ${req.url} HTTP/${req.httpVersion}` });
    req.resume();
    req.on("end", () => {
      const status = Number(new URL(req.url, "http://127.0.0.1").pathname.slice(1));
      const headers = { connection: "close", "content-type": "text/plain" };
      if (status !== 200) headers.location = "/200";
      res.writeHead(status, headers);
      res.end(`body of ${status}`);
    });
  });
  server.on("connect", (req, socket) => {
    seen.push({ at, line: `${req.method} ${req.url} HTTP/${req.httpVersion}` });
    socket.on("error", () => {});
    if (req.headers["proxy-authorization"]) socket.destroy();
    else socket.end("HTTP/1.1 407 Refused\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
  });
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
    .replaceAll(`:${gonePort}`, ":GONE");

const PROXY = { ZCODE_HTTP_PROXY: `http://127.0.0.1:${port(proxy)}` };
// The proxy closes a CONNECT that carries a user.
const CLOSES = { ZCODE_HTTP_PROXY: `http://fixture:invented@127.0.0.1:${port(proxy)}` };
const GONE = { ZCODE_HTTP_PROXY: `http://127.0.0.1:${gonePort}` };
const plain = `http://127.0.0.1:${port(target)}`;
const secure = `https://127.0.0.1:${port(target)}`;

// name, environment, address, init
const cases = [];
for (const [where, env] of [["proxy", PROXY], ["straight", {}]]) {
  cases.push([`${where}, GET 302`, env, `${plain}/302`, { method: "GET" }]);
  cases.push([`${where}, POST 307`, env, `${plain}/307`, { method: "POST", body: "x" }]);
  cases.push([`${where}, POST 303`, env, `${plain}/303`, { method: "POST", body: "x" }]);
  cases.push([`${where}, GET 302, follow`, env, `${plain}/302`, { method: "GET", redirect: "follow" }]);
}
cases.push(["https, proxy answers 407", PROXY, `${secure}/200`, { method: "GET" }]);
cases.push(["https, proxy closes", CLOSES, `${secure}/200`, { method: "GET" }]);
cases.push(["plain, proxy gone", GONE, `${plain}/200`, { method: "GET" }]);

const only = process.argv[2];
const rows = [];
for (const [name, env, url, init] of cases) {
  if (only !== undefined && name !== only) continue;
  seen.length = 0;
  let result;
  try {
    const response = await createNetworkProxyFetch({ env })(url, {
      ...init,
      signal: AbortSignal.timeout(5000),
    });
    result = {
      status: response.status,
      statusText: response.statusText,
      location: response.headers.get("location"),
      redirected: response.redirected,
      body: await response.text(),
    };
  } catch (error) {
    result = { name: error.name, code: error.code ?? null, message: error.message };
  }
  rows.push(mask(JSON.stringify({ case: name, env, url, init, requests: [...seen], result })));
}
if (only !== undefined) {
  console.log(rows.join("\n"));
} else {
  writeFileSync(new URL("./proxy_fetch_redirect_probe.out", import.meta.url), `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows in proxy_fetch_redirect_probe.out`);
}
process.exit(0);

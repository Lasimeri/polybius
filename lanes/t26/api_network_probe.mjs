// Rows of the original for providers/api/nodeApiNetwork.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured. The undici is the one the
// package resolves; its version stands in the meta row.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/api_network_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/api_network_probe.mjs record
//
// Every address, user and password is invented. Nothing is contacted but listeners of this process
// on 127.0.0.1; of what arrives there only the first line is kept, or the word `tls`. A port is
// PORT, a file of lanes/t26/api_network is its name.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const FILE = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/providers/api/nodeApiNetwork.ts";
const net = await import(FILE);
const undici = JSON.parse(readFileSync(createRequire(FILE).resolve("undici/package.json"), "utf8")).version;
const rows = [{ kind: "meta", node: process.version, undici }];
const out = new URL("./api_network_probe.out", import.meta.url);
const files = fileURLToPath(new URL("./api_network/", import.meta.url));
const masked = (text) => text.replaceAll(files, "").replace(/127\.0\.0\.1:\d+/g, "127.0.0.1:PORT");

// mergeHostApiCaCertificates
for (const [custom, defaults] of [["own", ["a", "b"]], ["", ["a"]], ["own", []]]) {
  rows.push({ kind: "merge", custom, defaults, answer: net.mergeHostApiCaCertificates(custom, defaults) });
}

// resolveHostProxyForUrl
const PROXY = "http://proxy.example:8080";
const route = (url, options) => rows.push({ kind: "route", url, options, answer: net.resolveHostProxyForUrl(url, options) });
const TARGET = "https://api.example/v1";
for (const httpProxy of [
  undefined, "", "   ", PROXY, ` ${PROXY} `, "proxy.example:8080", "proxy.example", "https://proxy.example", "HTTP://Proxy.Example:80",
  "socks5://proxy.example:1080", "ftp://proxy.example", "not a proxy", "http://", "http:///", "http:proxy.example", "//proxy.example",
  "user:password@proxy.example:8080", "http://user:p%40ss@proxy.example:8080/path?x=1#y", "http://proxy.example:99999", "[::1]:8080",
  "_a://proxy.example", "1http://proxy.example", "http//proxy.example", "localhost:8080", "\u4ee3\u7406.example:8080",
]) route(TARGET, httpProxy === undefined ? {} : { httpProxy });
for (const noProxy of [
  "", " , ", "*", "api.example", "API.EXAMPLE", ".example", "*.example", "*example", "example", "xample", "pi.example",
  "api.example:443", "api.example:80", "api.example:", "https://api.example", "http://api.example:443", "https://api.example/v1",
  "other.example api.example", "other.example,\tapi.example", "other.example;api.example", "*.", ".", ":443", "api.example:443:1",
  "..example", "*..example", "**.example", "api.*", "sub.api.example",
]) route(TARGET, { httpProxy: PROXY, noProxy });
for (const [url, noProxy] of [
  ["http://api.example/", "api.example:80"], ["http://api.example:8080/", "api.example:8080"], ["http://api.example:8080/", "api.example:80"],
  ["https://API.Example/", "api.example"], ["http://[::1]:8080/", "[::1]"], ["http://[::1]:8080/", "[::1]:8080"], ["http://[::1]:8080/", "::1"],
  ["http://127.0.0.1/", "127.0.0.1"], ["http://127.0.0.1/", "127.0.0.0/8"], ["http://api.example./", "api.example"], ["http://[::1]/", "["],
]) route(url, { httpProxy: PROXY, noProxy });
for (const url of ["", "not a url", "/path", "ftp://api.example/", "ws://api.example/", "wss://api.example/", "data:text/plain,a", " https://api.example/ "]) {
  route(url, { httpProxy: "not a proxy", noProxy: "*" });
  route(url, { httpProxy: "not a proxy" });
}

// The life of a transport over doubles: `events` in their order.
const turn = () => new Promise((done) => setTimeout(done, 5));
const life = async (name, options, script) => {
  const events = [];
  let made = 0;
  const plan = { options: [], create: [], close: [] };
  const next = async (list, answer) => {
    const step = list.shift();
    if (step === "fail") throw new Error("scripted");
    if (step) await step();
    return answer;
  };
  const transport = net.createHostApiNetworkTransport(
    () => (events.push("options"), next(plan.options, options)),
    {
      createDispatcher: (way, ca) => {
        const id = `d${++made}`;
        events.push(`create ${id} ${way.kind} ${way.proxyUrl ?? "none"} ${ca ?? "none"}`);
        return next(plan.create, {
          id,
          close: () => (events.push(`close ${id}`), next(plan.close).then(() => void events.push(`closed ${id}`))),
          destroy: () => (events.push(`destroy ${id}`), next(plan.close)),
        });
      },
      fetchWithDispatcher: async (input, init) => (events.push(`fetch ${init.dispatcher.id} ${input}`), new Response("proxied")),
    },
  );
  const fetch = (path, host = "api.example") =>
    transport.fetch(`https://${host}/${path}`).then(
      async (it) => void events.push(`${path}: ${await it.text()}`),
      (error) => void events.push(`${path}: ${error.message}`),
    );
  const wait = (label) => transport.disposeAndWait().then(() => void events.push(`${label} done`));
  const own = globalThis.fetch;
  globalThis.fetch = async (input) => (events.push(`direct ${input}`), new Response("direct"));
  await script({ transport, plan, fetch, wait, events });
  await turn();
  globalThis.fetch = own;
  rows.push({ kind: "life", name, options, events });
};
const gate = () => {
  let open;
  const shut = new Promise((done) => (open = done));
  return { open, wait: () => shut };
};
const PROXIED = { httpProxy: PROXY };
await life("reuse", PROXIED, async ({ fetch }) => { await fetch("one"); await fetch("two"); });
await life("direct", {}, async ({ fetch, transport }) => { await fetch("one"); transport.dispose(); await fetch("two"); });
await life("invalid", { httpProxy: "not a proxy" }, async ({ fetch }) => { await fetch("one"); await fetch("two"); });
await life("two-routes", { ...PROXIED, noProxy: "inner.example", caCertPath: "ca" }, async ({ fetch, transport }) => {
  await fetch("one"); await fetch("two", "inner.example"); await fetch("three", "inner.example"); transport.dispose();
});
await life("options-fail", PROXIED, async ({ fetch, plan }) => { plan.options.push("fail"); await Promise.all([fetch("one"), fetch("two")]); await fetch("three"); });
await life("create-fail", PROXIED, async ({ fetch, plan }) => { plan.create.push("fail"); await Promise.all([fetch("one"), fetch("two")]); await fetch("three"); });
await life("dispose-twice", PROXIED, async ({ fetch, transport, wait }) => { await fetch("one"); transport.dispose(); transport.dispose(); await wait("wait"); await fetch("two"); });
await life("wait-then-dispose", PROXIED, async ({ fetch, transport, wait }) => { await fetch("one"); await wait("wait"); transport.dispose(); await wait("again"); });
await life("dispose-unused", PROXIED, async ({ fetch, wait }) => { await wait("wait"); await fetch("one"); });
await life("dispose-in-options", PROXIED, async ({ fetch, transport, plan }) => {
  const shut = gate(); plan.options.push(shut.wait); const one = fetch("one"); await turn(); transport.dispose(); shut.open(); await one;
});
await life("dispose-in-create", PROXIED, async ({ fetch, transport, plan, events }) => {
  const shut = gate(); plan.create.push(shut.wait); const one = fetch("one"); await turn(); transport.dispose(); await turn(); events.push("open"); shut.open(); await one;
});
await life("wait-in-create", PROXIED, async ({ fetch, wait, plan, events }) => {
  const shut = gate(); plan.create.push(shut.wait); const one = fetch("one"); await turn(); const done = wait("wait"); await turn(); events.push("open"); shut.open(); await one; await done;
});
await life("wait-in-failing-create", PROXIED, async ({ fetch, wait, plan, events }) => {
  const shut = gate(); plan.create.push(() => shut.wait().then(() => { throw new Error("scripted"); }));
  const one = fetch("one"); await turn(); const done = wait("wait"); await turn(); events.push("open"); shut.open(); await one; await done;
});
await life("wait-for-close", PROXIED, async ({ fetch, wait, plan, events }) => {
  const shut = gate(); plan.close.push(shut.wait); await fetch("one"); const done = wait("wait"); await turn(); events.push("open"); shut.open(); await done;
});
await life("close-fails", PROXIED, async ({ fetch, wait, plan }) => { plan.close.push("fail"); await fetch("one"); await wait("wait"); });

// The wire. `serve` answers with the port and what arrived; `reply` gets the socket.
const serve = async (reply) => {
  const seen = [];
  const sockets = new Set();
  const server = createServer((socket) => {
    sockets.add(socket);
    socket.on("error", () => {});
    socket.once("data", (data) => {
      seen.push(data[0] === 0x16 ? "tls" : masked(data.toString("latin1").split("\r\n")[0]));
      reply(socket, data[0] === 0x16);
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return { port: server.address().port, seen, sockets, stop: () => { for (const it of sockets) it.destroy(); server.close(); } };
};
const failure = (error) => {
  const chain = [];
  for (let it = error; it && chain.length < 4; it = it.cause) chain.push({ name: it.name, message: masked(String(it.message)), ...(typeof it.code === "string" ? { code: it.code } : {}) });
  return chain;
};
const limited = (promise, ms = 2000) => Promise.race([promise, new Promise((done) => setTimeout(() => done("still waiting"), ms).unref())]);
const settle = (promise) => limited(promise.then((it) => ({ ok: it }), (error) => ({ error: failure(error) })));
const OK = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
const shut = (socket) => socket.destroy();
const answerOk = (socket, tls) => (tls ? socket.destroy() : socket.write(OK));

// A proxy that refuses with a status, and one that closes without a word: undici dials the second
// again and again, so its row holds the different lines and whether there was more than one.
const refuse = (socket) => socket.end("HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n");
for (const [name, url] of [["http", "http://target.example:8080/path?x=1"], ["https", "https://target.example/path?x=1"]]) {
  for (const [proxied, reply] of [["refuses", refuse], ["closes", shut]]) {
    const proxy = await serve(reply);
    const transport = net.createHostApiNetworkTransport(async () => ({ httpProxy: `http://127.0.0.1:${proxy.port}` }));
    const answer = await settle(transport.fetch(url));
    transport.dispose();
    proxy.stop();
    rows.push({ kind: "first-line", name, proxied, url, seen: [...new Set(proxy.seen)], again: proxy.seen.length > 1, answer });
  }
}
for (const file of ["empty.pem", "text.pem", "broken.pem", "missing.pem"]) {
  for (const scheme of ["http", "https"]) {
    const server = await serve(answerOk);
    const transport = net.createHostApiNetworkTransport(async () => ({ caCertPath: `${files}${file}` }));
    const answer = await settle(transport.fetch(`${scheme}://127.0.0.1:${server.port}/`).then((it) => it.text()));
    await limited(transport.disposeAndWait());
    server.stop();
    rows.push({ kind: "ca", file, scheme, seen: server.seen, answer });
  }
}
// What dispose does to a request on the wire. `held`: the server keeps back the head, the rest of
// the body, or nothing. `through`: a dispatcher (a CA file is named) or the global fetch.
const HEAD = "HTTP/1.1 200 OK\r\ncontent-length: 6\r\n\r\n";
for (const through of ["dispatcher", "global"]) {
  for (const held of ["head", "body", "nothing"]) {
    for (const mode of ["dispose", "disposeAndWait"]) {
      const server = await serve((socket) => socket.write({ head: "", body: `${HEAD}abc`, nothing: `${HEAD}abcdef` }[held]));
      const transport = net.createHostApiNetworkTransport(async () => (through === "dispatcher" ? { caCertPath: `${files}text.pem` } : {}));
      const pending = transport.fetch(`http://127.0.0.1:${server.port}/`);
      const text = settle(pending.then((it) => (held === "nothing" ? "not read" : it.text())));
      await (held === "head" ? new Promise((done) => setTimeout(done, 100)) : pending);
      const events = [];
      const watched = text.then((it) => events.push(it === "still waiting" ? it : it.error ? "request failed" : "request done"));
      const waited = mode === "dispose" ? transport.dispose() : transport.disposeAndWait().then(() => events.push("wait done"));
      await new Promise((done) => setTimeout(done, 200));
      events.push("the server sends the rest");
      for (const it of server.sockets) if (!it.destroyed && held !== "nothing") it.write(held === "head" ? `${HEAD}abcdef` : "def");
      await limited(Promise.all([watched, waited]));
      server.stop();
      rows.push({ kind: "wire", through, held, mode, events, answer: await text });
    }
  }
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  console.log(ascii(rows[0]));
  for (const kind of ["merge", "route"]) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(3, all.length - 1)]).slice(0, 300));
  }
  for (const row of rows.filter((it) => it.kind === "first-line")) console.log(ascii(row).slice(0, 520));
  for (const kind of ["life", "ca", "wire"]) console.log(kind, rows.filter((it) => it.kind === kind).length);
  console.log("rows that name the machine:", rows.filter((it) => /\/home|media|NVMe/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
process.exit(0);

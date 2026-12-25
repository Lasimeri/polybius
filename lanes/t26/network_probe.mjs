// Rows of the original for the two network files of group C: bots/providers/providerRequest.ts and
// model-provider/remoteModelCatalog.ts, against a server on 127.0.0.1 that this probe starts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/network_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/network_probe.mjs record
//
// Every key, token, header value and path is invented. The server's port stands as PORT; the host
// header and the engine's user agent are left out. `script` is what the server answers, one entry
// for each request; `then` says what it does instead of a whole answer:
//   stall-head: nothing is sent        stall-body: more is announced than is sent, and it waits
//   cut-head: the connection is closed cut-body: more is announced than is sent, and it closes
import { existsSync, writeFileSync } from "node:fs";
import net from "node:net";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { fetchBotProvider, fetchBotProviderJson } = await import(`${SERVICES}/bots/providers/providerRequest.ts`);
const { createRemoteModelCatalogExecutor } = await import(`${SERVICES}/model-provider/remoteModelCatalog.ts`);

const LIMIT_MS = 200;
const rows = [{ kind: "meta", node: process.version, limitMs: LIMIT_MS }];
const KEPT = /^(authorization|content-type|anthropic-version|x-.*)$/;

async function withServer(script, work) {
  const seen = [];
  const sockets = new Set();
  let onRequest = () => {};
  const server = net.createServer((socket) => {
    sockets.add(socket);
    let input = "";
    socket.on("error", () => {});
    socket.on("data", (data) => {
      input += data.toString("latin1");
      const end = input.indexOf("\r\n\r\n");
      if (end < 0) return;
      const [first, ...lines] = input.slice(0, end).split("\r\n");
      const headers = lines.map((line) => [line.slice(0, line.indexOf(":")).toLowerCase(), line.slice(line.indexOf(":") + 1).trim()]);
      const length = Number(headers.find(([name]) => name === "content-length")?.[1] ?? 0);
      const body = input.slice(end + 4);
      if (body.length < length) return;
      input = "";
      const [method, target] = first.split(" ");
      seen.push({ method, target, headers: headers.filter(([name]) => KEPT.test(name)).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)), body });
      const answer = script[seen.length - 1];
      if (answer && answer.then !== "stall-head") {
        if (answer.then === "cut-head") return void socket.destroy();
        const bytes = Buffer.from(answer.body ?? "", "utf8");
        const announced = bytes.length + (answer.then ? 5 : 0);
        const head = [`HTTP/1.1 ${answer.status} ${answer.reason ?? ""}`, ...(answer.headers ?? []).map(([name, value]) => `${name}: ${value}`), `content-length: ${announced}`, "connection: close"];
        socket.write(Buffer.concat([Buffer.from(`${head.join("\r\n")}\r\n\r\n`, "latin1"), bytes]));
        if (answer.then !== "stall-body") socket.end();
      }
      onRequest();
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const port = server.address().port;
  if (script.length === 0) await new Promise((done) => server.close(done));
  const result = await work((text) => text.replaceAll("PORT", String(port)), (call) => (onRequest = call));
  for (const socket of sockets) socket.destroy();
  if (script.length > 0) await new Promise((done) => server.close(done));
  return JSON.parse(JSON.stringify({ seen, ...result }).replaceAll(`127.0.0.1:${port}`, "127.0.0.1:PORT"));
}

const failure = (error) => ({ error: { name: error.name, message: error.message } });
const parses = (text) => {
  try {
    JSON.parse(text.replace(/^\ufeff/, ""));
    return true;
  } catch {
    return false;
  }
};

// bots/providers/providerRequest.ts. An empty script is a port on which nothing listens.
const BOT = "http://127.0.0.1:PORT/bot1:INVENTED-TOKEN/send";
async function provider(name, call, script, { url = BOT, init = {}, abort, limitMs } = {}) {
  const row = await withServer(script, async (put, onRequest) => {
    const controller = new AbortController();
    if (abort === "before") controller.abort();
    if (abort === "during") onRequest(() => controller.abort());
    const run = call === "json" ? fetchBotProviderJson : fetchBotProvider;
    try {
      const answer = await run(put(url), abort ? { ...init, signal: controller.signal } : init, limitMs);
      return { answer, hasPayload: answer.payload !== undefined };
    } catch (error) {
      return failure(error);
    }
  });
  rows.push({ kind: "provider", name, call, url, init, ...(abort ? { abort } : {}), ...(limitMs ? { limitMs } : {}), script, ...row });
}
const BODIES = ["", "{}", '{"ok":true,"result":{"b":1,"a":[1.5,null]}}', "null", "0", "false", '""', " ", " [1] \n", "[1,2", "denied INVENTED-TOKEN", '\ufeff{"a":1}', '{"a":1}x', '{"t":"\u00e9"}'];
for (const body of BODIES) {
  for (const status of [200, 403]) {
    await provider("body", "json", [{ status, reason: "R", body }]);
  }
}
for (const status of [200, 201, 204, 299, 300, 400, 404, 500]) {
  for (const call of ["plain", "json"]) await provider("status", call, [{ status, reason: "" }]);
}
await provider("not-json-plain", "plain", [{ status: 200, body: "no json" }]);
await provider("log-id", "json", [{ status: 200, headers: [["X-Tt-Logid", "log-1"]], body: "{}" }]);
await provider("log-id-twice", "json", [{ status: 500, headers: [["x-tt-logid", "log-1"], ["x-tt-logid", "log-2"]], body: "no" }]);
await provider("log-id-empty", "json", [{ status: 200, headers: [["x-tt-logid", ""]], body: "{}" }]);
const POST = { method: "POST", headers: { "content-type": "application/json", "x-one": "1" }, body: '{"text":"hi"}' };
await provider("post", "json", [{ status: 200, body: "{}" }], { init: POST });
await provider("post-text", "plain", [{ status: 200 }], { init: { method: "post", body: "hi" } });
await provider("redirect", "json", [{ status: 302, headers: [["location", "/next"]] }, { status: 200, body: "[1]" }], { init: POST });
for (const call of ["plain", "json"]) {
  await provider("stall-head", call, [{ status: 200, then: "stall-head" }], { limitMs: LIMIT_MS });
  await provider("stall-body", call, [{ status: 200, body: "{}", then: "stall-body" }], { limitMs: LIMIT_MS });
  await provider("cut-head", call, [{ status: 200, then: "cut-head" }]);
  await provider("cut-body", call, [{ status: 200, body: "{}", then: "cut-body" }]);
  await provider("refused", call, []);
  await provider("abort-before", call, [{ status: 200 }], { abort: "before" });
  await provider("abort-during", call, [{ status: 200, then: "stall-head" }], { abort: "during" });
  await provider("abort-body", call, [{ status: 200, body: "{}", then: "stall-body" }], { abort: "during" });
}
for (const url of ["", "no address INVENTED-TOKEN", "ftp://127.0.0.1:PORT/bot1:INVENTED-TOKEN/send", "http://user:pass@127.0.0.1:PORT/bot1:INVENTED-TOKEN/send"]) {
  await provider("address", "json", [{ status: 200, body: "{}" }], { url });
}
await provider("header", "json", [{ status: 200, body: "{}" }], { init: { headers: { "x-key": "INVENTED\nTOKEN" } } });

// model-provider/remoteModelCatalog.ts over the network.
const BASE = "http://127.0.0.1:PORT/v1";
const page = (ids, cursor) => JSON.stringify({ data: ids.map((id) => ({ id })), has_more: cursor !== undefined, ...(cursor === undefined ? {} : { last_id: cursor }) });
const ok = (body) => ({ status: 200, reason: "OK", body });
const realTimeout = AbortSignal.timeout;
async function catalog(name, input, script, { limitMs } = {}) {
  const full = { apiType: "openai-chat-completions", baseUrl: BASE, apiKey: "sk-invented", ...input };
  if (limitMs) AbortSignal.timeout = () => realTimeout.call(AbortSignal, limitMs);
  const row = await withServer(script, async (put) => ({ answer: await createRemoteModelCatalogExecutor({})({ ...full, baseUrl: put(full.baseUrl) }) }));
  AbortSignal.timeout = realTimeout;
  const last = script[row.seen.length - 1];
  const notJson = last !== undefined && last.status === 200 && last.then === undefined && !parses(last.body);
  rows.push({ kind: "catalog", name, input: full, ...(limitMs ? { limitMs } : {}), script, ...(notJson ? { notJsonBytes: Buffer.byteLength(last.body) } : {}), ...row });
}
await catalog("two-pages", {}, [ok(page(["m1", "m2"], "m2")), ok(page(["m2", " m3 "]))]);
await catalog("endless", {}, Array.from({ length: 12 }, (_, index) => ok(page([`m${index}`], `c${index}`))));
await catalog("same-cursor", {}, Array.from({ length: 12 }, () => ok(page(["m"], "m"))));
await catalog("odd-cursor", { baseUrl: `${BASE}/?x=1&after=z&y=a%20b&after=w#part` }, [ok(page(["a"], "a b&c=d+\u00e9/~*'()")), ok(page(["b"]))]);
await catalog("anthropic", { apiType: "anthropic-messages", headers: { "Anthropic-Version": "2099-01-01", "X-Own": " v\n" } }, [ok(page(["a"], "a")), ok(page([]))]);
await catalog("no-key", { apiKey: undefined }, [ok(page(["a"]))]);
await catalog("same-header-twice", { headers: { "X-One": "1", "x-one": "2" } }, [ok(page(["a"]))]);
for (const [status, reason] of [[401, "Unauthorized"], [404, "Not Found"], [404, ""], [500, "sk-invented"], [204, ""], [300, "Many"]]) {
  await catalog("status", {}, [{ status, reason, ...(status === 204 ? {} : { body: "denied" }) }]);
}
await catalog("second-page-fails", {}, [ok(page(["a"], "a")), { status: 429, reason: "Slow down", body: "" }]);
for (const body of ['{"hello":1}', "[]", "null", '"x"', '{"data":{}}', "", "invalid key sk-invented", "sk-invent", '{"data":[', `\ufeff${page(["bom"])}`]) {
  await catalog("body", {}, [ok(body)]);
}
for (const baseUrl of ["", "  ", "nope", "ftp://127.0.0.1:PORT/v1", "http://user:pa%40ss@127.0.0.1:PORT/v1?api_key=query-invented#hash-invented", "http://user@127.0.0.1:PORT/v1"]) {
  await catalog("address", { baseUrl }, [ok(page(["a"]))]);
}
await catalog("key-with-line-break", { apiKey: "invented-key\nprivate-tail" }, [ok(page(["a"]))]);
await catalog("key-above-latin", { apiKey: "invented\u20ackey" }, [ok(page(["a"]))]);
await catalog("header-value", { headers: { "X-Own": "invented\u0001value" } }, [ok(page(["a"]))]);
await catalog("header-name", { headers: { "X Own": "invented-value" } }, [ok(page(["a"]))]);
await catalog("header-name-empty", { headers: { "": "invented-value" } }, [ok(page(["a"]))]);
await catalog("header-name-above-latin", { headers: { "X\u20ac": "invented-value" } }, [ok(page(["a"]))]);
await catalog("header-two-faults", { headers: { "X Own": "a", "X-Two": "\u20ac" } }, [ok(page(["a"]))]);
await catalog("redirect", {}, [{ status: 302, headers: [["location", "/other"]], body: "" }, ok(page(["a"]))]);
await catalog("refused", {}, []);
await catalog("cut-head", {}, [{ status: 200, then: "cut-head" }]);
await catalog("cut-body", {}, [{ status: 200, body: "{}", then: "cut-body" }]);
await catalog("stall-head", {}, [{ status: 200, then: "stall-head" }], { limitMs: LIMIT_MS });
await catalog("stall-body", {}, [{ status: 200, body: "{}", then: "stall-body" }], { limitMs: LIMIT_MS });

// The redaction alone: a text that the fetch of the original throws, and a status that it answers.
const FAR = "https://gateway.example/v1";
const run = (input, fetch) => createRemoteModelCatalogExecutor({ fetch })({ apiType: "openai-chat-completions", baseUrl: FAR, ...input });
async function redact(input, message) {
  const answer = await run(input, async () => { throw new Error(message); });
  rows.push({ kind: "redact", input: { apiType: "openai-chat-completions", baseUrl: FAR, ...input }, message, answer });
}
const all = (secret) => `${secret}; ${JSON.stringify(secret)}; ${encodeURIComponent(secret)}`;
await redact({ apiKey: "sk-invented" }, "connection refused");
for (const secret of ["sk-invented", " sk-spaces ", "line\nbreak", 'quote"and\\slash', "cl\u00e9 \u20ac/+", "a.b*c$&"]) {
  await redact({ apiKey: secret }, `${all(secret)}; ${secret.trim()}`);
  await redact({ headers: { "X-Own": secret } }, `${all(secret)}; ${secret.trim()}`);
}
for (const value of ["Bearer invented-token", "bearer  invented-token", "BASIC invented-token", "Ba\u017fic invented-token", "Token invented-token", "Bearer", "Bearer ", " Bearer invented-token"]) {
  await redact({ headers: { Authorization: value } }, `one invented-token two ${value} three Bearer`);
}
await redact({ apiKey: "abc", headers: { a: "abcdef", b: "bcd" } }, "abcdef abc bcd xbcdx");
await redact({ apiKey: "RED", headers: { a: "invented" } }, "invented RED");
await redact({ apiKey: "RED", headers: { a: "ACT" } }, "ACT RED");
await redact({ apiKey: "" , headers: { a: "", b: " " } }, "nothing  here");
await redact({ baseUrl: "https://us%40er:pa%20ss@gateway.example/v1?k=va%20lue&k=other&e=#fr%20ag" }, "us%40er us@er pa%20ss pa ss va%20lue va lue va+lue other fr%20ag fr ag");
async function status(input, code, reason) {
  const answer = await run(input, async () => new Response(null, { status: code, statusText: reason }));
  rows.push({ kind: "status", input: { apiType: "openai-chat-completions", baseUrl: FAR, ...input }, status: code, reason, answer });
}
const SECRET_URL = "https://user:password@gateway.example/v1?api_key=query-invented#hash-invented";
await status({}, 404, "Not Found");
await status({}, 503, "");
await status({ baseUrl: SECRET_URL, headers: { "X-Own": "invented-value" } }, 404, "invented-value");
await status({ baseUrl: SECRET_URL }, 500, "user password query-invented hash-invented");
await status({ baseUrl: "https://gateway.example:8443/a%20b/", apiKey: "gateway" }, 401, "No");
await status({ baseUrl: "https://gateway.example/v1/path-token" }, 401, "No");

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = new URL("./network_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const [kind, name] of [["provider", "body"], ["provider", "stall-body"], ["provider", "redirect"], ["provider", "abort-during"], ["catalog", "two-pages"], ["catalog", "key-with-line-break"], ["catalog", "stall-head"], ["redact"], ["status"]]) {
    console.log(ascii(rows.find((it) => it.kind === kind && it.name === name)).slice(0, 900));
  }
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}

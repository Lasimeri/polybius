// Block B of lane t3: what the original WebFetch answers. URL rules, the literal egress guard,
// redirects, HTML to markdown, the processing prompt, the handler's outputs over a scripted HTTP
// client port and model, the error texts, the cache, the model content, and the permission
// decisions per mode. Pinned in crates/zc-core/src/tool/handlers/webfetch*.rs, the adapter tests
// of crates/zc-adapters/src/http/ and the polybius tests.
// Run: ./x js lanes/t3/webfetch_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const G = "/path/to/polybius-dev/ref/golden/req-001.json";
const W = await import(`${P}/core/src/tool/handlers/webfetch.ts`);
const U = await import(`${P}/core/src/tool/handlers/webfetch-url.ts`);
const E = await import(`${P}/core/src/tool/handlers/webfetch-egress-guard.ts`);
const C = await import(`${P}/core/src/tool/handlers/webfetch-content.ts`);
const PR = await import(`${P}/core/src/tool/handlers/webfetch-processing.ts`);
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const fs = await import("node:fs");

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));
const attempt = (f: () => unknown) => { try { const value = f(); return { ok: value instanceof URL ? value.toString() : value }; } catch (error) { return { error: (error as Error).message, code: (error as { context?: { webFetchCode?: string } }).context?.webFetchCode }; } };
const attemptAsync = async (f: () => Promise<unknown>) => { try { return { ok: await f() }; } catch (error) { return { error: (error as Error).message, code: (error as { context?: { webFetchCode?: string } }).context?.webFetchCode, type: (error as { type?: string }).type }; } };

// A. The definition against the golden request.
const golden = JSON.parse(fs.readFileSync(G, "utf8")).body.tools.find((tool: { function: { name: string } }) => tool.function.name === "WebFetch").function;
out("def WebFetch", { description: W.webFetchToolEntry.metadata.description === golden.description, parameters: JSON.stringify(W.webFetchToolEntry.inputSchema) === JSON.stringify(golden.parameters) });
const { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, searchHint, timeoutMs, maxOutputBytes } = W.webFetchToolEntry.metadata;
out("meta WebFetch", { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, searchHint, timeoutMs, maxOutputBytes, permission: W.webFetchToolEntry.permission, cancellation: W.webFetchToolEntry.cancellation, resultBudget: W.webFetchToolEntry.resultBudget });

// B. URL rules.
for (const url of ["https://Example.COM", "http://example.com/a b?q=1#f", "http://example.com:443/x", "http://example.com:80/x", " https://docs.rs/serde ", "ftp://example.com/", "https://user:pw@example.com/", "https://localhost/x", "https://a.localhost/", "https://printer.local/", "https://intranet/", "https://127.0.0.1/", "https://10.0.0.1/", "https://[::1]/", "https://8.8.8.8/", "not a url", "https://" + "a".repeat(1990) + ".com/", "https://example.com./"]) {
  out(`url ${JSON.stringify(url.length > 60 ? url.slice(0, 20) + "...(" + url.length + ")" : url)}`, attempt(() => U.normalizeWebFetchUrl(url)));
}
for (const host of ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "198.18.0.1", "198.20.0.1", "0.0.0.0", "255.255.255.255", "224.0.0.1", "192.0.2.1", "8.8.8.8", "1.1.1.1", "[::1]", "[::ffff:127.0.0.1]", "[::ffff:8.8.8.8]", "[64:ff9b::a00:1]", "[64:ff9b::808:808]", "[fe80::1]", "[fc00::1]", "[2001:db8::1]", "[2606:4700::1111]", "[64:ff9b:1::1]", "[2001:10::1]", "localhost", "x.localhost", "example.com"]) {
  out(`egress ${host}`, attempt(() => E.assertWebFetchLiteralEgress(new URL(`https://${host}/`))));
}
for (const [from, to] of [["https://example.com/a", "https://www.example.com/b"], ["https://www.example.com/a", "https://example.com/b"], ["https://example.com/a", "https://other.com/b"], ["https://example.com/a", "http://example.com/b"], ["https://example.com/a", "https://example.com:8443/b"], ["https://example.com/a", "https://u:p@example.com/b"], ["https://example.com/a", "https://127.0.0.1/b"], ["https://example.com:443/a", "https://example.com/b"]]) {
  out(`redirect ${from} -> ${to}`, U.isPermittedRedirect(new URL(from), new URL(to)));
}
out("redirect resolve", [U.resolveRedirectUrl("/next?x=1", new URL("https://example.com/a/b")).toString(), U.resolveRedirectUrl("../c", new URL("https://example.com/a/b")).toString(), attempt(() => U.resolveRedirectUrl("http://[bad", new URL("https://example.com/")))]);
out("redact", U.redactUrlCredentials(new URL("https://u:p@example.com/x")));

// C. Content.
const enc = (text: string) => new TextEncoder().encode(text);
const html = `<!doctype html><html><head><title>T</title><style>p{}</style><script>var x = "<p>";</script></head><body>
<!-- note -->
<h1>Main  Title</h1>
<p>First &amp; second &lt;tag&gt; &quot;q&quot; &#39;s&#39; &#x41;&#66;&nbsp;end.</p>
<div>  spaced   out	text </div>
<ul><li>one</li><li><a href="https://example.com/x">link</a></li></ul>


<h3 class="c">Sub</h3><br/>line<br>two
<noscript>no</noscript><table><tr><td>a</td><td>b</td></tr></table>
</body></html>`;
out("content html", attempt(() => C.extractReadableContent(enc(html), "text/html; charset=utf-8")));
out("content text", attempt(() => C.extractReadableContent(enc("  plain text \n"), "text/plain")));
out("content json", attempt(() => C.extractReadableContent(enc('{"a":1}'), "application/json")));
out("content empty type", attempt(() => C.extractReadableContent(enc("x"), "")));
out("content xhtml", attempt(() => C.extractReadableContent(enc("<p>x</p>"), "application/xhtml+xml")));
out("content binary", attempt(() => C.extractReadableContent(enc("x"), "image/png")));
out("content html in other type", attempt(() => C.extractReadableContent(enc("<b>x</b>y"), "application/vnd.something+html")));
out("truncate short", C.truncateContentForModel("abc"));
const long = C.truncateContentForModel("x".repeat(100_005));
out("truncate long", [long.truncated, long.content.length, long.content.slice(-60)]);

// D. Processing.
const captured: unknown[] = [];
const model = (text: string) => ({ optionSpecs: { maxOutputTokens: { max: 3000 }, reasoningLevel: { values: ["off", "high"] } }, generateText: async (request: { messages: { content: string }[]; options: unknown }) => { captured.push({ content: request.messages[0]!.content, options: request.options }); return { text }; } });
const ctx = (extra: Record<string, unknown> = {}) => ({ toolCallId: "call_1", sessionId: "sess_1", traceId: "t", turnId: "turn_1", workspaceRoot: "/w", workingDirectory: "/w", abortSignal: new AbortController().signal, ...extra });
const fetched = (content: string, contentType = "text/html") => ({ bytes: 10, content, contentType, finalUrl: "https://example.com/", redirects: [], sizeBytes: content.length, status: 200, statusText: "OK" });
out("process plain", await attemptAsync(() => PR.processFetchedContent({ url: "https://example.com/", prompt: "What is it?" }, fetched("Body text"), ctx({ model: model("  An answer.  ") }))));
out("process plain prompt", captured.at(-1));
out("process preapproved", await attemptAsync(() => PR.processFetchedContent({ url: "https://docs.python.org/3/", prompt: "Summarize" }, fetched("Doc text"), ctx({ model: model("") }), { preapprovedUrl: true })));
out("process preapproved prompt", captured.at(-1));
out("process markdown direct", await attemptAsync(() => PR.processFetchedContent({ url: "https://docs.python.org/3/", prompt: "Summarize" }, fetched("# Doc", "text/markdown; charset=utf-8"), ctx(), { preapprovedUrl: true })));
out("process no model", await attemptAsync(() => PR.processFetchedContent({ url: "https://example.com/", prompt: "x" }, fetched("b"), ctx())));
const failing = { optionSpecs: { maxOutputTokens: { max: 99999 }, reasoningLevel: { values: ["low"] } }, generateText: async () => { throw new Error("model down"); } };
out("process failing model", await attemptAsync(() => PR.processFetchedContent({ url: "https://example.com/", prompt: "x" }, fetched("b"), ctx({ model: failing }))));

// E. The handler over a scripted HTTP client port.
type Resp = { status: number; statusText?: string; headers?: Record<string, string>; body?: string };
const port = (routes: Record<string, Resp | Error>) => { const seen: unknown[] = []; return { seen, request: async (request: { url: string; method: string; headers: Record<string, string>; timeoutMs: number; maxResponseBytes: number; redirect: string }) => { seen.push({ url: request.url, method: request.method, headers: request.headers, timeoutMs: request.timeoutMs, maxResponseBytes: request.maxResponseBytes, redirect: request.redirect }); const route = routes[request.url]; if (!route) throw new Error(`no route ${request.url}`); if (route instanceof Error) throw route; const body = enc(route.body ?? ""); return { url: request.url, status: route.status, statusText: route.statusText ?? "", headers: route.headers ?? {}, body, bytes: body.byteLength, durationMs: 5 }; } }; };
const strip = (output: Record<string, unknown>) => { const { durationMs, ...rest } = output; return rest; };
const run = async (label: string, input: unknown, http: ReturnType<typeof port> | undefined, extra: Record<string, unknown> = {}) => {
  W.clearWebFetchCacheForTests();
  const events: unknown[] = [];
  const result = await attemptAsync(async () => strip(await W.webFetchToolEntry.handler(input, ctx({ httpClientPort: http, model: model("Model answer."), emitEvent: async (event: { payload: Record<string, unknown> }) => { const { requestId, startedAt, completedAt, durationMs, ...rest } = event.payload; events.push(rest); }, ...extra }))));
  out(`handler ${label}`, result);
  if ("ok" in result) out(`handler ${label} content`, W.webFetchToolEntry.formatModelContent(result.ok));
  if (http) out(`handler ${label} requests`, http.seen);
  out(`handler ${label} events`, events);
};
await run("html", { url: "http://example.com/page", prompt: "What?" }, port({ "https://example.com/page": { status: 200, statusText: "OK", headers: { "content-type": "text/html" }, body: "<h1>Hi</h1><p>Body</p>" } }));
out("handler html prompt", captured.at(-1));
await run("404", { url: "https://example.com/missing", prompt: "x" }, port({ "https://example.com/missing": { status: 404, headers: { "retry-after": "120" } } }));
await run("503 bad retry", { url: "https://example.com/busy", prompt: "x" }, port({ "https://example.com/busy": { status: 503, statusText: "", headers: { "retry-after": "Wed, 21 Oct" } } }));
await run("999 status", { url: "https://example.com/odd", prompt: "x" }, port({ "https://example.com/odd": { status: 999, statusText: "" } }));
await run("cross-host redirect", { url: "https://example.com/r", prompt: "Find it" }, port({ "https://example.com/r": { status: 301, statusText: "Moved Permanently", headers: { location: "https://other.com/target" } } }));
await run("same-host redirect", { url: "https://example.com/r", prompt: "x" }, port({ "https://example.com/r": { status: 302, headers: { Location: "/final" } }, "https://example.com/final": { status: 200, headers: { "content-type": "text/plain" }, body: "Final text" } }));
await run("redirect no location", { url: "https://example.com/r", prompt: "x" }, port({ "https://example.com/r": { status: 307 } }));
const loop: Record<string, Resp> = {}; for (let i = 0; i <= 11; i++) loop[`https://example.com/l${i}`] = { status: 302, headers: { location: `/l${i + 1}` } };
await run("too many redirects", { url: "https://example.com/l0", prompt: "x" }, port(loop));
await run("unsupported type", { url: "https://example.com/img", prompt: "x" }, port({ "https://example.com/img": { status: 200, headers: { "content-type": "image/png" }, body: "PNG" } }));
await run("proxy blocked", { url: "https://example.com/p", prompt: "x" }, port({ "https://example.com/p": { status: 403, headers: { "x-proxy-error": "blocked-by-allowlist" } } }));
const netError = new Error("fetch failed", { cause: Object.assign(new Error("connect ECONNREFUSED 1.2.3.4:443"), { code: "ECONNREFUSED" }) });
await run("network error", { url: "https://example.com/n", prompt: "x" }, port({ "https://example.com/n": netError }));
// The core resolves `@zcode/contracts` to the built package: the error class must be the same.
const { createHttpClientError } = await import(`${P}/contracts/dist/index.js`);
await run("too large", { url: "https://example.com/big", prompt: "x" }, port({ "https://example.com/big": createHttpClientError({ code: "too_large", url: "https://example.com/big", message: "HTTP response is too large: bytes>10485760" }) }));
await run("egress blocked", { url: "https://example.com/e", prompt: "x" }, port({ "https://example.com/e": createHttpClientError({ code: "egress_blocked", url: "https://example.com/e", message: "HTTP public egress blocked example.com because it resolved to a non-public address 10.0.0.1" }) }));
await run("no port", { url: "https://example.com/x", prompt: "x" }, undefined);
await run("local url", { url: "https://localhost/x", prompt: "x" }, port({}));
await run("private ip", { url: "https://192.168.1.1/x", prompt: "x" }, port({}));
await run("preapproved markdown", { url: "https://docs.python.org/3/x", prompt: "x" }, port({ "https://docs.python.org/3/x": { status: 200, headers: { "content-type": "text/markdown" }, body: "# Python\nDocs" } }));
// Cache: the second call of the same URL is a cache hit and makes no request.
W.clearWebFetchCacheForTests();
const cachePort = port({ "https://example.com/c": { status: 200, headers: { "content-type": "text/plain" }, body: "Cached body" } });
const first = strip(await W.webFetchToolEntry.handler({ url: "https://example.com/c", prompt: "a" }, ctx({ httpClientPort: cachePort, model: model("A") })));
const second = strip(await W.webFetchToolEntry.handler({ url: "https://example.com/c", prompt: "b" }, ctx({ httpClientPort: cachePort, model: model("B") })));
out("cache", [first.cacheHit, second.cacheHit, cachePort.seen.length, second.result]);
out("format content", [W.webFetchToolEntry.formatModelContent({ result: "r", finalUrl: "u" }), W.webFetchToolEntry.formatModelContent("plain"), W.webFetchToolEntry.formatModelContent({ result: "r" })]);

// E2. The ipaddr.js the egress guard resolves (its special ranges decide "unicast"), more
// addresses for the guard, and node's STATUS_CODES (the status text of an empty reason).
const ipaddrPath = Bun.resolveSync("ipaddr.js", `${P}/core/src/tool/handlers/`);
const ipaddrPkg = JSON.parse(fs.readFileSync(ipaddrPath.replace(/lib\/ipaddr\.js$/, "package.json"), "utf8"));
const ipaddr = (await import(ipaddrPath)).default;
out("ipaddr version", [ipaddrPkg.version]);
const ranges = (kind: { prototype: { SpecialRanges: Record<string, unknown> } }) => Object.fromEntries(Object.entries(kind.prototype.SpecialRanges).map(([name, list]) => [name, (Array.isArray((list as unknown[])[0]) ? list as [unknown, number][] : [list as [unknown, number]]).map(([address, bits]) => `${(address as { toString(): string }).toString()}/${bits}`)]));
out("ipaddr v4 ranges", ranges(ipaddr.IPv4));
out("ipaddr v6 ranges", ranges(ipaddr.IPv6));
for (const host of ["[2002::1]", "[2001::1]", "[2001:3::1]", "[2001:30::1]", "[2001:4:112::1]", "[2620:4f:8000::1]", "[::]", "[ff02::1]", "[::ffff:0:102:304]", "[64:ff9b::7f00:1]", "[100::1]", "[2001:2::1]", "[2001:1::1]", "192.88.99.1", "192.175.48.1", "192.52.193.1", "240.0.0.1", "192.0.0.1", "203.0.113.5", "198.51.100.7", "100.127.255.255", "100.128.0.0"]) {
  out(`egress ${host}`, attempt(() => E.assertWebFetchLiteralEgress(new URL(`https://${host}/`))));
}
const { STATUS_CODES } = await import("node:http");
out("status codes", STATUS_CODES);

// E3. The adapter's public egress check (a scripted DNS lookup).
const EP = await import(`${P}/adapters/src/http/public-egress-policy.ts`);
for (const [url, addresses] of [["https://example.com/", ["93.184.215.14"]], ["https://example.com/", ["10.0.0.1"]], ["https://example.com/", []], ["http://localhost/", ["127.0.0.1"]], ["http://intranet/", ["8.8.8.8"]], ["http://127.0.0.1/", []], ["http://8.8.8.8/", []]] as const) {
  const lookup = async () => addresses.map((address) => ({ address, family: address.includes(":") ? 6 : 4 }));
  try { await EP.assertPublicEgressDestination(new URL(url), lookup); out(`public egress ${url} ${JSON.stringify(addresses)}`, null); } catch (error) { out(`public egress ${url} ${JSON.stringify(addresses)}`, [(error as Error).message, (error as { code?: string }).code]); }
}

// F. Permission decisions per mode, for an ordinary URL and a preapproved one.
const service = new PermissionService();
for (const [mode, planEnabled] of [["build", undefined], ["edit", undefined], ["build", true], ["guarded", undefined], ["yolo", undefined]] as const) {
  for (const url of ["https://example.com/page", "https://docs.python.org/3/", "https://127.0.0.1/"]) {
    const input = { url, prompt: "x" };
    const decision = service.checkPermission({ toolName: "WebFetch", input, riskLevel: "medium", mode, planEnabled, workingDirectory: "/w" }, resolveRuntimePermissionCapability(W.webFetchToolEntry, input, { mode }), null);
    out(`decide ${mode}${planEnabled ? "+plan" : ""} ${url}`, [decision.decision, decision.ruleId, decision.reason, decision.approvalMode ?? null]);
  }
}
const ruled = service.checkPermission({ toolName: "WebFetch", input: { url: "https://example.com/page", prompt: "x" }, riskLevel: "medium", mode: "build", workingDirectory: "/w" }, resolveRuntimePermissionCapability(W.webFetchToolEntry, {}, { mode: "build" }), { allow: [{ toolName: "WebFetch", ruleContent: "domain:example.com" }] });
out("decide build with domain rule", [ruled.decision, ruled.ruleId]);
const { buildDefaultPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-suggestions.ts`);
out("suggested rules", buildDefaultPermissionUpdates("WebFetch", { url: "https://Docs.Example.com:8443/a?b", prompt: "x" }));

// What the MCP SDK 2.0.0 auth helpers the original calls (discoverOAuthServerInfo,
// selectResourceURL, refreshAuthorization, exchangeAuthorization, registerClient,
// startAuthorization) send to and accept from a server of my own on 127.0.0.1.
// Run: ./x js lanes/t22/sdk_auth_probe.ts
import {
  discoverOAuthServerInfo,
  selectResourceURL,
  refreshAuthorization,
  exchangeAuthorization,
  registerClient,
  startAuthorization,
  OAuthError,
} from "@modelcontextprotocol/client";

type Reply = { status: number; body: unknown };
let replies: Record<string, Reply> = {};
const seen: string[] = [];
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    const url = new URL(req.url);
    const body = req.method === "POST" ? await req.text() : "";
    seen.push(`${req.method} ${url.pathname}${url.search} auth=${req.headers.get("authorization") ?? "-"} ct=${req.headers.get("content-type") ?? "-"} accept=${req.headers.get("accept") ?? "-"} proto=${req.headers.get("mcp-protocol-version") ?? "-"} body=${body}`);
    const reply = replies[`${req.method} ${url.pathname}`];
    if (!reply) return new Response("nf", { status: 404 });
    return new Response(typeof reply.body === "string" ? reply.body : JSON.stringify(reply.body), { status: reply.status, headers: { "content-type": "application/json" } });
  },
});
const base = `http://127.0.0.1:${server.port}`;
const mask = (v: unknown) => JSON.stringify(v ?? null).split(base).join("BASE").split(String(server.port)).join("PORT");
const out = (k: string, n: string, v: unknown) => console.log(`${k}\t${n}\t${mask(v)}`);
const flush = (n: string) => { out("seen", n, seen.splice(0)); };
const err = (e: unknown) => e instanceof OAuthError ? { oauth: e.code, message: e.message } : { message: (e as Error).message };

const asMeta = { issuer: `${base}/as`, authorization_endpoint: `${base}/as/authorize`, token_endpoint: `${base}/as/token`, registration_endpoint: `${base}/as/register`, response_types_supported: ["code"], code_challenge_methods_supported: ["S256"] };

// 1. protected resource metadata with a path, AS with a path.
replies = {
  "GET /.well-known/oauth-protected-resource/mcp": { status: 200, body: { resource: `${base}/mcp`, authorization_servers: [`${base}/as`] } },
  "GET /.well-known/oauth-authorization-server/as": { status: 200, body: asMeta },
};
const d1 = await discoverOAuthServerInfo(`${base}/mcp`);
out("discover", "prm+as", d1);
flush("prm+as");
out("resource", "prm", await selectResourceURL(`${base}/mcp`, {} as never, d1.resourceMetadata));
out("resource", "none", await selectResourceURL(`${base}/mcp`, {} as never, undefined));
try { out("resource", "mismatch", await selectResourceURL(`${base}/mcp`, {} as never, { resource: `${base}/other` } as never)); } catch (e) { out("resource", "mismatch", err(e)); }
out("resource", "prefix", await selectResourceURL(`${base}/mcp/sub?q=1#f`, {} as never, { resource: `${base}/mcp` } as never));

// 2. no protected resource metadata: AS at the server origin, openid fallback.
replies = { "GET /.well-known/oauth-authorization-server": { status: 200, body: { ...asMeta, issuer: base } } };
const d2 = await discoverOAuthServerInfo(`${base}/mcp`);
out("discover", "no prm, root as", d2);
flush("no prm, root as");

// 3. nothing at all.
replies = {};
try { out("discover", "nothing", await discoverOAuthServerInfo(`${base}/mcp`)); } catch (e) { out("discover", "nothing", err(e)); }
flush("nothing");

// 4. refresh: client_secret_post default, basic when advertised, none without secret.
const tok = { access_token: "at2", token_type: "Bearer", expires_in: 60, refresh_token: "rt2" };
replies = { "POST /as/token": { status: 200, body: tok } };
out("refresh", "ok public", await refreshAuthorization(`${base}/as`, { metadata: asMeta as never, clientInformation: { client_id: "cid" }, refreshToken: "rt1", resource: new URL(`${base}/mcp`) }));
flush("refresh public");
out("refresh", "ok secret", await refreshAuthorization(`${base}/as`, { metadata: asMeta as never, clientInformation: { client_id: "cid", client_secret: "sec" }, refreshToken: "rt1" }));
flush("refresh secret");
out("refresh", "ok basic", await refreshAuthorization(`${base}/as`, { metadata: { ...asMeta, token_endpoint_auth_methods_supported: ["client_secret_basic"] } as never, clientInformation: { client_id: "cid", client_secret: "sec" }, refreshToken: "rt1" }));
flush("refresh basic");
replies = { "POST /token": { status: 200, body: { access_token: "at3", token_type: "Bearer" } } };
out("refresh", "no metadata keeps refresh token", await refreshAuthorization(`${base}/as`, { clientInformation: { client_id: "cid" }, refreshToken: "rt1" }));
flush("refresh no metadata");
for (const [name, status, body] of [["invalid_grant", 400, { error: "invalid_grant", error_description: "gone" }], ["invalid_client", 401, { error: "invalid_client" }], ["unauthorized_client", 400, { error: "unauthorized_client" }], ["server_error", 500, { error: "server_error" }], ["html 502", 502, "<html>bad</html>"], ["bad tokens", 200, { token_type: "Bearer" }]] as const) {
  replies = { "POST /as/token": { status, body } };
  try { out("refresh", name, await refreshAuthorization(`${base}/as`, { metadata: asMeta as never, clientInformation: { client_id: "cid" }, refreshToken: "rt1" })); } catch (e) { out("refresh", name, err(e)); }
}
flush("refresh errors");

// 5. authorization code exchange, registration, start.
replies = { "POST /as/token": { status: 200, body: tok }, "POST /as/register": { status: 201, body: { client_id: "new-cid", redirect_uris: ["http://127.0.0.1:1/cb"] } } };
out("exchange", "ok", await exchangeAuthorization(`${base}/as`, { metadata: asMeta as never, clientInformation: { client_id: "cid" }, authorizationCode: "code1", codeVerifier: "ver1", redirectUri: "http://127.0.0.1:1/cb", resource: new URL(`${base}/mcp`) }));
flush("exchange");
out("register", "ok", await registerClient(`${base}/as`, { metadata: asMeta as never, clientMetadata: { client_name: "polybius", redirect_uris: ["http://127.0.0.1:1/cb"], grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" } as never }));
flush("register");
const started = await startAuthorization(`${base}/as`, { metadata: asMeta as never, clientInformation: { client_id: "cid" }, redirectUrl: "http://127.0.0.1:1/cb", scope: "a b", state: "st1", resource: new URL(`${base}/mcp`) });
const u = new URL(started.authorizationUrl);
out("start", "params", [u.origin + u.pathname, [...u.searchParams.keys()], u.searchParams.get("code_challenge_method"), u.searchParams.get("state"), u.searchParams.get("scope"), u.searchParams.get("resource"), u.searchParams.get("redirect_uri"), started.codeVerifier.length, u.searchParams.get("code_challenge")!.length]);
server.stop(true);

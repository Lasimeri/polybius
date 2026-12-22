// What the original's oauth-credentials.ts and oauth-shared.ts answer.
// Run: ./x js lanes/t22/credentials_probe.ts
import {
  deriveCredentialPair,
  resolveCredentialGeneration,
  isCanonicalCredentials,
  isCanonicalTokenNearExpiry,
  publishCanonicalCredentials,
  loadCanonicalCredentials,
  invalidateCanonicalCredentials,
  loadCredentialPair,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/oauth-credentials.ts";
import {
  resolveAuthorizationLeasePath,
  sanitizeKeyPrefix,
  publishPendingAuthorization,
  loadPendingAuthorization,
  deletePendingAuthorizationIfOwned,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/oauth-lease.ts";
import { saveDiscoveryRecord, loadDiscoveryRecord } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/oauth-shared.ts";

const out = (k: string, n: string, v: unknown) => console.log(`${k}\t${n}\t${JSON.stringify(v ?? null)}`);
const client = { client_id: "cid", redirect_uris: ["http://127.0.0.1/cb"] };
const client2 = { client_id: "cid2" };
const tokens = { access_token: "at1", token_type: "Bearer", refresh_token: "rt1", expires_in: 3600 };
const tokens2 = { access_token: "at2", token_type: "Bearer" };
const v2 = (extra: Record<string, unknown> = {}) => JSON.stringify({ client_information: client, generation: "g1", obtained_at: 1000, expires_at: 3601000, published_by: "p", tokens, version: 2, ...extra });
const v1 = JSON.stringify({ client_information: client, published_by: "p", tokens, version: 1 });
const rows: [string, { canonicalRaw?: string; legacyClientRaw?: string; legacyTokensRaw?: string }][] = [
  ["nothing", {}],
  ["legacy only both", { legacyClientRaw: JSON.stringify(client), legacyTokensRaw: JSON.stringify(tokens) }],
  ["legacy client only", { legacyClientRaw: JSON.stringify(client) }],
  ["legacy tokens only", { legacyTokensRaw: JSON.stringify(tokens) }],
  ["bad json", { canonicalRaw: "{", legacyClientRaw: "{x" }],
  ["v2 mirrors equal", { canonicalRaw: v2(), legacyClientRaw: JSON.stringify(client), legacyTokensRaw: JSON.stringify(tokens) }],
  ["v2 mirrors equal reordered", { canonicalRaw: v2(), legacyClientRaw: JSON.stringify({ redirect_uris: ["http://127.0.0.1/cb"], client_id: "cid" }), legacyTokensRaw: JSON.stringify({ token_type: "Bearer", access_token: "at1", expires_in: 3600, refresh_token: "rt1" }) }],
  ["v2 no legacy tokens", { canonicalRaw: v2(), legacyClientRaw: JSON.stringify(client) }],
  ["v2 tokens equal no client", { canonicalRaw: v2(), legacyTokensRaw: JSON.stringify(tokens) }],
  ["v2 tokens differ same client", { canonicalRaw: v2(), legacyClientRaw: JSON.stringify(client), legacyTokensRaw: JSON.stringify(tokens2) }],
  ["v2 both differ", { canonicalRaw: v2(), legacyClientRaw: JSON.stringify(client2), legacyTokensRaw: JSON.stringify(tokens2) }],
  ["v1 alone", { canonicalRaw: v1 }],
  ["v1 legacy tokens", { canonicalRaw: v1, legacyTokensRaw: JSON.stringify(tokens2) }],
  ["v1 legacy tokens other client", { canonicalRaw: v1, legacyClientRaw: JSON.stringify(client2), legacyTokensRaw: JSON.stringify(tokens2) }],
  ["v2 no generation", { canonicalRaw: v2({ generation: undefined, issuer: "https://127.0.0.1/" }), legacyClientRaw: JSON.stringify(client), legacyTokensRaw: JSON.stringify(tokens) }],
  ["v3 unknown", { canonicalRaw: v2({ version: 3 }) }],
  ["v2 empty publisher", { canonicalRaw: v2({ published_by: "" }), legacyClientRaw: JSON.stringify(client) }],
];
for (const [n, input] of rows) out("derive", n, deriveCredentialPair(input));
out("generation", "legacy hash", resolveCredentialGeneration({} as never, "abc"));
out("generation", "empty string", resolveCredentialGeneration({ generation: "" } as never, "{}"));
for (const v of [null, [], { version: 2 }, { version: 2, published_by: "p", client_information: { client_id: 1 }, tokens }, JSON.parse(v2())]) out("isCanonical", JSON.stringify(v), isCanonicalCredentials(v));
out("nearExpiry", "none", isCanonicalTokenNearExpiry({}, 0));
out("nearExpiry", "before skew", isCanonicalTokenNearExpiry({ expiresAt: 100_000 }, 69_999));
out("nearExpiry", "at skew", isCanonicalTokenNearExpiry({ expiresAt: 100_000 }, 70_000));

// A store of my own, in memory.
const data = new Map<string, string>();
const store = {
  filePath: "mem",
  async load(k: string) { return data.get(k) ?? null; },
  async loadMany(ks: readonly string[]) { return Object.fromEntries(ks.map((k) => [k, data.get(k) ?? null])); },
  async saveMany(e: Record<string, string>) { for (const [k, v] of Object.entries(e)) data.set(k, v); },
  async save(k: string, v: string) { data.set(k, v); },
  async deleteIfValue(k: string, ev: string) { if (data.get(k) !== ev) return false; data.delete(k); return true; },
  async deleteManyIfValue(g: string, ev: string, ks: readonly string[]) { if (data.get(g) !== ev) return false; for (const k of ks) data.delete(k); return true; },
} as never;
const pub = await publishCanonicalCredentials(store, "mcp:s", { clientInformation: client, publishedBy: "tx", tokens: { ...tokens, expires_in: 1.5 }, obtainedAt: 5000, issuer: "https://127.0.0.1" });
const gen = pub.generation;
const mask = (s: string) => s.split(gen).join("GEN");
out("publish", "keys", [...data.keys()]);
out("publish", "raw", mask(pub.raw));
out("publish", "legacy", [pub.legacyClientRaw, pub.legacyTokensRaw]);
out("publish", "gen length", gen.length);
const snap = await loadCanonicalCredentials(store, "mcp:s");
out("load", "canonical", snap ? { ...snap, generation: mask(snap.generation), raw: mask(snap.raw) } : null);
const pair = await loadCredentialPair(store, "mcp:s");
out("load", "pair source", pair?.source);
out("invalidate", "wrong raw", await invalidateCanonicalCredentials(store, "mcp:s", "x", "tokens"));
out("invalidate", "tokens", await invalidateCanonicalCredentials(store, "mcp:s", pub.raw, "tokens"));
out("invalidate", "keys left", [...data.keys()]);
const pub2 = await publishCanonicalCredentials(store, "mcp:s", { clientInformation: client2, publishedBy: "tx2", tokens: tokens2, obtainedAt: 7000 });
out("publish", "no expires raw", pub2.raw.split(pub2.generation).join("GEN"));
out("invalidate", "all", await invalidateCanonicalCredentials(store, "mcp:s", pub2.raw, "all"));
out("invalidate", "all keys left", [...data.keys()]);

const state = { authorizationServerUrl: "https://127.0.0.1/as/", authorizationServerMetadata: { issuer: "https://127.0.0.1/as/" } };
await saveDiscoveryRecord(store, "mcp:d", state as never, 1000);
out("discovery", "keys", [...data.entries()].filter(([k]) => k.startsWith("mcp:d")));
out("discovery", "fresh", await loadDiscoveryRecord(store, "mcp:d", { now: 2000 }));
out("discovery", "expired", await loadDiscoveryRecord(store, "mcp:d", { now: 1000 + 86_400_000 }));
out("discovery", "just before", await loadDiscoveryRecord(store, "mcp:d", { now: 1000 + 86_399_999 }));
out("discovery", "issuer match no slash", await loadDiscoveryRecord(store, "mcp:d", { now: 2000, expectedIssuer: "https://127.0.0.1/as" }));
out("discovery", "issuer mismatch", await loadDiscoveryRecord(store, "mcp:d", { now: 2000, expectedIssuer: "https://127.0.0.1/other" }));
out("discovery", "ttl", await loadDiscoveryRecord(store, "mcp:d", { now: 2000, ttlMs: 1000 }));
data.set("mcp:e:discovery_state", JSON.stringify({ authorizationServerUrl: "https://127.0.0.1/x" }));
out("discovery", "no timestamp", await loadDiscoveryRecord(store, "mcp:e", { now: 2000 }));
data.set("mcp:e:discovery_state_fetched_at", " 1500 ");
out("discovery", "spaced timestamp", await loadDiscoveryRecord(store, "mcp:e", { now: 2000, expectedIssuer: "https://127.0.0.1/x/" }));
data.set("mcp:e:discovery_state_fetched_at", "");
out("discovery", "empty timestamp", await loadDiscoveryRecord(store, "mcp:e", { now: 2000 }));
data.set("mcp:e:discovery_state", JSON.stringify({ authorizationServerUrl: 5 }));
out("discovery", "bad url type", await loadDiscoveryRecord(store, "mcp:e", { now: 2000 }));

out("lease", "path", resolveAuthorizationLeasePath("/a/b/credentials.json", "mcp:oauth:ab_c"));
out("lease", "sanitize", sanitizeKeyPrefix("mcp:o.\u00e9-x"));
await publishPendingAuthorization(store, "mcp:p", { attemptId: "a1", authorizationUrl: "http://127.0.0.1/authorize?x=1", expiresAt: 5000, state: "st" });
out("lease", "stored", data.get("mcp:p:pending_authorization"));
out("lease", "load fresh", await loadPendingAuthorization(store, "mcp:p", 4999));
out("lease", "load expired", await loadPendingAuthorization(store, "mcp:p", 5000));
out("lease", "delete other", await deletePendingAuthorizationIfOwned(store, "mcp:p", "b2"));
out("lease", "delete mine", await deletePendingAuthorizationIfOwned(store, "mcp:p", "a1"));
data.set("mcp:p:pending_authorization", "{bad");
out("lease", "delete unparsable", await deletePendingAuthorizationIfOwned(store, "mcp:p", "zz"));

// What the original's oauth.ts derives: credential key prefixes.
// Run: ./x js lanes/t22/oauth_probe.ts
import { createCredentialKeyPrefix } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/oauth.ts";

const rows: [string, string, string, Record<string, string>][] = [
  ["bare", "srv", "http://127.0.0.1:1/mcp", {}],
  ["full", "srv", "http://127.0.0.1:1/mcp", { clientId: "cid", scope: "a b", redirectPath: "/cb" }],
  ["scope only", "other", "http://127.0.0.1:2/", { scope: "x" }],
];
for (const [name, server, url, config] of rows) {
  console.log(`prefix\t${name}\t${JSON.stringify(createCredentialKeyPrefix(server, url, { type: "authorization_code", ...config } as never))}`);
}

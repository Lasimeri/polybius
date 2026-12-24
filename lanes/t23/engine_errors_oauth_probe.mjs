// Lane t23 run 29, step B2d: what parseErrorResponse of the MCP client makes of the body of a refused
// token request (the port: crates/zc-adapters/src/mcp/oauth_refresh.rs, token_request).
// The package is the one the original's mcp adapter imports (packages/adapters/package.json line 107).
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/engine_errors_oauth_probe.mjs
// The wording is that of the node that runs it; every row names it, the package and its version. No
// network, no file but the record.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const PACKAGE = "/path/to/polybius-dev/ref/ZCodium-build/node_modules/@modelcontextprotocol/client";
const OUT = fileURLToPath(new URL("./engine_errors_oauth_probe.out", import.meta.url));
if (fs.existsSync(OUT)) throw new Error("the record exists: it is recorded once");
const node = process.version;
if (process.versions.bun) throw new Error("this probe asks node");
const own = JSON.parse(fs.readFileSync(`${PACKAGE}/package.json`, "utf8"));
const { parseErrorResponse } = await import(`${PACKAGE}/dist/index.mjs`);

const c = String.fromCharCode;
const MARK = c(0xfeff);
const E = c(0xe9);
const HAN = c(0x4e2d, 0x6587);

const inputs = [
  // Bodies that do not parse.
  [502, "<html>bad</html>"], [502, "<html>\n<head><title>502 Bad Gateway</title></head>\n</html>\n"], [500, ""], [500, "  \n"], [503, "upstream not ready"],
  [400, '{"error":"invalid_grant"'], [400, '{"error":"inv'], [400, '{"error":"invalid_grant"} x'], [400, "error=invalid_grant"], [500, `${E}rror`], [500, `{"error":"${HAN}",}`],
  // A mark at the start: Response.text() takes it away.
  [400, `${MARK}{"error":"invalid_grant"}`], [500, `${MARK}<html>`],
  // Bodies that parse and are no OAuth error (the schema of the client words these).
  [500, "null"], [500, "7"], [500, '"text"'], [500, "[1]"], [500, "{}"], [500, '{"error":5}'], [500, '{"error":{"message":"m"}}'], [400, '{"error":"invalid_grant","error_description":7}'],
  // Bodies that are one.
  [400, '{"error":"made_up","error_description":"d"}'], [400, '{"error":"invalid_grant","error_description":""}'],
];

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const rows = [];
for (const [status, input] of inputs) {
  const error = await parseErrorResponse(new Response(input, { status }));
  rows.push({ kind: "oauth", status, input, name: error.name, code: error.code, message: error.message, package: own.name, version: own.version, node });
}
fs.writeFileSync(OUT, rows.map((row) => `${ascii(row)}\n`).join(""));
console.log(`${rows.length} rows under node ${node}, ${own.name} ${own.version}`);

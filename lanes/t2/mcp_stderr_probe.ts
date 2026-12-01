// Lane t2, brief 13: pins sanitizeMcpStdioStderr (private in adapters/src/mcp/index.ts) by
// running the original's own source text: the function is cut out of the reference file and
// imported as a module. Run: ./x js lanes/t2/mcp_stderr_probe.ts
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";

const source = readFileSync(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/index.ts",
  "utf8",
);
const start = source.indexOf("function sanitizeMcpStdioStderr(");
const end = source.indexOf("\nfunction getStdioTransportPid(");
if (start < 0 || end < 0) throw new Error("function not found");
const dir = `${import.meta.dir}/scratch/stderr-probe`;
mkdirSync(dir, { recursive: true });
writeFileSync(
  `${dir}/sanitize.ts`,
  `import { stripVTControlCharacters } from "node:util";\nexport ${source.slice(start, end)}\n`,
);
const { sanitizeMcpStdioStderr } = await import(`${dir}/sanitize.ts`);
const esc = String.fromCharCode(27);
const cases = [
  `${esc}[31mred${esc}[0m`,
  "Authorization: Bearer abc.def",
  "GET /x?api_key=s3cret&b=1",
  '{"MY_TOKEN": "a b"}',
  "password=hunter2 next",
  "https://user:pw@host/x",
  "plain text",
  "token='q w' then",
  "x-access-key: abc;def",
];
for (const input of cases) {
  console.log(`S\t${JSON.stringify(input)}\t${JSON.stringify(sanitizeMcpStdioStderr(input))}`);
}

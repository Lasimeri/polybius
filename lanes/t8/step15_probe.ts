// Lane t8, fourth brief addendum: subagent/mcp-config.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const M = await import(`${R}/core/src/subagent/mcp-config.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
out("extract", M.extractRequiredMcpServerNames(["mcp__*", " mcp ", "mcp__a__b", "mcp__a__c", "mcp__", "mcp____x", "mcp__B", "Read", "mcp_x", " mcp__plugin:x:y__z "]));
out("extract_empty", M.extractRequiredMcpServerNames([]));

const st = (status: string) => ({ status, transport: "stdio", toolCount: 1, updatedAt: "t" });
const statuses = { "plugin:android-emulator:android-emulator": st("connected"), Github: st("connected"), down: st("failed") };
out("required", ["*", "github", "GIT", "android-emulator", "plugin_android-emulator", "down", "missing", "", " github "].map((n) => M.matchesRequiredMcpServer(n, statuses)));
out("required_none", [M.matchesRequiredMcpServer("*", { down: st("failed") }), M.matchesRequiredMcpServer("*", {})]);

const configured = { a: { type: "stdio", command: "x" }, h: { type: "http", url: "u" }, bad: { type: "stdio" }, s: { type: "sse", url: 3 } };
out("scoped", [M.matchesScopedMcpServer("*", configured), M.matchesScopedMcpServer("*", {}), M.matchesScopedMcpServer("A", configured), M.matchesScopedMcpServer("zz", configured)]);
out("parse_undef", M.parseAgentMcpServers(undefined, configured));
out("parse", M.parseAgentMcpServers([" a ", "", "  ", "bad", "nope", 5, null, ["a"], { " r ": { type: "http", url: "v" }, "  ": { type: "stdio", command: "c" }, x: { type: "ws" }, y: [], h: { type: "sse", url: "w" } }, "h"], configured));

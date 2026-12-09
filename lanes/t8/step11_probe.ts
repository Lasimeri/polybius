// Lane t8, fourth brief step 1: tool/search/search.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const S = await import(`${R}/core/src/tool/search/search.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const catalog = [
  { name: "Read", description: "Read a file", deferred: false },
  { name: "TodoWrite", aliases: ["Todo"], description: "Write the todo list for tasks", searchHint: "plan tasks", deferred: true },
  { name: "NotebookEdit", description: "Edit a jupyter notebook cell", deferred: true },
  { name: "mcp__slack__send_message", mcp: { serverName: "slack", toolName: "send_message" }, description: "Send a Slack message", deferred: true },
  { name: "mcp__slack__read.channel", mcp: { serverName: "slack", toolName: "read.channel" }, description: "Read a channel", deferred: true },
  { name: "mcp__git_hub__create_issue", description: "Create an issue (c++)", deferred: true },
  { name: "WebFetch", description: "Fetch a URL; c++ pages too", searchHint: "http web", deferred: true },
  { name: "Grep", description: "Search file contents", deferred: false },
];
const queries = [
  "select:Read,TodoWrite", "select:Todo, NotebookEdit ,Missing", "SELECT:send_message", "select:read.channel,Read,Read",
  "todowrite", "read", "mcp__slack", "mcp__", "mcp__nothing",
  "notebook jupyter", "+slack send", "+slack", "+zzz send", "tasks", "message", "slack", "c++", "issue", "web fetch",
  "edit", "", "   ", "+", "send.message", "channel",
];
for (const q of queries) out(`q:${q}`, S.searchTools(q, catalog));
out("max2", S.searchTools("slack", catalog, 1));
out("max_mcp", S.searchTools("mcp__slack", catalog, 1));

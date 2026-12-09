// Probe (lane t10): repl/browser-turn-state.ts, the original module imported as is (module
// state only: no file write, no network).
import {
  clearBrowserTurnState,
  consumeBrowserTurnState,
  recordBrowserTurnPageActivity,
  recordBrowserTurnToolResult,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/repl/browser-turn-state.ts";

const c = { "zcode/browserTurnScreenshot": { browserId: "b1", browserGeneration: 3 } };
const cases: [string, string, unknown][] = [
  ["js", "_meta", c],
  ["mcp__node_repl__js", "responseMeta", c],
  ["shell", "_meta", c],
  ["js", "_meta", { "zcode/browserTurnScreenshot": { browserId: "b1", browserGeneration: 3.5 } }],
  ["js", "_meta", { "zcode/browserTurnScreenshot": { browserId: 7, browserGeneration: 3 } }],
  ["js", "_meta", { "zcode/browserTurnScreenshot": [1] }],
  ["js", "_meta", []],
];
cases.forEach(([tool, key, meta], i) => {
  recordBrowserTurnToolResult({ output: { [key]: meta }, sessionId: "s", toolName: tool, turnId: `t${i}` });
  console.log(i, JSON.stringify(consumeBrowserTurnState("s", `t${i}`) ?? null));
});
recordBrowserTurnToolResult({ output: { _meta: [], responseMeta: c }, sessionId: "s", toolName: "js", turnId: "a" });
console.log("arrayMetaFallsBack", JSON.stringify(consumeBrowserTurnState("s", "a") ?? null));
recordBrowserTurnPageActivity({ meta: { browserId: "p", browserGeneration: 9, tabId: "x" } as never, sessionId: "s", turnId: "p" });
recordBrowserTurnPageActivity({ meta: { browserId: "q", browserGeneration: 9 } as never, sessionId: "s", turnId: "q" });
console.log("page", JSON.stringify(consumeBrowserTurnState("s", "p") ?? null), JSON.stringify(consumeBrowserTurnState("s", "q") ?? null));
console.log("consumeTwice", JSON.stringify(consumeBrowserTurnState("s", "p") ?? null));
recordBrowserTurnPageActivity({ meta: { browserId: "r", browserGeneration: 1, tabId: "x" } as never, sessionId: "s", turnId: "r" });
clearBrowserTurnState("s", "r");
console.log("cleared", JSON.stringify(consumeBrowserTurnState("s", "r") ?? null));

// Lane t23 run 5: the hook trust diagnostic at the end of the ORIGINAL's cli/src/prompt-command.ts
// (`runPrompt`), with a fixed application and a fixed inspection (its own dependency seams, as in
// cli/tests/cli.unit.test.ts). One JSON object per line:
//   { case, events, status, format, exit, stdout, stderr, inspected }
// Run: ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/prompt_hooks_probe.ts
//   (writes lanes/t23/prompt_hooks_probe.out)
import { mkdirSync, writeFileSync } from "node:fs";
const { runPrompt } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/prompt-command.ts"
);
const cwd = "/path/to/polybius-dev/target/t23/probe-scratch/prompt-hooks";
mkdirSync(cwd, { recursive: true });
const blocked = (errorCode: unknown, sourceKind: unknown = "project", type = "hook_run_blocked") => ({ type, payload: { errorCode, descriptor: { sourceKind } } });
const item = (index: number, extra = {}) => ({
  reviewItemId: `item-${index}`, event: "SessionStart", matcher: null, displayCommand: `./start-${index}.sh`, sourcePath: "a/config.json",
  configuredEnabled: true, hookDeclarationDigest: String(index).repeat(64), trustState: "pending_trust", ...extra,
});
const status = { workspacePath: "/workspace", workspaceIdentity: "/work \"space\"", bundleDigest: "b".repeat(64), reasonCode: "workspace_hooks_pending_trust", items: [item(1), item(2, { trustState: "trusted_persistent" }), item(3, { configuredEnabled: false }), item(4)] };
const none = { ...status, bundleDigest: null, items: [] };
const pending = "workspace_hooks_pending_trust";
const cases: [string, unknown[], unknown, "text" | "json" | "stream-json"][] = [
  ["pending", [blocked(pending)], status, "text"],
  ["pending", [blocked(pending)], status, "json"],
  ["pending", [blocked(pending)], status, "stream-json"],
  ["feature disabled", [blocked("workspace_hooks_feature_disabled")], none, "text"],
  ["feature disabled", [blocked("workspace_hooks_feature_disabled")], none, "json"],
  ["host", [blocked("workspace_hooks_require_trust_capable_host")], none, "text"],
  ["first reason wins", [blocked("other"), blocked("workspace_hooks_feature_disabled"), blocked(pending)], none, "text"],
  ["other reason", [blocked("workspace_hooks_trust_store_corrupt")], status, "text"],
  ["user hook", [blocked(pending, "user")], status, "text"],
  ["completed", [blocked(pending, "project", "hook_run_completed")], status, "text"],
  ["no events", [], status, "text"],
];
const LOG: string[] = [];
for (const [name, events, answer, format] of cases) {
  let [stdout, stderr] = ["", ""];
  let inspected: unknown = null;
  const write = (sink: (text: string) => void) => ({ write: (text: string) => { sink(text); return true; } });
  const exit = await runPrompt(
    { argv: [], stdout: write((text) => { stdout += text; }), stderr: write((text) => { stderr += text; }) } as never,
    "hello", [], { json: false, verbose: false, outputFormat: format } as never,
    {
      cwd: () => cwd, env: {}, loadDotenv: () => ({}), userConfigPath: "/u/config.json",
      createZCodeApp: async () => ({
        sessionId: "session-test", traceId: "trace-test", runtime: {}, close: async () => {},
        submitPrompt: async () => ({ events, projection: { status: "idle", turnCount: 1, totalTokenCount: 5 }, response: "ok", traceId: "trace-test", turnId: "turn-test" }),
      }),
      mapSessionEvent: () => undefined,
      startProcessProviderRegistryRuntime: async () => ({ runtime: { registryService: {} }, dispose: () => {} }),
      createProviderEndpointRoutingPort: () => undefined,
      inspectWorkspaceHookTrust: async (input: { workspacePath: string }) => { inspected = { ...input, workspacePath: input.workspacePath === cwd ? "CWD" : input.workspacePath }; return answer; },
    } as never,
    "0.0.0",
  );
  LOG.push(JSON.stringify({ case: name, events, status: answer, format, exit, stdout, stderr, inspected }));
}
writeFileSync(`${process.cwd()}/lanes/t23/prompt_hooks_probe.out`, LOG.join("\n") + "\n");
console.log(`${cases.length} cases`);
process.exit(0);

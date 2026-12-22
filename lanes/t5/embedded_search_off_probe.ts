// Lane t5 run 23, R-T18-7: the original's tool surface with its embedded-search branch off.
// Builds the original's runtime with its own test fixture (createTestAgentRuntime, as
// lanes/t5/runtime_tests_probe.ts), prints the registered tools (sorted) and the agent listing.
// Then resolves the capability with `embeddedSearchBranchEnabled: false` (the input the original's
// resolveEmbeddedSearchBranchCapability takes directly), runs the original's built-in tool
// registration with the option set of refreshBranchAwareBuiltInTools and that decision, and
// prints the same two values. No network.
// Run: HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/embedded_search_off_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t5/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { resolveEmbeddedSearchBranchCapability } = await import(`${B}/core/src/embedded-search/capability.ts`);
const { registerBuiltInTools } = await import(`${B}/core/src/runtime/deps.ts`);
const { resolveBuiltInToolAllowlist, resolveRuntimeDynamicWorkflowToolsIncluded } = await import(
  `${B}/core/src/runtime/helpers/tool-allowlist.ts`
);
const { collectAgentListingAttachment } = await import(`${B}/core/src/subagent/listing.ts`);
const { resolveRuntimeEmbeddedSearchEnabled } = await import(
  `${B}/core/src/runtime/methods/embedded-search-branch.ts`
);

const SESSION = "00000000-0000-4000-8000-000000000001";
const runtime = createTestAgentRuntime(createSessionId(SESSION), { workingDirectory: "/work/probe" }, {
  eventStore: createTestSessionEventStore(),
}) as Record<string, any>;

const print = (label: string, enabled: boolean) => {
  const names = (runtime.registry.list() as string[]).slice().sort();
  const listing = collectAgentListingAttachment({
    definitions: runtime.getAgentDefinitions(),
    entries: [],
    tools: names.map((name) => ({ name })),
    embeddedSearchEnabled: enabled,
  });
  console.log(`SWITCH ${label} enabled ${enabled}`);
  console.log(`NAMES ${names.join(",")}`);
  console.log(`LISTING ${JSON.stringify(listing?.content ?? "")}`);
};

print("undefined", resolveRuntimeEmbeddedSearchEnabled(runtime));

const decision = resolveEmbeddedSearchBranchCapability({
  bashAvailable: true,
  embeddedSearchBranchEnabled: false,
});
console.log(`DECISION ${JSON.stringify(decision)}`);
registerBuiltInTools(runtime.registry, {
  bashTimeoutPolicy: runtime.config.bashTimeoutPolicy,
  includeSkill: Boolean(runtime.skillPort),
  includeAgent: Boolean(runtime.subagentPort),
  embeddedSearchEnabled: decision.useEmbeddedSearchBranch,
  includeDynamicWorkflow: resolveRuntimeDynamicWorkflowToolsIncluded(runtime),
  allowedTools: resolveBuiltInToolAllowlist(runtime.config),
  disallowedTools: runtime.config.toolDisallowlist,
  silentDuplicateWarnings: true,
});
print("false", decision.useEmbeddedSearchBranch);

// Run 24, R-T5-REQ-23a: one Glob and one Grep call through the original's executor with the
// capability resolved to `useEmbeddedSearchBranch: false`. The original's executor takes no
// switch (call-runner.ts passes only `bashAvailable: deps.registry.has("Bash")`); the same
// decision `{ useEmbeddedSearchBranch: false }` is reached here by a registry without Bash
// (reason bash_unavailable instead of disabled_by_global_flag; only the boolean reaches the
// call's context). A second executor whose registry also holds Bash (decision true) runs the
// same two calls, so the probe shows whether the decision changes Glob's or Grep's result.
// The file system is the original's NodeFileSystemAdapter over a scratch project; a wrapper
// rewrites "/project" to the scratch root on the way in and back on the way out, and records
// every searchFiles/searchText result (the Rust test replays those results from a fake port).
{
  const fs = await import("node:fs");
  const ROOT = path.join(SCRATCH, "es_project");
  fs.mkdirSync(path.join(ROOT, "src"), { recursive: true });
  fs.writeFileSync(path.join(ROOT, "src/a.rs"), "fn alpha() {}\n// needle one\n");
  fs.writeFileSync(path.join(ROOT, "src/b.rs"), "fn beta() {}\n");
  fs.writeFileSync(path.join(ROOT, "notes.txt"), "a needle in notes\n");
  const { createNodeFileSystemAdapter } = await import(`${B}/adapters/src/fs/index.ts`);
  const { createToolExecutor } = await import(`${B}/core/src/tool/executor.ts`);
  const { createToolRegistry } = await import(`${B}/core/src/tool/registry.ts`);
  const { PermissionService, defaultPermissionConfig } = await import(
    `${B}/core/src/permission/service.ts`
  );
  const { globToolEntry } = await import(`${B}/core/src/tool/handlers/glob.ts`);
  const { grepToolEntry } = await import(`${B}/core/src/tool/handlers/grep.ts`);
  const { bashToolEntry } = await import(`${B}/core/src/tool/handlers/bash.ts`);
  const real = createNodeFileSystemAdapter();
  const rewrite = (value: unknown, from: string, to: string): unknown =>
    JSON.parse(JSON.stringify(value ?? null).split(from).join(to));
  const wrap = (label: string) => ({
    async searchFiles(request: unknown, options: unknown) {
      const result = await real.searchFiles(rewrite(request, "/project", ROOT), options);
      const out = rewrite(result, ROOT, "/project");
      console.log(`${label} SEARCH_FILES ${JSON.stringify(out)}`);
      return out;
    },
    async searchText(request: unknown, options: unknown) {
      const result = await real.searchText(rewrite(request, "/project", ROOT), options);
      const out = rewrite(result, ROOT, "/project");
      console.log(`${label} SEARCH_TEXT ${JSON.stringify(out)}`);
      return out;
    },
  });
  const run = async (label: string, withBash: boolean) => {
    const registry = createToolRegistry();
    registry.register(globToolEntry, { silentDuplicateWarning: true });
    registry.register(grepToolEntry, { silentDuplicateWarning: true });
    if (withBash) registry.register(bashToolEntry, { silentDuplicateWarning: true });
    console.log(
      `${label} DECISION ${JSON.stringify(resolveEmbeddedSearchBranchCapability({ bashAvailable: registry.has("Bash") }))}`,
    );
    const executor = createToolExecutor({
      emitEvent: async () => {},
      mode: "build",
      permissionBroker: { async requestPermission() { throw new Error("not used"); } },
      permissionService: new PermissionService(defaultPermissionConfig),
      registry,
      sessionId: createSessionId(SESSION),
      workingDirectory: "/project",
      workspaceRoot: "/project",
      fileSystemPort: wrap(label),
      traceContext: { traceId: "t", spanId: "p" },
    });
    for (const call of [
      { id: "g1", name: "Glob", input: { pattern: "**/*.rs" } },
      { id: "g2", name: "Grep", input: { pattern: "needle" } },
    ]) {
      const result = await executor.execute(call, { traceContext: { traceId: "t", spanId: "p" } });
      console.log(
        `${label} ${call.name} ${JSON.stringify({ success: result.success, output: result.output, modelContent: result.modelContent, error: result.error })}`,
      );
    }
  };
  await run("OFF", false);
  await run("ON", true);
}
process.exit(0);

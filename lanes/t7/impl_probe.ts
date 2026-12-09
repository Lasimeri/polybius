// What the original's createToolExecutor leaves in its deps (the defaults and fallbacks).
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/impl_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createToolExecutor } = await import(`${C}/core/src/tool/executor/impl.ts`);

const base = { registry: {}, permissionService: {}, emitEvent: async () => {}, sessionId: "s" };
const cases: [string, object][] = [
  ["bare", {}],
  ["cwd", { workingDirectory: "/w" }],
  ["cwd+root", { workingDirectory: "/w", workspaceRoot: "/r" }],
  ["getcwd", { workingDirectory: "/w", getWorkingDirectory: () => "/g" }],
  ["set", { defaultTimeoutMs: 5, runtimeScope: "subagent", mode: "plan", maxConcurrency: 3 }],
  ["getmode", { mode: "plan", getMode: () => "build" }],
];
for (const [label, options] of cases) {
  const deps = (createToolExecutor({ ...base, ...options }) as any).deps;
  const broker = await deps.permissionBroker.requestPermission?.({ requestId: "r" }).catch((e: Error) => `throws: ${e.message}`);
  console.log(`${label}\t${JSON.stringify({
    defaultTimeoutMs: deps.defaultTimeoutMs,
    cwd: deps.getWorkingDirectory(),
    root: deps.getWorkspaceRoot(),
    runtimeScope: deps.runtimeScope,
    mode: deps.getMode(),
    maxConcurrency: deps.maxConcurrency,
    readFileState: deps.readFileState.size,
    broker,
  })}`);
}

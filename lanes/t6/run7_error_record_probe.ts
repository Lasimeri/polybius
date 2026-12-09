// Run 7 probe of lane t6 (turn-errors: the context of a thrown value): prints what the
// original reads as `error.context` through createTurnFailureError's cause.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";

const te = await import(`${ROOT}/core/src/runtime/helpers/turn-errors.ts`);
const contracts = await import(`${ROOT}/contracts/src/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

const withContext = Object.assign(new Error("boom"), { context: { tool: "Bash", attempt: 2 } });
const without = new Error("plain");
const core = contracts.createCoreError(contracts.CoreErrorType.ToolExecutionFailed, "core failed", {
  context: { path: "a.txt" },
});
for (const [label, error] of [
  ["with", withContext],
  ["without", without],
  ["core", core],
] as const) {
  const result = te.createTurnFailureError(error, undefined, "Turn execution failed");
  out(`${label} cause.context`, (result.cause as { context?: unknown } | undefined)?.context ?? null);
  out(`${label} has context`, result.cause !== undefined && "context" in (result.cause as object));
}

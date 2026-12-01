// BRIEF-7: what the original's execution state is after the TUI's mode switch to plan
// (`applyRuntimeExecutionState` -> `resolveExecutionState`), the value a saved session's
// execution-state entry carries. Run: ./x js lanes/t3/session_mode_probe.ts
import { resolveExecutionState } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/execution-state.ts";

const cases: Array<[string, object, object]> = [
  ["build.to.plan", { mode: "plan" }, { mode: "build", planEnabled: false }],
  ["plan.to.build", { mode: "build" }, { mode: "build", planEnabled: true }],
  ["guarded.to.plan", { mode: "plan" }, { mode: "guarded", planEnabled: false }],
];
for (const [name, input, previous] of cases) {
  console.log(name, JSON.stringify(resolveExecutionState(input as never, previous as never)));
}

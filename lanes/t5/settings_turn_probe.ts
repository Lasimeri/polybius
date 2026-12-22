// Probe (lane t5, twentieth run): the pure functions of
// runtime/methods/dynamic-workflow-run-settings-turn.ts, run as they are.
import {
  buildSettingsMessageText,
  fromTo,
  runSettingsOfSnapshot,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-settings-turn.ts";

const cases: Array<[string, Parameters<typeof buildSettingsMessageText>[0]]> = [
  ["inplace_limit", { previous: "r1", runId: "r1", superseded: false, amend: { maxConcurrency: { from: 2, to: 5 } } }],
  ["inplace_nolimit", { name: "Build", previous: "r1", runId: "r1", superseded: false, amend: { maxConcurrency: { from: 2 } } }],
  ["revise_super", { name: "W", previous: "r1", runId: "r2", superseded: true, amend: { predecessorRunId: "r1", subagentModel: { to: "m-x" }, maxConcurrency: { to: 3 } } }],
  ["revise_takeover", { previous: "r1", runId: "r2", superseded: false, amend: { predecessorRunId: "r1", subagentModel: { from: "m-x" } } }],
];
for (const [label, input] of cases) console.log(label, JSON.stringify(buildSettingsMessageText(input)));
console.log("fromTo", JSON.stringify(fromTo(undefined, 4)), JSON.stringify(fromTo("a", undefined)));
console.log("snapshot", JSON.stringify(runSettingsOfSnapshot({ subagentModel: "m", maxConcurrency: 7 } as never)));

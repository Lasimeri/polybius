// What the original answers for background task output metadata and the Bash output limit.
// Run: ./x js lanes/coord/background_output_probe.ts
import { backgroundTaskOutputMetadata } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/executor/background-task-output.ts";
import { resolveBashMaxOutputLength } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/exec/bash-output-policy.ts";

const meta: [string, unknown, unknown][] = [
  ["nothing", undefined, undefined],
  ["empty", {}, {}],
  ["bash result", { result: { stdout: { text: "out", bytes: 3, truncated: false, artifactPath: "/a/out" }, stderr: { text: "", bytes: 0, artifactTruncated: true } }, stdoutTail: "ignored", stderrTail: "snap err" }, undefined],
  ["snapshot paths", { stdoutPersistedOutputPath: "/s/out", stderrPersistedOutputPath: "/s/err", stdoutBytes: 7, childSessionId: "c1", outputPath: "/s/all" }, { childSessionId: "c2", rawOutputPath: "/l/raw" }],
  ["launch only", {}, { stdoutPersistedOutputPath: "/l/out", outputFile: "/l/file", childSessionId: "c2" }],
  ["launch raw first", undefined, { rawOutputPath: "/l/raw", outputFile: "/l/file", persistedOutputPath: "/l/p" }],
  ["workflow", { output: { response: "done" }, result: [] }, undefined],
  ["wrong types", { result: "x", stdoutBytes: "7", childSessionId: 5, output: null }, { stderrPersistedOutputPath: 1 }],
  ["stderr only", { result: { stderr: { text: "boom", bytes: 4 } } }, undefined],
];
for (const [name, snapshot, launch] of meta) {
  console.log(`meta\t${name}\t${JSON.stringify(backgroundTaskOutputMetadata(snapshot as object, launch as Record<string, unknown>))}`);
}
const limits: [string | undefined, number | undefined][] = [
  [undefined, undefined], [undefined, 5000], [undefined, 999999], [undefined, -1], [undefined, NaN], [undefined, 0],
  ["", 5000], ["  ", undefined], ["20000", 5], ["200000", undefined], ["0", undefined], ["-3", undefined], ["abc", undefined], [" 12x", undefined], ["1e3", undefined],
];
for (const [configured, fallback] of limits) {
  const env = configured === undefined ? {} : { BASH_MAX_OUTPUT_LENGTH: configured };
  const value = fallback === undefined ? resolveBashMaxOutputLength(env) : resolveBashMaxOutputLength(env, fallback);
  console.log(`limit\t${JSON.stringify(configured)}\t${fallback}\t${value}`);
}

// Which display the original makes of a tool's result: the compiled `createToolResultDisplay`
// (core tool/executor/result-display.ts, called by call-runner.ts 599) on one output of each kind
// that the older loop of the chat screen can hold. Pure: it writes nothing but its record.
//
// Run:    HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/chat_tool_display_probe.mjs
//         (the kind of every case on the terminal, no record)
// Record: the same line with the argument `record`; writes chat_tool_display_probe.out.
//
// node 26.15.0; 24.14.0, which the original pins, is not measured. A row: `tool`, `output` as the
// handler returned it, `display` (null: none).
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const { createToolResultDisplay } = await import(
  new URL(
    "../../../ref/ZCodium-build/apps/zcode-cli/packages/core/dist/tool/executor/result-display.js",
    import.meta.url,
  )
);

const bash = { stdout: "head", stderr: "", interrupted: false, isImage: false, status: "completed" };
const CASES = {
  "bash-small": ["Bash", bash],
  "bash-truncated": [
    "Bash",
    { ...bash, stdoutTruncated: true, persistedOutputPath: "/SCRATCH/output.log" },
  ],
  "task-stop": [
    "TaskStop",
    { message: "Stopped", task_id: "task-1", task_type: "local_bash", command: "sleep 9" },
  ],
  "write-a-change": [
    "Write",
    {
      type: "update",
      filePath: "/SCRATCH/a.txt",
      structuredPatch: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ["-a", "+b"] }],
    },
  ],
};

const rows = Object.entries(CASES).map(([name, [tool, output]]) => ({
  type: "display",
  name,
  tool,
  output,
  display: createToolResultDisplay(tool, output) ?? null,
}));
if (process.argv[2] === "record") {
  const meta = { type: "meta", node: process.versions.node, notMeasured: "24.14.0" };
  writeFileSync(
    fileURLToPath(new URL("./chat_tool_display_probe.out", import.meta.url)),
    `${[meta, ...rows].map((row) => JSON.stringify(row)).join("\n")}\n`,
  );
  console.log(`rows ${rows.length}`);
} else {
  for (const row of rows) console.log(row.name, "kind", row.display?.kind ?? "none");
}

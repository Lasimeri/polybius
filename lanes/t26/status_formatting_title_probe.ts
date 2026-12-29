// Rows of packages/services/src/bots/statusFormatting.ts, lines 150 and 162: which of the title, the
// tool's name and the kind names a tool when some of them are EMPTY TEXTS. Values in memory alone; no
// program is started, no home is read.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/status_formatting_title_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/status_formatting_title_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const status = await import(`${PACKAGES}/services/src/bots/statusFormatting.ts`);

type Row = Record<string, unknown>;
const rows: Row[] = [];

for (const names of [
  { title: "", toolName: "N", kind: "K" },
  { title: "", toolName: "N" },
  { title: "", kind: "K" },
  { title: "", kind: "" },
  { title: " ", toolName: "N" },
  { toolName: "", kind: "K" },
  { toolName: "", kind: "" },
  { kind: "" },
]) {
  for (const input of [null, { command: "ls" }]) {
    const snapshot = {
      messages: [{ role: "assistant", content: "", timestamp: 1, tools: [{ ...names, input }] }],
    };
    rows.push({ kind: "progress", snapshot, value: status.readLatestTaskProgress(snapshot) });
  }
}
for (const names of [{ title: "", kind: "Read" }, { title: "", kind: "" }, { title: "" }, { kind: "" }]) {
  for (const input of [null, { command: "ls" }]) {
    const event = {
      type: "tool_call_update", taskId: "t1", traceId: "tr", toolId: "id", status: "completed",
      raw: null, input, ...names,
    };
    rows.push({ kind: "event", event, value: status.formatStatusStreamToolProgress(event) });
  }
}

const record = new URL("./status_formatting_title_probe.out", import.meta.url).pathname;
const mode = process.argv.at(-1);
if (mode === "small") {
  for (const row of [rows[0], rows.at(-1)]) console.log(JSON.stringify(row));
} else if (mode === "record" && !existsSync(record)) {
  writeFileSync(record, rows.map((row) => `${JSON.stringify(row)}\n`).join(""));
  console.log(`${rows.length} rows written`);
} else {
  console.log("nothing written: the mode is small or record, and a record is written once");
}

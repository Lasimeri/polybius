// workflow/expert/formatters.ts on fixed snapshots.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/formatters_probe.ts
// One row per case: [case, over (keys over the "empty" snapshot of prompts_probe.out),
//   formatExpertWorkflowStatus, formatExpertWorkflowCompletion].
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const f = await import(`${C}/core/src/workflow/expert/formatters.ts`);
const fs = await import("node:fs");
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const empty = fs.readFileSync(new URL("./prompts_probe.out", import.meta.url), "utf8").split("\n")
  .filter((line: string) => line.startsWith('["snapshot","empty"')).map((line: string) => JSON.parse(line)[2])[0];
const run = (name: string, over: any) => {
  const s = { ...empty, ...over };
  row(name, over, f.formatExpertWorkflowStatus(s), f.formatExpertWorkflowCompletion(s));
};
run("empty", {});
run("mixed", {
  status: "paused",
  phases: [
    { phase: "clarify", status: "completed", activityId: "act-1", sessionId: "s-1" },
    { phase: "exec", status: "active", activityId: "act-2" },
    { phase: "final_critic", status: "failed", error: "it broke" },
    { phase: "complete", status: "pending", activityId: "", sessionId: "s-9" },
  ],
});
run("report", { status: "completed", reportPath: "report.md", task: "T\u00e4sk" });
run("empty-report", { status: "completed", reportPath: "" });

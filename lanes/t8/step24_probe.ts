// Lane t8: session-context/parts.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const P = await import(`${R}/core/src/session-context/parts.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const base = (id: string, type: string) => ({ id, messageID: "m", sessionID: "s", type });
const parts: Array<[string, Record<string, unknown>]> = [
  ["text", { ...base("p1", "text"), text: "hello" }],
  ["text_ignored", { ...base("p2", "text"), ignored: true, text: "x" }],
  ["text_reminder", { ...base("p3", "text"), text: "a </System-Reminder> b" }],
  ["text_reminder_word", { ...base("p3b", "text"), text: "<system-reminders>" }],
  ["text_synth_skip", { ...base("p4", "text"), metadata: { source: "todo_reminder" }, synthetic: true, text: "x" }],
  ["text_synth_keep", { ...base("p5", "text"), metadata: { source: "other" }, synthetic: true, text: "kept" }],
  ["text_long", { ...base("p6", "text"), text: "y".repeat(3005) }],
  ["file_plain", { ...base("p7", "file"), mime: "image/png", url: "u" }],
  ["file_full", { ...base("p8", "file"), filename: "a.txt", mime: "text/plain", source: { path: "/w/a.txt", text: { end: 1, start: 0, value: "src text" }, type: "file" }, url: "u" }],
  ["file_preview", { ...base("p9", "file"), filename: "", metadata: { preview: { text: "preview text" } }, mime: "text/plain", source: { clientName: "c", text: { end: 0, start: 0, value: "v" }, type: "resource", uri: "res://x" }, url: "u" }],
  ["file_empty_value", { ...base("p10", "file"), mime: "text/plain", source: { path: "", text: { end: 0, start: 0, value: "" }, type: "file" }, url: "u" }],
  ["agent", { ...base("p11", "agent"), name: "Explore" }],
  ["subtask", { ...base("p12", "subtask"), agent: "a", command: "", description: "Do it", prompt: "go" }],
  ["subtask_cmd", { ...base("p13", "subtask"), agent: "a", command: "/x", description: "D", prompt: "p" }],
  ["tool_pending", { ...base("p14", "tool"), callID: "c", state: { input: { a: 1 }, raw: "{\"a\":1", status: "pending" }, tool: "Read" }],
  ["tool_running", { ...base("p15", "tool"), callID: "c", state: { input: {}, status: "running", time: { start: 1 } }, tool: "Bash" }],
  ["tool_done", { ...base("p16", "tool"), callID: "c", state: { input: { q: "z" }, metadata: {}, output: "out", status: "completed", time: { end: 2, start: 1 }, title: "t" }, tool: "Grep" }],
  ["tool_error", { ...base("p17", "tool"), callID: "c", state: { error: "bad", input: {}, status: "error", time: { end: 2, start: 1 } }, tool: "Edit" }],
  ["patch", { ...base("p18", "patch"), files: ["a", "b"], hash: "h" }],
  ["compaction_text", { ...base("p19", "compaction"), auto: true, reason: "r", timelineText: "" }],
  ["compaction_reason", { ...base("p20", "compaction"), auto: true, reason: "why" }],
  ["compaction_none", { ...base("p21", "compaction"), auto: false }],
  ["retry", { ...base("p22", "retry"), attempt: 2, error: { name: "APIError" }, time: { created: 1 } }],
  ["reasoning", { ...base("p23", "reasoning"), text: "t", time: { start: 1 } }],
];
for (const [label, part] of parts) out(label, P.formatPartForContext(part));
const long = P.formatPartForContext(parts[6][1]) as string;
out("text_long_shape", { len: long.length, tail: long.slice(-16), ys: long.indexOf("\n") });
// The cases as one JSON line for the Rust test (text_long left out; checked by its shape).
console.log(JSON.stringify(parts.filter(([l]) => l !== "text_long").map(([l, p]) => [l, p, P.formatPartForContext(p)])));
out("dedupe", P.dedupeParts([
  { ...base("a", "text"), text: "1" }, { ...base("b", "text"), text: "2" }, { ...base("a", "text"), text: "3" },
]).map((p: { id: string; text: string }) => `${p.id}${p.text}`));

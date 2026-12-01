// Lane t2, tenth brief: more pure values of the original's compaction helpers (the summary
// cleanup, the post-compaction read-file reminders, the round selection and its retries), for
// the zc-core tests. No home directory, no database, no network.
// Run: ./x js lanes/t2/compact_pure_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const prompt = await import(`${R}/core/src/compact/prompt.ts`);
const selection = await import(`${R}/core/src/runtime/helpers/compact-selection.ts`);
const reminders = await import(`${R}/core/src/runtime/helpers/compact-post-reminders.ts`);
const helpers = await import(`${R}/core/src/runtime/helpers/compact.ts`);
const { CompactTrigger } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
const outDir = `${process.cwd()}/lanes/t2/scratch/gen`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/pure-probe.txt`;
writeFileSync(outFile, "");
let lines = 0;
const out = (label: string, value: unknown) => {
  lines += 1;
  appendFileSync(outFile, `${label}\t${JSON.stringify(value)}\n`);
};
process.on("exit", () => console.log(`printout\t${outFile}\tlines\t${lines}`));

for (const text of [undefined, " \n ", "<analysis>x</analysis>", "plain\n\n\n\nanswer ", "<summary> costs $1 and $& </summary>", "a<analysis>1</analysis>b<analysis>2</analysis>c<summary>s</summary><summary>t</summary>"]) {
  out(`format.${JSON.stringify(text ?? null)}`, prompt.formatCompactSummary(text));
}

// ---------- read-file reminders ----------
const state = new Map<string, unknown>();
const put = (path: string, content: string, readAt: number, extra: Record<string, unknown> = {}) =>
  state.set(path, { path, content, readAt: new Date(readAt), isPartialView: false, ...extra });
put("/w/a.txt", "alpha line one\nalpha line two\n", 1000);
put("/w/big.txt", "b".repeat(15_001), 2000);
put("/w/range.txt", "five\r\nsix", 3000, { offset: 5, limit: 2 });
put("/w/zero.txt", "z", 3500, { offset: 0 });
put("/w/written.txt", "w", 4000, { sourceTool: "Write" });
put("/w/.git/HEAD", "ref", 5000);
put("C:\\w\\kept.txt", "kept", 6000);
put("/w/c1.txt", "c".repeat(14_000), 7000);
put("/w/c2.txt", "c".repeat(14_000), 7100);
put("/w/c3.txt", "c".repeat(14_000), 7200);
put("/w/c4.txt", "c".repeat(14_000), 7300);
const preserved = [{ message: { role: "assistant", content: "", toolCalls: [{ id: "call_k", name: "Read", input: { file_path: "C:/w/kept.txt" } }] } }];
const built = reminders.buildPostCompactReadStateReminderEntries({ readFileState: state, preservedEntries: preserved });
out("reminders.count", built.length);
built.forEach((entry: { content: string; metadata: unknown }, index: number) => {
  const c = entry.content;
  out(`reminders.${index}`, { source: (entry.metadata as { source?: string }).source, length: c.length, head: c.slice(0, 110), tail: c.slice(-40) });
});
reminders.buildPostCompactReadStateReminderEntries({ readFileState: state, maxFiles: 20, preservedEntries: preserved }).forEach((entry: { content: string }, index: number) => {
  out(`reminders.all.${index}`, { length: entry.content.length, head: entry.content.slice(0, 150), tail: entry.content.slice(-30) });
});
out("reminders.maxFiles2",reminders.buildPostCompactReadStateReminderEntries({ readFileState: state, maxFiles: 2 }).length);

// ---------- round selection ----------
const user = (content: string, metadata?: Record<string, unknown>) => ({ message: { role: "user", content }, ...(metadata ? { metadata } : {}) });
const assistant = (content: string, calls?: Array<{ id: string; name: string; input: unknown }>) => ({ message: { role: "assistant", content, ...(calls ? { toolCalls: calls } : {}) } });
const tool = (id: string, content: string) => ({ message: { role: "tool", content, toolCallId: id, toolName: "Read" } });
const entries = [
  { message: { role: "system", content: "sys" } },
  user("<system-reminder>\nctx\n</system-reminder>", { source: "context_prefix" }),
  user("q1".padEnd(100, ".")),
  assistant("a1", [{ id: "call_1", name: "Read", input: { file_path: "/w/a.txt" } }]),
  tool("call_1", "r".repeat(300)),
  assistant("done1".padEnd(60, ".")),
  user("q2".padEnd(90, ".")),
  assistant("a2".padEnd(120, ".")),
  user("q3".padEnd(30, ".")),
  assistant("a3".padEnd(45, ".")),
  user("q4".padEnd(12, ".")),
];
const show = (list: Array<{ message?: { role: string; content: unknown }; kind?: string; content?: unknown }>) =>
  list.map((e) => (e.message ? `${e.message.role[0]}:${String(e.message.content).slice(0, 5)}` : `x:${String(e.content).slice(0, 5)}`)).join(" ");
const sel = (label: string, s: { entriesForSummary: never[]; groupsPreserved: number; preservedEntries: never[]; totalGroups: number } | null) =>
  out(label, s === null ? null : { summary: show(s.entriesForSummary), groupsPreserved: s.groupsPreserved, preserved: show(s.preservedEntries), totalGroups: s.totalGroups });
out("estimate.all", selection.estimateRuntimeEntryTokens(entries));
out("estimate.groups", [entries.slice(2, 3), entries.slice(3, 5), entries.slice(5, 7), entries.slice(7, 9), entries.slice(9)].map((g) => selection.estimateRuntimeEntryTokens(g)));
out("enough", { all: selection.hasEnoughRuntimeEntriesToCompact(entries), prefixAndOne: selection.hasEnoughRuntimeEntriesToCompact(entries.slice(0, 4)) });
for (const trigger of [CompactTrigger.Manual, CompactTrigger.Auto, CompactTrigger.Reactive]) {
  sel(`select.${trigger}`, selection.selectCompactEntries({ entries, trigger }));
  sel(`select.${trigger}.min3`, selection.selectCompactEntries({ entries, trigger, minimumGroupsToPreserve: 3 }));
}
const llama = new Error("request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it");
const gap = (n: number) => new Error(`prompt is too long: ${200_000 + n} tokens > 200,000 maximum`);
for (const [name, cause] of [["llama", llama], ["gap40", gap(40)], ["gap100", gap(100)], ["gap1000", gap(1000)], ["nested", { error: { cause: { details: "1,234 tokens > 1,000" } } }]] as const) {
  for (const current of [1, 2, 3]) {
    sel(`after.${name}.auto.${current}`, selection.selectCompactEntriesAfterPromptTooLong({ entries, promptTooLongCause: cause, trigger: CompactTrigger.Auto, currentGroupsPreserved: current }));
  }
  sel(`after.${name}.manual`, selection.selectCompactEntriesAfterPromptTooLong({ entries, promptTooLongCause: cause, trigger: CompactTrigger.Manual, currentGroupsPreserved: 0 }));
  sel(`initial.${name}.reactive`, selection.selectCompactEntriesForInitialPromptTooLong({ entries, promptTooLongCause: cause, trigger: CompactTrigger.Reactive }));
}
const trace = { traceId: "trace_x" };
for (const [name, cause] of [["llama", llama], ["gap40", gap(40)], ["gap1000", gap(1000)]] as const) {
  for (const attempt of [0, 3]) {
    const t = selection.truncateCompactSummaryRequestEntriesAfterPromptTooLong({ attempt, cause, entriesForSummary: entries, traceContext: trace });
    out(`truncate.${name}.${attempt}`, t === null ? null : show(t));
  }
}
const marked = selection.truncateCompactSummaryRequestEntriesAfterPromptTooLong({ attempt: 0, cause: llama, entriesForSummary: entries, traceContext: trace });
const again = selection.truncateCompactSummaryRequestEntriesAfterPromptTooLong({ attempt: 1, cause: llama, entriesForSummary: marked, traceContext: trace });
out("truncate.again", again === null ? null : show(again));
out("truncate.twoGroups", selection.truncateCompactSummaryRequestEntriesAfterPromptTooLong({ attempt: 0, cause: llama, entriesForSummary: entries.slice(0, 5), traceContext: trace }) === null);
out("trailingUsers", show(helpers.getTrailingRuntimeUserEntries(entries)));
out("postEntries", show(helpers.buildPostCompactRuntimeEntries(entries, user("SUMMARY"), { preservedEntries: entries.slice(9), postCompactReminderEntries: [{ kind: "attachment", content: "REMIND", metadata: { source: "resume_referenced_session_context" } }] })));
out("failureReason", [helpers.compactFailureReasonFromError(new Error("summary endpoint down")), helpers.compactFailureReasonFromError(new Error("")), helpers.compactFailureReasonFromError("text")]);

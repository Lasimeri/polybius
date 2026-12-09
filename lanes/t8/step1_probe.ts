// Lane t8, step 1: the original's system reminder source table and prompt attachment bodies.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const S = await import(`${R}/core/src/system-reminder/source.ts`);
const P = await import(`${R}/core/src/system-reminder/prompt-attachment.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const attempt = (fn: () => unknown) => {
  try {
    return { ok: fn() };
  } catch (error) {
    return { err: (error as Error).message };
  }
};

out("prefix", S.SYSTEM_REMINDER_PREFIX_SOURCES);
out("persisted", S.SYSTEM_REMINDER_PERSISTED_SOURCES);
out("per_request", S.SYSTEM_REMINDER_PER_REQUEST_SOURCES);
out("all", S.SYSTEM_REMINDER_SOURCES);
for (const source of S.SYSTEM_REMINDER_SOURCES) {
  const d = S.getSystemReminderDescriptor(source);
  console.log(
    `desc\t${source}\t${d.channel}\t${d.lifecycle}\t${d.isMeta}\t${d.providerVisibility}\t${d.evidenceLabel}\t${S.isMidConversationSystemSource(source)}\t${S.isSystemReminderMetaSource(source)}\t${JSON.stringify(Object.keys(d))}`,
  );
}
out("wrap_prefix", attempt(() => S.wrapSystemReminderForSource("context_prefix", "x")));
out("wrap_lines", attempt(() => S.wrapSystemReminderForSource("todo_reminder", ["a", "b"])));
out("wrap_nested", attempt(() => S.wrapSystemReminderForSource("todo_reminder", "a <System-Reminder> b")));
out("wrap_empty", attempt(() => S.wrapSystemReminderForSource("todo_reminder", "")));
out("wrap_empty_lines", attempt(() => S.wrapSystemReminderForSource("todo_reminder", [])));
out("sanitize_lines", S.sanitizeSystemReminderBody(["<system-reminder>", "b"]));

const long = "x".repeat(150) + "  \t" + "y".repeat(100);
const cases: Array<[string, unknown]> = [
  ["empty", {}],
  ["label_ws", { label: "  a\t b \n c  " }],
  ["label_blank", { label: ` ${String.fromCodePoint(0xa0)}${String.fromCodePoint(0xfeff)} ` }],
  ["kind_file_nocontent", { kind: "file", label: "src/a.ts" }],
  ["inline_nocontent", { kind: "inline_text" }],
  ["file", { content: "line1\nline2", kind: "file", label: "src/a.ts" }],
  ["file_truncated", { content: "x", kind: "file", truncated: true, label: "f" }],
  ["file_truncated_nolabel", { content: "x", kind: "file", truncated: true }],
  ["file_truncated_notice", { content: "x", kind: "file", truncated: true, partialViewNotice: "Partial view" }],
  ["file_empty", { content: "", kind: "file" }],
  ["file_preview", { content: "a\r\nb\n", kind: "file", label: "p.ts", preview: { startLine: 5, totalLines: 10, truncated: true, partialViewNotice: "PV" } }],
  ["file_preview_override", { content: "a", kind: "file", startLine: 2, preview: { startLine: 5, totalLines: 10 } }],
  ["inline", { content: "abc", kind: "inline_text", label: "note", truncated: true }],
  ["inline_nolabel", { content: "abc", kind: "inline_text" }],
  ["attachment", { content: "abc", kind: "attachment", truncated: true }],
  ["nokind_content", { content: "abc" }],
  ["long_label", { label: long }],
  ["quote_label", { content: "q", kind: "file", label: "a\"b\\c" }],
];
for (const [name, input] of cases) {
  out(`bodies.${name}`, P.buildPromptAttachmentReminderBodies(input));
}
out("blocks.file", P.buildPromptAttachmentBlocks({ content: "line1", kind: "file", label: "a.ts" }));

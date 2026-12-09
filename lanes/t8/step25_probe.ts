// Lane t8: session-context/topic-archive.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
// Prints one JSON line of [label, messages, query, output-or-error] for the Rust test.
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const T = await import(`${R}/core/src/session-context/topic-archive.ts`);
const rec = (id: string, text: string, extra: object = {}) => ({ chatId: "c1", createdAt: 5, id, senderId: "u", senderType: "user", text, threadId: "t1", ...extra });
const src = (messages: object[], hasGap = false, extra: object = {}) => ({ botId: "b", chatId: "c1", threadId: "t1", topicContext: { hasGap, messages }, ...extra });
const msg = (id: string, metadata: object | undefined, extra: object = {}) => ({
  info: { agent: "a", id, role: "user", sessionID: "s", time: { created: 1 }, ...(metadata ? { metadata } : {}), ...extra },
  parts: [],
});
const q = (query: string, extra: object = {}) => ({ query, sessionId: "s", strategy: "topic", ...extra });
const messages = [
  msg("m1", { inputIntent: { botGroupSource: src([rec("r1", "Alpha beta"), rec("r2", "gamma", { senderType: "app" }), rec("r3", "other chat", { chatId: "c2" })]) } }),
  msg("m2", { conversationInputIntent: { botGroupSource: src([rec("r1", "Alpha beta v2", { extraKey: 1 }), rec("r4", "Delta ALPHA")], true) }, inputIntent: { botGroupSource: src([rec("x9", "ignored")]) } }),
  msg("m3", { conversationInputIntent: null, inputIntent: { botGroupSource: src([rec("x8", "ignored too")]) } }),
  msg("m4", { inputIntent: { botGroupSource: src([rec("r5", "alpha other bot")], false, { botId: "b2" }) } }, { synthetic: true }),
  msg("m5", { inputIntent: { botGroupSource: { botId: "b" } } }),
];
const big = Array.from({ length: 30 }, (_, i) => rec(`k${i}`, `alpha item ${i}`));
const bigMsgs = [msg("n1", { inputIntent: { botGroupSource: src(big) } })];
const huge = [msg("h1", { inputIntent: { botGroupSource: src([rec("h", "alpha " + "z".repeat(3000))]) } })];
const cases: Array<[string, object[], object]> = [
  ["alpha", messages, q("alpha")],
  ["by_id", messages, q("r4")],
  ["none", [msg("e1", undefined)], q("alpha")],
  ["page1", bigMsgs, q("alpha")],
  ["page2", bigMsgs, q("alpha", { cursor: 20 })],
  ["budget_small", bigMsgs, q("alpha", { maxTokens: 300 })],
  ["huge", huge, q("alpha", { maxTokens: 400 })],
  ["budget_bad", messages, q("alpha", { maxTokens: 255 })],
];
const fnv = (text: string) => {
  let h = 0x811c9dc5;
  for (const b of new TextEncoder().encode(text)) { h ^= b; h = Math.imul(h, 0x01000193) >>> 0; }
  return h;
};
for (const [label, m, query] of cases) {
  try {
    const o = T.readTopicArchive(m, query);
    const { content, references, ...rest } = o;
    console.log(`${label}\t${JSON.stringify({ ...rest, contentFnv: fnv(content), contentLen: content.length, refs: references.map((r: { messageId: string }) => r.messageId).join(",") })}`);
    if (content.length < 400) console.log(`${label}.content\t${content}`);
  } catch (e) { console.log(`${label}\terror: ${(e as Error).message}`); }
}

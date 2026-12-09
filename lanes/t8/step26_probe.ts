// Lane t8: session-context/topic-resource.ts, the paths before the ports are called.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const T = await import(`${R}/core/src/session-context/topic-resource.ts`);
const ident = (cmd: string, extra: object = {}) => ({ botGroupSource: { authorizationId: "a1", botId: "b", chatId: "c", threadId: "t", ...extra }, sourceCommandId: cmd });
const msg = (id: string, metadata: object | undefined) => ({ info: { agent: "a", id, role: "user", sessionID: "s", time: { created: 1 }, ...(metadata ? { metadata } : {}) }, parts: [] });
const q = (attachment: object | undefined, sessionId = "s") => ({ query: "q", sessionId, strategy: "topic", ...(attachment ? { attachment } : {}) });
const context = { abortSignal: new AbortController().signal, sessionId: "s", toolCallId: "tc" };
const valid = [msg("m1", { inputIntent: ident("cmd1", { topicHistory: { resourceMessages: [{ count: 2, messageId: "r1" }] } }) }), msg("m2", { inputIntent: ident("cmd2", { topicContext: { messages: [{ attachments: [{}], id: "r2" }] } }) })];
const cases: Array<[string, object[], object]> = [
  ["other_session", valid, q({ messageId: "r1" }, "s2")],
  ["no_attachment", valid, q(undefined)],
  ["no_identity", [msg("x", { inputIntent: { foo: 1 } })], q({ messageId: "r1" })],
  ["blocked_by_bad_source", [...valid, msg("m3", { inputIntent: { botGroupSource: { botId: "" } } })], q({ messageId: "r1" })],
  ["blocked_by_legacy", [...valid, msg("m4", { conversationInputIntent: { foo: 1 }, inputIntent: { x: 1 } })], q({ messageId: "r1" })],
  ["skip_canonical_no_legacy", [...valid, msg("m5", { conversationInputIntent: { foo: 1 } })], q({ messageId: "r1" })],
  ["latest_unavailable", valid, q({ messageId: "r1" })],
  ["history_indexed", valid, q({ index: 1, inputId: "cmd1", messageId: "r1" })],
  ["history_not_indexed", valid, q({ index: 2, inputId: "cmd1", messageId: "r1" })],
  ["context_indexed", valid, q({ inputId: "cmd2", messageId: "r2" })],
  ["context_not_indexed", valid, q({ index: 1, inputId: "cmd2", messageId: "r2" })],
  ["unknown_input", valid, q({ inputId: "cmd9", messageId: "r1" })],
];
for (const [label, m, input] of cases) {
  try { await T.readTopicResourceFromSession(m, input, context); console.log(`${label}\tOK`); }
  catch (e) { console.log(`${label}\t${(e as Error).message}`); }
}

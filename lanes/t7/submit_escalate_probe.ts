// handlers/submit-result.ts and escalate.ts.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/submit_escalate_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const sr = await import(`${C}/core/src/tool/handlers/submit-result.ts`);
const es = await import(`${C}/core/src/tool/handlers/escalate.ts`);

const esc = (s: string) => s.replace(/[^\x20-\x7e]/gu, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const show = (label: string, value: unknown) => console.log(`${label}\t${esc(JSON.stringify(value ?? null))}`);
const err = async (f: () => Promise<unknown>) => { try { return await f(); } catch (e: any) { return { type: e.type, message: e.message, context: e.context, recoverable: e.recoverable }; } };

const seen: unknown[] = [];
const base = { toolCallId: "c", sessionId: "s", traceId: "t", spanId: "sp", turnId: "u" };
const submit = (verdict: unknown) => ({ ...base, workflowSubmitPort: { respond: async (r: unknown) => { seen.push(r); return verdict; } } });
const e = sr.submitResultToolEntry;
show("srAccept", await e.handler({ result: { a: 1 } }, submit({ accept: true })));
show("srReject", await e.handler({ result: 2 }, submit({ accept: false, violations: [{ path: "$.a", expected: "string", got: "number" }, { path: "$", expected: "object", got: "array" }] })));
show("srRejectEmpty", await e.handler({}, submit({ accept: false, violations: [] })));
show("srNullResult", await e.handler({ result: null }, submit({ accept: true })));
show("srSeen", seen);
show("srNoPort", await err(() => e.handler({ result: 1 }, base)));
show("srFmt", [e.formatModelContent({ status: "accepted" }), e.formatModelContent({ status: "x" })]);
const typed = sr.createSubmitResultToolEntry({ type: "object", properties: { n: { type: "number" } } });
show("srTyped", { strict: typed.strict, input: typed.inputSchema, description: typed.metadata.description });
show("srGeneric", { strict: e.strict ?? null, input: e.inputSchema });

const askSeen: unknown[] = [];
const escalate = (outcome: unknown) => ({ ...base, traceContext: { traceId: "tc" }, workflowEscalatePort: { escalate: async (r: unknown) => { askSeen.push(r); return outcome; } } });
const x = es.escalateToolEntry;
show("esAnswered", await x.handler({ question: "q?", context: "tried" }, escalate({ kind: "answered", answer: "yes", qid: "q1" })));
show("esRefused", await x.handler({ question: "q2" }, escalate({ kind: "refused", reason: "budget_exhausted", message: "spent" })));
show("esSeen", askSeen);
show("esNoPort", await err(() => x.handler({ question: "q" }, base)));
show("esFmt", [x.formatModelContent({ status: "answered", message: "yes", qid: "q1" }), x.formatModelContent({})]);
show("esDesc", x.metadata.description);

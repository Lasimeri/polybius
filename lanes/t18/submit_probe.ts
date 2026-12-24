// Lane t18 run 22, item 2: what a submitted value does, in the original's `useSubmitValue`
// (app-submit-controller.ts) with both drivers of app-submit.ts, `submitDuringActiveTurn` and
// `submitIdleTurn`. The options are fixed: `sendInput` and `submitPrompt` answer from a script.
// Every setter writes its state and is a row of the trace, as is every call into the options.
// The numbers of the local ids are masked (one sequence for the process).
// Writes lanes/t18/submit_probe.out ("submit<TAB>json" lines, non-ASCII as \u escapes), read by
// the tests of crates/zc-tui/src/app_submit_controller.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/submit_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { Host, TUI } from "./react_probe.ts";
type Any = any;
const { useSubmitValue } = await import(`${TUI}/src/app-submit-controller.ts`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const masked = (text: string) => text.replace(/local-(user|compact)-\d+/g, "local-$1-N");
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(masked(JSON.stringify(value)))}`);

const image = { dataUrl: "data:image/png;base64,AA==", id: 1, mediaType: "image/png", placeholder: "[Image 1]", type: "image" };
const shown = [{ role: "user", content: "First" }, { role: "agent", content: "Working", streaming: true }];
const running = { role: "timeline", content: "", timeline: { type: "context_compaction", operationId: "o1", status: "started" } };
const restored = { response: "Resumed.", sessionId: "s2", restoredMessages: [{ role: "user", content: "Old", id: "m1" }, { role: "agent", content: "Answer", parts: [{ type: "text", text: "Answer" }] }] };
const started = (result: Any) => ({ answer: { kind: "started_turn", result } });
const queued = (queueLength: number) => ({ answer: { kind: "queued", pendingInputId: "p1", queueLength, turnId: "t1" } });
const texts = ["Hello", "  Hello there \n", "/compact", "/compress keep the names", "/login zai-coding-plan-api-key invented", "Look at [Image 1]"];

const cases: Any[] = [];
// Nothing to send.
for (const busy of [false, true]) for (const text of ["", "  \n "]) cases.push({ busy, text });
cases.push({ busy: false, text: "typed", resolved: " " }, { busy: false, text: "typed", resolved: "/model local/m2 ", model: true, answer: { response: "Switched." } }, { busy: true, text: "typed", resolved: "chosen", model: true, ...queued(1) });
// While a turn runs.
cases.push({ busy: true, text: "Hello", sendInput: false });
for (const text of texts) for (const attachments of [false, true]) for (const reply of [started({ response: "Done." }), { answer: { kind: "command_result", result: { response: "Command." } } }, queued(1), queued(3), { answer: { kind: "rejected", reason: "no_active_turn" } }, { fails: "It broke" }])
  cases.push({ busy: true, text, attachments, ...reply });
for (const index of [0, 1, 1.7, 9, -1]) cases.push({ busy: true, text: "Hello", index, ...started({ response: "" }) });
for (const reason of ["expected_turn_mismatch", "turn_not_steerable", "empty_input", "input_too_large"]) cases.push({ busy: true, text: "Hello", answer: { kind: "rejected", reason, activeTurnId: "t9" } });
cases.push(
  { busy: true, text: "Hello", ...started(restored) }, { busy: true, text: "/compact", answer: { kind: "command_result", result: restored } },
  { busy: true, text: "Hello", noTurn: true, ...queued(2) }, { busy: true, text: "Hello", waiting: true, ...queued(2) }, { busy: true, text: "Hello", waiting: true, same: true, ...queued(2) },
  { busy: true, text: "Hello", events: true, ...started({ response: "Done." }) }, { busy: true, text: "Hello", throwsText: "just text" }, { busy: true, text: "Hello", aborts: true, fails: "aborted" },
);
// Without a turn.
for (const text of texts) for (const attachments of [false, true]) for (const reply of [{ answer: { response: "Done." } }, { fails: "It broke" }, { aborts: true, fails: "aborted" }])
  cases.push({ busy: false, text, attachments, ...reply });
for (const options of [undefined, {}, { preserveSelection: true }, { preserveSelection: false }, { abortStatus: "Login cancelled." }]) for (const reply of [{ answer: { response: "Done." } }, { aborts: true, fails: "aborted" }])
  cases.push({ busy: false, text: "/login", options, ...reply });
cases.push(
  { busy: false, text: "Hello", answer: restored }, { busy: false, text: "/compact", answer: restored }, { busy: false, text: "/compact", compacting: true, fails: "It broke" }, { busy: false, text: "/compact", clears: true, fails: "It broke" },
  { busy: false, text: "Hello", events: true, answer: { response: "Done." } }, { busy: false, text: "Hello", aborts: true, answer: { response: "Late." } }, { busy: false, text: "Hello", throwsText: "just text" },
  { busy: false, text: "Hello", replaces: true, answer: { response: "Done." } }, { busy: false, text: "Hello", replaces: true, fails: "It broke" }, { busy: false, text: "Hello", replaces: true, aborts: true, fails: "aborted" },
);

for (const one of cases) {
  const trace: Any[] = [];
  const say = (...row: Any[]) => trace.push(row);
  const s: Any = { messages: one.compacting ? [...shown, running] : shown, queued: one.waiting ? [{ id: one.same ? "p1" : "p0", text: "Earlier" }] : [] };
  const setter = (name: string, key: string) => (next: Any) => { s[key] = typeof next === "function" ? next(s[key]) : next; say(name, s[key] ?? null); };
  const turnRef: Any = { current: one.busy && !one.noTurn ? new AbortController() : undefined };
  const before = turnRef.current;
  let own: Any;
  const reply = async (call: string, prompt: Any, options: Any) => {
    own = one.busy ? before : turnRef.current;
    const { abortSignal, onEvent, requestPermission, ...rest } = options;
    say(call, prompt, { ...rest, signal: abortSignal === undefined ? null : abortSignal === own?.signal ? "turn" : "other" });
    if (one.events) { onEvent({ id: "e1" }); say("permission", await requestPermission({ requestId: "r1" })); }
    if (one.clears) s.messages = [];
    if (one.replaces) turnRef.current = new AbortController();
    if (one.aborts) own.abort();
    await Promise.resolve();
    if (one.throwsText) throw one.throwsText;
    if (one.fails) throw new Error(one.fails);
    return one.answer;
  };
  const submit = new Host().render(() => useSubmitValue({
    activeTurnId: one.busy ? "t1" : undefined, applyResult: (result: Any, preserve: Any) => say("applyResult", result, preserve ?? null), applySessionEvent: (event: Any) => say("event", event.id), busy: one.busy,
    draftAttachmentsRef: { current: one.attachments ? [image] : [] }, emptyPromptStatus: "Type something.", messageInsertIndex: one.index ?? 1,
    options: { ...(one.sendInput === false ? {} : { sendInput: (prompt: Any, options: Any) => reply("sendInput", prompt, options) }), submitPrompt: (prompt: Any, options: Any) => reply("submitPrompt", prompt, options) } as Any,
    requestPermission: async (request: Any) => `asked ${request.requestId}`, resolveSubmittedText: (value: string) => one.resolved ?? value, ...(one.model ? { resolveSubmittedModel: () => ({ providerId: "local", modelId: "m2" }) } : {}),
    setBusy: setter("busy", "busy"), setDraftAttachments: setter("attachments", "attachments"), setDraftValue: setter("draft", "draft"), setLastError: setter("lastError", "lastError"), setLiveModelText: setter("live", "live"),
    setMessages: setter("messages", "messages"), setQueuedInputs: setter("queued", "queued"), setSelection: setter("selection", "selection"), setSlashSelection: setter("slash", "slash"), setStatus: setter("status", "status"), setStatusDetails: setter("details", "details"), turnRef,
  } as Any)) as Any;
  await submit(one.text, one.options);
  const turn = turnRef.current === undefined ? null : turnRef.current === own || turnRef.current === before ? "own" : "other";
  out("submit", { case: { ...one, options: one.options ?? null }, trace, turn });
}

writeFileSync(`${process.cwd()}/lanes/t18/submit_probe.out`, `${lines.join("\n")}\n`);
console.log(`submit_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);

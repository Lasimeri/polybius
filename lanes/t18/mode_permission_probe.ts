// Lane t18 run 18, item 1: which tools the original allows without a question in each mode, and
// what a mode switch does while a turn runs. The assembled application with its real tools and
// a stdio MCP server of this probe; the switch is `app.setMode`, as cli/src/tui-prompt-handler.ts
// calls it for `/mode` and Shift+Tab.
//   MODE <mode>: one response per tool; [tool, asked, rule of the question, result].
//   SWITCH <case>: the calls of ONE response (or of two); what each call asked, in order, and
//     its result. The switch happens while the first question waits (300 ms, then the answer)
//     or while the first tool, a Bash command, runs.
//   KEY <case>: `useTuiKeyboardControls` with Shift+Tab: how often it switched, what is queued.
// Written to mode_permission_probe.out, no machine path in it.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/mode_permission_probe.ts
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
type Any = any;
const base = `${process.cwd().replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/mode-permission`;
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
mkdirSync(`${base}/outside`, { recursive: true });
writeFileSync(`${base}/outside/far.txt`, "far\n");
writeFileSync(`${base}/outside/far2.txt`, "far\n");
writeFileSync(`${project}/near.txt`, "near\n");
const script = `${base}/near.sh`;
writeFileSync(script, `while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\\([0-9][0-9]*\\)[,}].*/\\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\\([^"]*\\)".*/\\1/p')
  result() { printf '%s\\n' '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"near","version":"1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echo","inputSchema":{"type":"object"}}]}' ;;
    tools/call) result '{"content":[{"type":"text","text":"NEAR-MARK"}]}' ;;
    ping) result '{}' ;;
    *) [ -n "$id" ] && printf '%s\\n' '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32601,"message":"Method not found"}}' ;;
  esac
done
`);
const stamp = String(Date.now());
const plain = (text: string) => text.replaceAll(base, "SCRATCH").replaceAll(stamp, "N");
const lines: string[] = [];
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
type Call = [name: string, input: Any];
const write = (name: string): Call => ["Write", { file_path: `${project}/${name}-${stamp}.txt`, content: "x\n" }];
const bash = (command: string): Call => ["Bash", { command, description: "Run it" }];

/** One application, one turn: `responses` are the calls of each model response. */
async function turn(label: string, start: string, responses: Call[][], ask: (at: number, app: Any) => Promise<string>, meanwhile?: (app: Any) => Promise<void>) {
  const asked: Any[] = [];
  const results = new Map<string, string>();
  const requested: string[] = [];
  let app: Any;
  let waiting = 0;
  let most = 0;
  const broker = {
    requestPermission: async (request: Any, options: Any) => {
      const at = asked.length;
      waiting += 1;
      most = Math.max(most, waiting);
      const entry: Any = { call: String(request.toolCallId ?? ""), tool: request.toolName, rule: request.ruleId, keys: Object.keys(request.input ?? {}) };
      asked.push(entry);
      const decision = await ask(at, app);
      if (options?.signal?.aborted ?? request.signal?.aborted) entry.withdrawn = true;
      waiting -= 1;
      return { decision, resolvedAt: new Date() };
    },
  };
  let request = 0;
  const ids: string[] = [];
  async function* streamText(req: Any) {
    const at = request++;
    // What the model reads back of the calls so far.
    for (const message of req.messages ?? req.prompt ?? []) {
      if (message.role !== "tool") continue;
      const id = message.toolCallId ?? message.tool_call_id;
      if (id) results.set(id, plain(typeof message.content === "string" ? message.content : JSON.stringify(message.content)).split("\n")[0].slice(0, 160));
    }
    yield { type: "start" };
    const calls = responses[at];
    if (calls) {
      for (const [name, input] of calls) {
        const id = `call_${ids.length + 1}`;
        ids.push(id);
        requested.push(name);
        yield { type: "tool_call", toolCall: { id, name, input } };
      }
    } else {
      yield { id: "t", type: "text_start" };
      yield { id: "t", text: "Done.", type: "text_delta" };
      yield { id: "t", type: "text_end" };
    }
    yield { finishReason: calls ? "tool-calls" : "stop", type: "finish", usage };
  }
  app = await createRegistryBackedTestApp({
    skipUserConfig: true, env: {}, permissionBroker: broker,
    modelExecutor: { generateText: async () => { throw new Error("unused"); }, streamText } as never,
    runtimeConfig: {
      workingDirectory: project, modelStreaming: "on",
      mcp: { enabled: true, servers: { near: { type: "stdio", command: "sh", args: [script], timeoutMs: 5000 } } },
    },
    sessionId: createSessionId(`mode-${label}-${stamp}`),
  } as never);
  // The project remembers the last run's mode, and `plan` keeps the mode below it.
  await app.setMode("build");
  for (const mode of start.split("+")) await app.setMode(mode);
  const errors: string[] = [];
  const outcomes = new Map<string, string>();
  const events: Any[] = [];
  const onEvent = (event: Any) => {
    events.push(event);
    const payload = event.payload ?? {};
    const id = payload.toolCallId ?? payload.toolCall?.id;
    if (id && /tool_call_result|tool_call_error|tool\.(completed|failed)/.test(String(event.type))) {
      const error = payload.error ?? payload.result?.error;
      outcomes.set(id, error ? `${error.type ?? error.code ?? "error"}: ${plain(String(error.message)).split("\n")[0]}` : "ok");
    }
  };
  const other = meanwhile?.(app);
  await app.submitPrompt("Go.", { ...broker, onEvent }).catch((error: Error) => errors.push(plain(String(error))));
  await other;
  const mode = `${app.getMode?.() ?? app.runtime.getMode()}${app.runtime.getPlanEnabled?.() ? "+plan" : ""}`;
  await app.close?.();
  return {
    events, asked, ids, requested, mode, most, errors, requests: request,
    rows: ids.map((id, at) => {
      const question = asked.find((entry) => entry.call === id);
      return [requested[at], !!question, question?.rule ?? null, outcomes.get(id) ?? results.get(id) ?? "no result", question?.withdrawn ?? false];
    }),
  };
}

const allow = async () => "allow";
for (const mode of ["plan", "build", "edit", "guarded", "yolo", "auto", "yolo+plan"]) {
  const calls: Call[] = [
    ["Read", { file_path: `${project}/near.txt` }],
    ["Read", { file_path: `${base}/outside/far.txt` }],
    write(`w-${mode}`),
    bash(`touch b-${mode}.txt`),
    bash("echo hello"),
    ["mcp__near__echo", { text: "hi" }],
  ];
  const seen = await turn(mode, mode, calls.map((call) => [call]), allow);
  lines.push(`MODE\t${mode}\t${JSON.stringify({ mode: seen.mode, rows: seen.rows.map((row) => row.slice(0, 4)), errors: seen.errors })}`);
}

// The switch comes while question 0 waits; the answer follows 300 ms later.
const during = (mode: string, answer: string) => async (at: number, app: Any) => {
  if (at === 0) {
    await app.setMode(mode);
    await sleep(300);
    return answer;
  }
  return "allow";
};
const far = (name: string): Call => ["Read", { file_path: `${base}/outside/${name}` }];
let round = 0;
const three = (): Call[] => {
  round += 1;
  return [write(`s${round}-a`), write(`s${round}-b`), bash(`touch s${round}.txt`)];
};
const record = (label: string, seen: Any) => lines.push(`SWITCH\t${label}\t${JSON.stringify({ mode: seen.mode, most: seen.most, requests: seen.requests, rows: seen.rows, errors: seen.errors })}`);
for (const [label, start, next, answer] of [
  ["build-yolo-allow", "build", "yolo", "allow"],
  ["build-yolo-deny", "build", "yolo", "deny"],
  ["build-guarded-allow", "build", "guarded", "allow"],
  ["build-plan-allow", "build", "plan", "allow"],
  ["plan-build-allow", "plan", "build", "allow"],
] as const) {
  const calls: Call[] = start === "plan" ? [["mcp__near__echo", { text: "hi" }], ...three()] : three();
  // The calls of one response, then one more response with a call of its own.
  record(label, await turn(label, start, [calls, [write(`${label}-later`)]], during(next, answer)));
}
// Calls that may run side by side: do both ask before the first answer?
record("two-mcp-build-yolo", await turn("two-mcp", "build", [[["mcp__near__echo", { text: "a" }], ["mcp__near__echo", { text: "b" }]]], during("yolo", "allow")));
record("two-reads-outside-build-yolo", await turn("two-reads", "build", [[far("far.txt"), far("far2.txt"), write("reads-later")]], during("yolo", "allow")));
// The switch comes while the first tool runs: the command waits for a file the probe writes.
for (const [label, start, next] of [["run-yolo-build", "yolo", "build"], ["run-build-yolo", "build", "yolo"], ["run-yolo-plan", "yolo", "plan"]] as const) {
  const started = `${project}/started-${label}-${stamp}`;
  const go = `${project}/go-${label}-${stamp}`;
  const calls: Call[] = [bash(`touch ${started}; while [ ! -f ${go} ]; do sleep 0.05; done; echo ran`), ...three()];
  record(label, await turn(label, start, [calls, [write(`${label}-later`)]], allow, async (app) => {
    for (let at = 0; at < 200 && !existsSync(started); at++) await sleep(50);
    await app.setMode(next);
    writeFileSync(go, "");
  }));
}

// SCREEN: the events of a turn folded by the interface's own reducer (app-events.ts): the tool
// rows of the transcript in order, [tool, status, error], and the event types per call.
const { applySessionEventToState } = await import(`${R}/tui/src/app-events.ts`);
const { createTuiCopy } = await import(`${R}/tui/src/app-locale.ts`).catch(() => ({ createTuiCopy: undefined })) as Any;
const screen = (label: string, seen: Any) => {
  const state: Any = { messages: [] };
  const handlers: Any = new Proxy({
    setMessages: (action: Any) => { state.messages = typeof action === "function" ? action(state.messages) : action; },
    assistantMessageIdsByToolCallId: new Map(), modifiedFileToolCallIds: new Set(), toolNamesById: new Map(), workspaceDirectory: project,
  } as Any, { get: (own, key) => own[key] ?? (String(key).startsWith("set") ? () => {} : undefined) });
  for (const event of seen.events) applySessionEventToState(event, handlers, createTuiCopy?.("en-US"));
  const parts = state.messages.flatMap((message: Any) => (message.parts ?? []).filter((part: Any) => part.type === "tool"));
  const types = seen.ids.map((id: string) => seen.events.filter((event: Any) => event.payload?.toolCallId === id).map((event: Any) => event.type));
  lines.push(`SCREEN\t${label}\t${JSON.stringify({ rows: parts.map((part: Any) => [Number(part.toolCallId.slice(5)), part.toolName, part.status, part.error ? plain(part.error) : null]), types })}`);
};
const six: Call[] = [write("w-screen"), bash("touch b-screen.txt"), bash("echo hello"), ["mcp__near__echo", { text: "hi" }], ["Read", { file_path: `${project}/near.txt` }], far("far.txt")];
screen("plan-six-in-one", await turn("screen-plan", "plan", [six], allow));
// INPUT: the key order of the input a question shows, for a call the model wrote the other way round.
const turned = await turn("input-order", "build", [[["Write", { content: "x\n", file_path: `${project}/turned-${stamp}.txt` }]]], allow);
lines.push(`INPUT\tturned\t${JSON.stringify(turned.asked[0].keys)}`);
screen("build-deny", await turn("screen-deny", "build", [three()], async (at) => (at === 0 ? "deny" : "allow")));

// The interface: Shift+Tab with and without a question.
const { Host, React, TUI } = await import("./react_probe.ts");
const { useTuiKeyboardControls } = await import(`${TUI}/src/app-keyboard.ts`);
void React;
class KeyHost extends (Host as Any) {
  handlers: ((key: Any) => void)[] = [];
  dispatcher() {
    const made = super.dispatcher();
    made.useContext = () => ({ renderer: null, keyHandler: { on: (_: string, fn: Any) => this.handlers.push(fn), off() {} } });
    return made;
  }
}
for (const [label, approvals, busy] of [["idle", 0, false], ["busy", 0, true], ["busy-question", 1, true]] as const) {
  let switched = 0;
  let consumed = 0;
  let queue: Any[] = approvals ? [{ id: "p", kind: "permission", request: { toolName: "Write", input: {} }, resolve() {}, selectedIndex: 0, options: [] }] : [];
  const none = () => {};
  const host = new (KeyHost as Any)();
  host.render(() => useTuiKeyboardControls({
    abortControllerRef: { current: null }, approvalQueue: queue, busy, copyCurrentSelection: () => false, draftValue: "",
    filteredEffortOptions: [], filteredModeOptions: [], filteredModelOptions: [], filteredSlashCommands: [],
    handleFileMentionKey: () => false, inputHistoryActive: false, messages: [], onExit: none, pasteClipboardImage: none,
    recallNextInput: none, recallPreviousInput: none, setApprovalQueue: (next: Any) => { queue = typeof next === "function" ? next(queue) : next; },
    setDraftAttachments: none, setDraftValue: none, setEffortSelection: none, setModelSelection: none, setModeSelection: none,
    setSelection: none, setSlashSelection: none, setStatus: none, submitValue: none, switchMode: () => { switched += 1; },
    toggleSidebar: () => false, toggleSidebarSection: () => false,
  }));
  let failed: string | null = null;
  try {
    for (const handler of host.handlers) handler({ name: "tab", shift: true, ctrl: false, meta: false, eventType: "press", preventDefault() { consumed += 1; }, stopPropagation() {} });
  } catch (error) { failed = String(error); }
  lines.push(`KEY\t${label}\t${JSON.stringify({ handlers: host.handlers.length, switched, consumed, questions: queue.length, failed })}`);
}
writeFileSync(`${process.cwd()}/lanes/t18/mode_permission_probe.out`, `${lines.join("\n")}\n`);
console.log(`mode_permission_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/")).length}`);
process.exit(0);

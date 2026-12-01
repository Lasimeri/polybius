// Block A of lane t3 (second brief): what the original answers for TodoRead, TodoWrite,
// AskUserQuestion, EnterPlanMode and ExitPlanMode, their TUI pieces (question state and panel,
// sidebar todo rows, the permission requester's question branch), the executor's handling of a
// "modify" answer, the plan mode reminders and their provider projection, and the permission
// decisions of the five tools in every mode.
// Pinned in crates/zc-core/src/tool/handlers/{todo,ask_user_question,plan_mode,plan_mode_prompts}.rs,
// runtime/helpers/{runtime_reminders,plan_file_continuity}.rs, tool/executor/permission_response.rs,
// crates/zc-tui/src/{app_question_state,app_question_panel,app_sidebar,app_permission}.rs and the
// polybius tests.
// Run: ./x js lanes/t3/block_a_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const G = "/path/to/polybius-dev/ref/golden/req-001.json";
const { todoReadToolEntry, todoWriteToolEntry } = await import(`${P}/core/src/tool/handlers/todo.ts`);
const { askUserQuestionToolEntry } = await import(`${P}/core/src/tool/handlers/ask-user-question.ts`);
const { enterPlanModeToolEntry, exitPlanModeToolEntry, createEnterPlanModeToolEntry } = await import(`${P}/core/src/tool/handlers/plan-mode.ts`);
const { createEnterPlanModeProviderDescription } = await import(`${P}/core/src/tool/handlers/plan-mode-prompts.ts`);
const { createQuestionPromptState, handleQuestionKey } = await import(`${P}/tui/src/app-question-state.ts`);
const { QuestionPanel } = await import(`${P}/tui/src/app-question-panel.tsx`);
const { palette } = await import(`${P}/tui/src/app-model.ts`);
const { truncateDisplay } = await import(`${P}/tui/src/app-terminal-width.ts`);
const { DEFAULT_TUI_COPY } = await import(`${P}/tui/src/app-locale.ts`);
const { createTuiPermissionRequester } = await import(`${P}/tui/src/app-permission.ts`);
const { interpretPermissionResponse } = await import(`${P}/core/src/tool/executor/permission-response.ts`);
const RR = await import(`${P}/core/src/runtime/helpers/runtime-reminders.ts`);
const MH = await import(`${P}/core/src/agent/message-history.ts`);
const { buildProviderRequestMessages } = await import(`${P}/core/src/runtime/helpers/provider-request-messages.ts`);
const { resolveApprovedPlanFilePath, formatPlanFileReference } = await import(`${P}/core/src/runtime/helpers/plan-file-continuity.ts`);
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const fs = await import("node:fs");

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));
const golden = JSON.parse(fs.readFileSync(G, "utf8")).body.tools as { function: { name: string; description: string; parameters: unknown } }[];
const goldenOf = (name: string) => golden.find((tool) => tool.function.name === name)!.function;

// A. Definitions against the golden request.
for (const entry of [todoReadToolEntry, todoWriteToolEntry, askUserQuestionToolEntry, createEnterPlanModeToolEntry({ embeddedSearchEnabled: true }), exitPlanModeToolEntry]) {
  const g = goldenOf(entry.metadata.name);
  out(`def ${entry.metadata.name}`, { description: entry.metadata.description === g.description, parameters: JSON.stringify(entry.inputSchema) === JSON.stringify(g.parameters) });
}
const enterGolden = goldenOf("EnterPlanMode").description;
out("def EnterPlanMode default is the non-embedded text", enterPlanModeToolEntry.metadata.description === createEnterPlanModeProviderDescription({}));
out("def EnterPlanMode non-embedded = golden with one phrase replaced", createEnterPlanModeProviderDescription({ embeddedSearchEnabled: false }) === enterGolden.replace("`find`/Glob, `grep`/Grep, and Read", "Glob, Grep, and Read"));
for (const entry of [todoReadToolEntry, todoWriteToolEntry, askUserQuestionToolEntry, enterPlanModeToolEntry, exitPlanModeToolEntry]) {
  const { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, requiresUserInteraction, shouldDefer, searchHint, timeoutMs, maxOutputBytes } = entry.metadata;
  out(`meta ${name}`, { readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, requiresUserInteraction, shouldDefer, searchHint, timeoutMs, maxOutputBytes, capability: entry.capability, entryRequiresUserInteraction: entry.requiresUserInteraction, permission: entry.permission, cancellation: entry.cancellation });
}

// B. Handlers.
const todos = [{ content: "write tests", status: "in_progress", priority: "high" }, { content: "ship", status: "pending", priority: "medium" }, { content: "plan", status: "completed", priority: "low" }];
const store = new Map<string, unknown[]>();
const sessionStore = { readTodos: async ({ sessionID }: { sessionID: string }) => store.get(sessionID) ?? [], updateTodos: async ({ sessionID, todos }: { sessionID: string; todos: unknown[] }) => { store.set(sessionID, todos); } };
const ctx = (extra: Record<string, unknown> = {}) => ({ toolCallId: "call_1", sessionId: "sess_1", traceId: "t", workspaceRoot: "/w", workingDirectory: "/w", abortSignal: new AbortController().signal, ...extra });
const attempt = async (f: () => Promise<unknown>) => { try { return { ok: await f() }; } catch (error) { return { error: (error as Error).message, type: (error as { type?: string }).type }; } };
const content = (entry: { formatModelContent?: (o: unknown) => string }, output: unknown) => entry.formatModelContent ? entry.formatModelContent(output) : JSON.stringify(output);
out("todo read empty", await attempt(() => todoReadToolEntry.handler({}, ctx({ sessionStore }))));
const written = await attempt(() => todoWriteToolEntry.handler({ todos }, ctx({ sessionStore })));
out("todo write first", written);
out("todo write first content", content(todoWriteToolEntry, (written as { ok: unknown }).ok));
const rewritten = await attempt(() => todoWriteToolEntry.handler({ todos: [todos[1]] }, ctx({ sessionStore })));
out("todo write second content", content(todoWriteToolEntry, (rewritten as { ok: unknown }).ok));
const read = await attempt(() => todoReadToolEntry.handler({}, ctx({ sessionStore })));
out("todo read content", content(todoReadToolEntry, (read as { ok: unknown }).ok));
out("todo read no store", await attempt(() => todoReadToolEntry.handler({}, ctx())));
out("todo write no store", await attempt(() => todoWriteToolEntry.handler({ todos }, ctx())));
out("todo write empty list content", content(todoWriteToolEntry, ((await attempt(() => todoWriteToolEntry.handler({ todos: [] }, ctx({ sessionStore })))) as { ok: unknown }).ok));

const questions = [
  { question: "Which database should we use?", header: "Database", multiSelect: false, options: [{ label: "SQLite (Recommended)", description: "One file, no server" }, { label: "Postgres", description: "A server", preview: "docker run postgres" }] },
  { question: "Which features do you want?", header: "Features", multiSelect: true, options: [{ label: "Search", description: "Full text" }, { label: "Export", description: "CSV files" }] },
];
out("ask unanswered", await attempt(() => askUserQuestionToolEntry.handler({ questions }, ctx())));
out("ask blank answer", await attempt(() => askUserQuestionToolEntry.handler({ questions, answers: { "Which database should we use?": "  " } }, ctx())));
const answered = await attempt(() => askUserQuestionToolEntry.handler({ questions, answers: { "Which database should we use?": "Postgres", "Which features do you want?": "Search, Export" }, annotations: { "Which database should we use?": { preview: "docker run postgres", notes: "use 16" } } }, ctx()));
out("ask answered", answered);
out("ask answered content", content(askUserQuestionToolEntry, (answered as { ok: unknown }).ok));
out("ask none content", content(askUserQuestionToolEntry, { questions, answers: {} }));
out("ask partial content", content(askUserQuestionToolEntry, { questions, answers: { "Which features do you want?": "Search" } }));

let mode = "build"; let planEnabled = false;
const sessionModePort = {
  getMode: () => mode, getPrePlanMode: () => undefined, isPlanEnabled: () => planEnabled,
  enterPlanMode: async () => { const previous = { mode, planEnabled }; planEnabled = true; return { mode, planEnabled, previousMode: previous.mode, previousPlanEnabled: previous.planEnabled }; },
  exitPlanMode: async () => { if (!planEnabled) throw new Error("You are not in plan mode. This tool is only for exiting plan mode after writing a plan. If your plan was already approved, continue with implementation."); planEnabled = false; return { mode, planEnabled, previousMode: mode, previousPlanEnabled: true }; },
};
out("enter no port", await attempt(() => enterPlanModeToolEntry.handler({}, ctx())));
out("exit not in plan", await attempt(() => exitPlanModeToolEntry.handler({ plan: "x" }, ctx({ sessionModePort }))));
const entered = await attempt(() => enterPlanModeToolEntry.handler({}, ctx({ sessionModePort })));
out("enter", entered);
out("enter content", content(enterPlanModeToolEntry, (entered as { ok: unknown }).ok));
const writes: unknown[] = [];
const fileSystemPort = { writeTextFile: async (request: unknown) => { writes.push(request); return {}; } };
const exited = await attempt(() => exitPlanModeToolEntry.handler({ plan: "  1. Do it\n2. Test it  " }, ctx({ sessionModePort, fileSystemPort })));
out("exit", exited);
out("exit plan file write", writes);
out("exit content", content(exitPlanModeToolEntry, (exited as { ok: unknown }).ok));
out("exit blank plan content", content(exitPlanModeToolEntry, { plan: "   ", approved: true }));
out("plan file path", [resolveApprovedPlanFilePath({ sessionId: "sess_ab-1", workspaceRoot: "/w" }), resolveApprovedPlanFilePath({ sessionId: " a/b c!! ", workspaceRoot: "/w/" })]);
out("plan file reference", formatPlanFileReference({ planContent: "P", planFilePath: "/w/.zcode/plans/plan-s.md" }));

// D. Question state flows. Keys are opentui KeyEvents (name, ctrl, meta, shift, sequence).
const key = (name: string, extra: Record<string, unknown> = {}) => ({ name, ctrl: false, meta: false, shift: false, sequence: name.length === 1 ? name : "", ...extra });
const flow = (label: string, input: unknown, keys: ReturnType<typeof key>[]) => {
  let queue: { questionState?: unknown }[] = [];
  const results: unknown[] = [];
  const statuses: string[] = [];
  const approval = { cleanup: () => {}, questionState: createQuestionPromptState(input), resolve: (result: Record<string, unknown>) => { const { resolvedAt, ...rest } = result; results.push(rest); }, reject: () => {}, request: {}, selectedDecision: "deny" };
  queue = [approval];
  const setQueue = (update: (current: unknown[]) => unknown[]) => { queue = update(queue) as typeof queue; };
  for (const k of keys) {
    const current = queue[0];
    if (!current) break;
    handleQuestionKey(k, current, setQueue, (status: string) => statuses.push(status));
  }
  out(`flow ${label}`, { statuses, results, queue: queue.length, state: queue[0]?.questionState });
};
const input = { questions };
flow("enter answers then review", input, [key("down"), key("return"), key("space"), key("down"), key("space"), key("return"), key("return")]);
flow("digits and skip", input, [key("2"), key("return"), key("s"), key("return")]);
flow("other text", input, [key("o"), key("h"), key("i", { shift: true }), key("space"), key("x"), key("backspace"), key("return"), key("return"), key("1"), key("2"), key("1"), key("return"), key("tab"), key("escape")]);
flow("other empty and select other", input, [key("down"), key("down"), key("return"), key("return"), key("escape"), key("k"), key("j"), key("j"), key("j"), key("return")]);
flow("multi needs a selection", input, [key("s"), key("return"), key("down"), key("o"), key("a"), key("u", { ctrl: true }), key("b"), key("return"), key("return"), key("pageup"), key("return"), key("return")]);
flow("escape declines", input, [key("escape")]);

// E. Question panel rendering.
const colorName = (fg: string) => Object.entries(palette).find(([, value]) => value === fg)?.[0] ?? fg;
const panel = (label: string, state: unknown) => {
  const el = QuestionPanel({ state }) as { props: { title?: string; style: Record<string, unknown>; children?: unknown } };
  const kids = ([] as unknown[]).concat(el.props.children ?? []) as { props: { style: { fg: string }; children: string } }[];
  out(`panel ${label}`, { title: el.props.title ?? null, border: colorName(el.props.style.borderColor as string), background: colorName(el.props.style.backgroundColor as string), height: el.props.style.height, rows: kids.map((kid) => [colorName(kid.props.style.fg), kid.props.children]) });
};
const base = createQuestionPromptState(input);
panel("first", base);
panel("second multi", { ...base, currentQuestionIndex: 1, selectedOptionIndex: 1, multiSelections: { "Which features do you want?": ["Search", "Other"] }, otherText: { "Which features do you want?": "Audit log" } });
panel("editing other", { ...base, editingOther: true, otherBuffer: "mine" });
panel("review", { ...base, reviewing: true, answers: { "Which database should we use?": "Postgres" } });
out("palette", palette);

// F. Sidebar todo rows.
const copy = DEFAULT_TUI_COPY;
out("sidebar copy", { section: copy.sidebar.sections.todos, progress: copy.sidebar.todos.progress, empty: copy.sidebar.todos.empty, more: copy.sidebar.todos.more(3) });
out("sidebar truncation 36", [truncateDisplay("Port the question panel and its keys to the Rust screen", 36), truncateDisplay("short", 36), truncateDisplay("Progress", 9), truncateDisplay("2/7", 30)]);

// G. The requester's question branch.
const requester = createTuiPermissionRequester({ setApprovalQueue: () => {}, setStatus: (status: string) => out("requester status", status) });
const req = (toolInput: unknown) => ({ requestId: "perm_x", toolName: "AskUserQuestion", input: toolInput, toolCallId: "c", sessionId: "s", traceId: "t", mode: "build", ruleId: "tool.userInteraction", reason: "r", riskLevel: "low", requestedAt: new Date() });
for (const bad of [{ questions: [] }, { questions: [{ question: "q", header: "h", options: [{ label: "a", description: "d" }] }] }, { nope: 1 }]) {
  const result = await requester(req(bad)) as Record<string, unknown>;
  const { resolvedAt, ...rest } = result;
  out(`requester invalid ${JSON.stringify(bad)}`, rest);
}
void requester(req({ questions }));

// H. The executor's reading of a "modify" answer.
const modify = interpretPermissionResponse({ deps: {}, toolCall: { id: "c", name: "AskUserQuestion", input: { questions } }, entry: askUserQuestionToolEntry, input: { questions }, mode: "build", decision: { ruleId: "tool.userInteraction", approvalMode: undefined }, outcome: { source: "broker", result: { decision: "modify", modifiedInput: { annotations: {}, answers: { "Which database should we use?": "Postgres" }, questions }, reason: "Answered in TUI" } }, requestId: "perm_x" });
out("modify transition", modify);
const deny = interpretPermissionResponse({ deps: {}, toolCall: { id: "c", name: "AskUserQuestion", input: { questions } }, entry: askUserQuestionToolEntry, input: { questions }, mode: "build", decision: { ruleId: "tool.userInteraction" }, outcome: { source: "broker", result: { decision: "deny", reason: "Denied in TUI" } }, requestId: "perm_x" });
out("deny transition", deny);
try {
  interpretPermissionResponse({ deps: {}, toolCall: { id: "c", name: "AskUserQuestion", input: { questions } }, entry: askUserQuestionToolEntry, input: { questions }, mode: "build", decision: { ruleId: "tool.userInteraction" }, outcome: { source: "broker", result: { decision: "modify", modifiedInput: { questions, answers: 5 } } }, requestId: "perm_x" });
} catch (error) { out("modify invalid", (error as Error).message); }

// I. Plan mode reminders and their provider projection.
const user = (text: string) => MH.createRuntimeUserEntry(text, MH.realUserRuntimeMetadata());
const reminder = (entries: unknown[]) => RR.buildRuntimeModeReminderBody(entries, "build", true);
const full = reminder([user("p")]);
out("reminder full", full);
out("reminder exit", RR.buildPlanModeExitReminderBody());
const seq: unknown[] = [];
const fired: (string | null)[] = [];
for (let turn = 1; turn <= 12; turn++) {
  seq.push(user(`p${turn}`));
  for (let step = 0; step < 2; step++) {
    const body = reminder(seq);
    fired.push(body === null ? null : body === full ? `t${turn}s${step}:full` : `t${turn}s${step}:sparse`);
    if (body) seq.push(MH.systemReminderAttachmentEntry("runtime_mode", body));
    seq.push(MH.createRuntimeAssistantEntry("a"));
  }
}
out("reminder schedule", fired.filter((item) => item !== null));
out("reminder off", RR.buildRuntimeModeReminderBody([user("p")], "build", false));
out("reminder legacy plan mode", RR.buildRuntimeModeReminderBody([user("p")], "plan") === full);
for (const mcs of [false, true]) {
  const step1 = buildProviderRequestMessages({ entries: [user("earlier"), MH.createRuntimeAssistantEntry("ok"), user("plan it"), MH.systemReminderAttachmentEntry("runtime_mode", "BODY")], useMidConversationSystem: mcs });
  out(`projection step1 mcs=${mcs}`, step1.messages);
  const exit = buildProviderRequestMessages({ entries: [user("go"), MH.createRuntimeAssistantEntry("", [{ id: "c1", name: "ExitPlanMode", input: { plan: "x" } }]), MH.createRuntimeToolResultEntry("c1", "ExitPlanMode", "approved", false), MH.systemReminderAttachmentEntry("plan_mode_exit", "EXIT")], useMidConversationSystem: mcs });
  out(`projection exit mcs=${mcs}`, exit.messages);
}

// I2. Exact pins of the long reminder (length and FNV-1a over UTF-16 units) and the TodoWrite
// reminder: its schedule over 25 steps of one turn with a TodoWrite call at step 3, its text,
// and its projection.
const fnv = (text: string) => { let hash = 0x811c9dc5; for (let i = 0; i < text.length; i++) { hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193) >>> 0; } return [text.length, hash]; };
out("reminder full fnv", fnv(full as string));
const todoSeq: unknown[] = [user("p")];
const todoFired: number[] = [];
for (let step = 1; step <= 25; step++) {
  if (RR.shouldBuildTodoReminder(todoSeq)) { todoFired.push(step); todoSeq.push(MH.systemReminderAttachmentEntry("todo_reminder", "T")); }
  todoSeq.push(MH.createRuntimeAssistantEntry("a", step === 3 ? [{ id: `c${step}`, name: "TodoWrite", input: {} }] : []));
}
out("todo reminder schedule", todoFired);
out("todo reminder with list", RR.buildTodoReminderBody([{ content: "ship", status: "in_progress", priority: "high" }]));
out("todo reminder empty fnv", fnv(RR.buildTodoReminderBody([])));
out("projection todo reminder step1", buildProviderRequestMessages({ entries: [user("go"), MH.systemReminderAttachmentEntry("plan_mode_exit", "EXIT"), MH.systemReminderAttachmentEntry("runtime_mode", "BODY"), MH.systemReminderAttachmentEntry("todo_reminder", "TODO")], useMidConversationSystem: false }).messages);
out("projection reminders after tools", buildProviderRequestMessages({ entries: [user("go"), MH.systemReminderAttachmentEntry("runtime_mode", "BODY"), MH.createRuntimeAssistantEntry("", [{ id: "c1", name: "Read", input: {} }]), MH.createRuntimeToolResultEntry("c1", "Read", "r", false), MH.systemReminderAttachmentEntry("todo_reminder", "TODO")], useMidConversationSystem: false }).messages);

// J. Permission decisions of the five tools in every mode.
const service = new PermissionService();
const calls: [string, unknown, unknown][] = [["TodoRead", {}, todoReadToolEntry], ["TodoWrite", { todos }, todoWriteToolEntry], ["AskUserQuestion", { questions }, askUserQuestionToolEntry], ["EnterPlanMode", {}, enterPlanModeToolEntry], ["ExitPlanMode", { plan: "x" }, exitPlanModeToolEntry]];
for (const [m, pe] of [["build", undefined], ["build", true], ["plan", undefined], ["guarded", undefined], ["guarded", true], ["yolo", undefined], ["edit", undefined]] as const) {
  for (const [toolName, toolInput, entry] of calls) {
    const decision = service.checkPermission({ toolName, input: toolInput, riskLevel: (entry as { metadata: { riskLevel: string } }).metadata.riskLevel, mode: m, planEnabled: pe, workingDirectory: "/w" }, resolveRuntimePermissionCapability(entry, toolInput, { mode: m }), null);
    out(`decide ${m}${pe ? "+plan" : ""} ${toolName}`, [decision.decision, decision.ruleId, decision.reason, decision.approvalMode ?? null]);
  }
}

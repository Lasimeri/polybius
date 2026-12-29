// The cases of script_workflow_runtime_probe.mjs; its head says what the members mean.
const agent = (prompt, opts, more) => ({ type: "agent", payload: { prompt, callPath: `root/${prompt}`, ...(opts ? { opts } : {}), ...more } });
const run = (more) => ({ method: "run", argument: { scriptPath: "/work/demo.js", ...more?.argument }, options: {}, steps: [], ends: { value: 7 }, ...more, ...(more?.argument ? { argument: { scriptPath: "/work/demo.js", ...more.argument } } : {}) });
const one = (steps, more, input) => ({ ops: [run({ steps, ...more })], ...input });
const ask = (request, input, more) => one([{ request }], more, input);
const stats = (agentCalls, total) => ({ agentCalls, cachedAgentCalls: 0, failedAgentCalls: 0, toolCalls: 0, tokens: { cacheRead: 0, cacheWrite: 0, input: 0, output: 0, reasoning: 0, total } });
const record = (id, more) => ({ budgetSpent: 0, createdAt: 1, cwd: "/work/project", id, kind: "script", name: "Demo", scriptHash: "aa", scriptPath: "/work/demo.js", status: "completed", updatedAt: 1, ...more });
const activity = (id, runId, more) => ({ attempt: 1, callIndex: 1, callPath: "root/a", createdAt: 1, id, inputHash: "bb", runId, status: "completed", type: "agent", updatedAt: 1, ...more });
const assistant = (tokens) => ({ info: { role: "assistant", tokens: { cache: { read: 1, write: 2 }, input: 10, output: 20, reasoning: 3, ...tokens } }, parts: [{ type: "tool" }, { type: "text" }] });
const list = (method, argument) => ({ method, ...(argument ? { argument } : {}) });
const EVERY = {
  agentType: "reviewer", instructions: "Be short", label: "Review it", maxTurns: 3, model: "p/m", phase: "Check",
  schema: { type: "object" }, skills: ["one"], systemPrompt: "You review", timeoutMs: 60000, tools: ["Grep"],
};

export const CASES = [
  ["plain", ask(agent("a"), { messages: [assistant()] })],
  ["a request with everything", ask(agent("a", EVERY), { agents: { a: { response: '{"ok":true}', selection: { providerId: "p", modelId: "m" }, events: 2 } } }, { options: { onEvent: true, signal: true } })],
  ["the phase beside the options", ask(agent("a", undefined, { phase: "Beside" }))],
  ["the phase of the options wins", ask(agent("a", { phase: "Inner" }, { phase: "Beside" }))],
  ["a request without a path", ask({ type: "agent", payload: { prompt: "a" } })],
  ["an answer that is no JSON", ask(agent("a", { schema: { type: "object" } }), { agents: { a: { response: "no" } } })],
  ["an empty answer", ask(agent("a"), { agents: { a: { response: "" } } })],
  ["tokens with a total", ask(agent("a"), { messages: [assistant({ total: 100 }), assistant()] })],
  ["isolation in a worktree", ask(agent("a", { isolation: "worktree" }))],
  ["a builder that fails", ask(agent("a"), { agents: { a: { buildThrows: "no such model" } } })],
  ["a session that cannot be persisted", ask(agent("a"), { agents: { a: { persistThrows: "no session" } } })],
  ["a turn that fails", ask(agent("a"), { agents: { a: { throws: "the turn failed" } } }, { options: { onEvent: true } })],
  ["a payload that is no object", ask({ type: "agent", payload: 3 })],
  ["a payload without a prompt", ask({ type: "agent", payload: {} })],
  ["a payload with an unknown option", ask(agent("a", { colour: "red" }))],
  ["a payload with a timeout of 0", ask(agent("a", { timeoutMs: 0 }))],
  ["a request without a payload", ask({ type: "agent" })],
  ["a workflow in the workflow", ask({ type: "workflow", payload: { name: "Other" } })],
  ["an unknown request", ask({ type: "other", payload: {} })],
  ["events", one([
    { event: { type: "phase", payload: { title: "First" } } }, { event: { type: "phase", payload: { title: 3 } } },
    { event: { type: "phase", payload: [] } }, { event: { type: "phase", payload: { title: "" } } },
    { event: { type: "log", payload: { message: "hello" } } }, { event: { type: "log", payload: null } }, { event: { type: "log" } },
  ])],
  ["a script that fails", one([], { ends: { error: "the script failed" } })],
  ["a script without a value", one([], { ends: {} })],
  ["a script whose value is null", one([], { ends: { value: null } })],
  ["arguments", one([], { argument: { args: { b: 1, a: [2] } } })],
  ["arguments that are null", one([], { argument: { args: null } })],
  ["a run id", one([], { argument: { runId: "wf_mine" } })],
  ["options with a trace", ask(agent("a"), {}, { options: { trace: "trace_options", signal: true } })],
  ["no options", { ops: [{ method: "run", argument: { scriptPath: "/work/demo.js" }, steps: [{ request: agent("a") }], ends: { value: 7 } }] }],
  ["a boundary that throws", one([], {}, { boundaryThrows: "not now" })],
  ["a script that cannot be read", one([], { script: { throws: "no such script" } })],
  ["a parent that cannot be persisted", one([], {}, { parentThrows: "no parent" })],
  ["a store without workflows", one([], {}, { store: "none" })],
  ["the first event cannot be stored", one([], {}, { fails: [["appendScriptWorkflowEvent", 1]] })],
  ["the running state cannot be stored", one([], {}, { fails: [["updateScriptWorkflowRun", 1]] })],
  ["the completed state cannot be stored", one([], {}, { fails: [["updateScriptWorkflowRun", 2]] })],
  ["the completed event cannot be stored", one([], {}, { fails: [["appendScriptWorkflowEvent", 2]] })],
  ["the failed state cannot be stored", one([], { ends: { error: "the script failed" } }, { fails: [["updateScriptWorkflowRun", 2]] })],
  ["the activity's end cannot be stored", ask(agent("a"), { fails: [["updateScriptWorkflowActivity", 2]] })],
  ["the task link cannot be stored", ask(agent("a"), { fails: [["createSessionTaskLink", 1]] })],
  ["the activity's failure cannot be stored", ask(agent("a"), { agents: { a: { throws: "the turn failed" } }, fails: [["updateScriptWorkflowActivity", 2]] })],
  ["a cached answer", ask(agent("a"), { seed: { cached: { "root/a": activity("activity_old", "wf_old", { result: { value: 5 } }) } } })],
  ["a cached answer that is null", ask(agent("a"), { seed: { cached: { "root/a": activity("activity_old", "wf_old", { result: null }) } } })],
  ["a cached answer that is empty", ask(agent("a"), { seed: { cached: { "root/a": activity("activity_old", "wf_old", { result: {} }) } } })],
  ["the index goes on over two runs", { ops: [run({ steps: [{ request: agent("a") }] }), run({ steps: [{ request: agent("b") }] })] }],
  ["validate sets the index back", { ops: [run({ steps: [{ request: agent("a") }] }), list("validate", { scriptPath: "/work/demo.js" }), run({ steps: [{ request: agent("b") }] })] }],
  ["a worktree counts for the index", one([{ request: agent("a", { isolation: "worktree" }) }, { request: { type: "agent", payload: { prompt: "b" } } }])],
  ["validate", { ops: [list("validate", { scriptPath: "/work/demo.js" })] }],
  ["validate without a store of workflows", { store: "none", ops: [list("validate", { scriptPath: "/work/demo.js" })] }],
  ["list", { seed: { runs: [record("wf_1"), record("wf_2", { status: "failed" })] }, ops: [list("list"), list("list", { limit: 1 }), list("list", { limit: 0 })] }],
  ["list without a store of workflows", { store: "none", ops: [list("list")] }],
  ["status", { seed: { runs: [record("wf_1", { stats: stats(1, 9) }), record("wf_2")], activities: [activity("activity_1", "wf_1")] }, ops: [list("status"), list("status", { runId: "wf_2" }), list("status", { runId: "" }), list("status", { runId: "wf_3" })] }],
  ["status of nothing", { ops: [list("status")] }],
  ["resume", { seed: { runs: [record("wf_1", { args: { a: 1 }, budgetTotal: 500, budgetSpent: 40, stats: stats(2, 40) })] }, messages: [assistant()], ops: [{ method: "resume", argument: { runId: "wf_1" }, options: {}, steps: [{ request: agent("a") }], ends: { value: 1 } }] }],
  ["resume of no run", { ops: [{ method: "resume", argument: { runId: "wf_1" } }] }],
  ["resume without a script", { seed: { runs: [record("wf_1", { scriptPath: undefined })] }, ops: [{ method: "resume", argument: { runId: "wf_1" } }] }],
  ["run with a run to resume that is not there", one([], { argument: { resumeFromRunId: "wf_9" } })],
  // DIFFERENCES that the port makes on purpose (the coordinator's rulings R1 to R4 of run 65).
  ["R1: two agents that end together", one([{ together: [agent("a"), agent("b")] }], {}, { messages: [assistant()] })],
  ["R2: a waiter that is cancelled", one([{ open: agent("a") }, { open: agent("b") }, { cancel: true }], { options: { signal: true } }, { concurrency: 1, agents: { a: { untilCancelled: true } } })],
  ["R3: cancelled before the run", one([{ cancel: true }], { options: { signal: "cancelled" } })],
  ["R4: an agent that is not awaited", one([{ open: agent("a") }], {}, { agents: { a: { waits: true } } })],
  ["R4: a cancel while an agent runs", one([{ open: agent("a") }, { cancel: true }], { options: { signal: true } }, { agents: { a: { untilCancelled: true } } })],
];

// Lane t8, fourth brief addendum: subagent/tool-event-mirror.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const M = await import(`${R}/core/src/subagent/tool-event-mirror.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const strip = (event: any) => event === undefined ? null : { sessionId: event.sessionId, turnId: event.turnId ?? null, type: event.type, traceId: event.traceId, payload: event.payload };
const ev = (type: string, payload: unknown, turnId?: string) => ({ id: "e", sessionId: "child", turnId, type, timestamp: 1, traceId: "tr-1", sequenceNumber: 3, payload });
const ctx = (background: boolean, map?: Map<string, string>) => ({ agentId: "ag", agentType: "explore", childSessionId: "child", description: "Look", parentSessionId: "parent", parentToolCallId: "call-p", parentTurnId: "turn-p", background, toolNameByChildToolCallId: map });

const map = new Map<string, string>();
out("scheduled", strip(M.mirrorSubagentToolEvent(ev("tool_call_scheduled", { toolCallId: "c1", toolName: "Read", dependencies: ["c0", 3, "c2"], schedule: { mode: "x", executionOrder: ["c1", 5, "c0"], parallelGroups: [["c1", 2], "keep", ["c0"]] }, agentId: "old", background: false, extra: 1 }), ctx(true, map))));
out("map_after", [...map.entries()]);
out("started_from_map", strip(M.mirrorSubagentToolEvent(ev("tool_call_started", { toolCallId: "c1" }), ctx(false, map))));
out("result_no_name", strip(M.mirrorSubagentToolEvent(ev("tool_call_result", { toolCallId: "c9", schedule: {}, dependencies: "no" }), ctx(false))));
out("no_id", strip(M.mirrorSubagentToolEvent(ev("tool_call_error", { toolName: "x" }), ctx(false))));
out("non_object", strip(M.mirrorSubagentToolEvent(ev("tool_call_error", ["a"]), ctx(false))));
out("other_type", strip(M.mirrorSubagentToolEvent(ev("turn_started", { toolCallId: "c1" }), ctx(false))));
out("perm_req", strip(M.mirrorSubagentToolEvent(ev("permission_requested", { toolCallId: "c2", toolName: "Bash", requestId: "r" }, "turn-c"), ctx(true, map))));
out("perm_res", strip(M.mirrorSubagentToolEvent(ev("permission_resolved", { toolCallId: "c1", decision: "allow" }), ctx(false, map))));
out("map_end", [...map.entries()]);
out("inter_req", strip(M.mirrorSubagentInteractionEvent(ev("permission_requested", { toolCallId: "c3", requestId: "r" }), { agentId: "ag", agentType: "explore", childSessionId: "child", description: "Look", parentSessionId: "parent" })));
out("inter_tool", strip(M.mirrorSubagentInteractionEvent(ev("tool_call_started", { toolCallId: "c3" }), ctx(false))));
out("inter_denied", strip(M.mirrorSubagentInteractionEvent(ev("permission_denied", { toolCallId: "c4", toolName: "Edit" }), ctx(true))));

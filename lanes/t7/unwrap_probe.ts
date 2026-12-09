// What the original's validation, approval-gate and permission-input-adjustments answer.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/unwrap_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const V = await import(`${C}/core/src/tool/executor/validation.ts`);
const { resolveToolApproval } = await import(`${C}/core/src/tool/executor/approval-gate.ts`);
const { applyPermissionInputAdjustments } = await import(`${C}/core/src/tool/executor/permission-input-adjustments.ts`);
const { z } = await import("zod");

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const schema = {
  additionalProperties: false,
  properties: { value: { type: "string" } },
  required: ["value"],
  type: "object",
};
const entry: any = { inputSchema: schema, outputSchema: schema, metadata: { name: "v" } };
const err = (e: any) => (e ? { message: e.message, type: e.type, recoverable: e.recoverable, context: e.context } : null);

show("input ok", err(V.validateInput({ value: "a" }, entry)));
show("input bad", err(V.validateInput({}, entry)));
show("initial bad", err(V.validateInitialModelToolInput({}, entry)));
show("initial ok", err(V.validateInitialModelToolInput({ value: "a" }, entry)));
try { V.validateOutput({ value: 1 }, entry); show("output bad", null); } catch (e) { show("output bad", err(e)); }
try { V.validateOutput({ value: "a" }, entry); show("output ok", null); } catch (e) { show("output ok", err(e)); }
const zentry = { ...entry, runtimeOutputSchema: z.object({ value: z.string() }) };
try { V.validateOutput({ value: 1 }, zentry); show("runtime bad", null); } catch (e) { show("runtime bad", err(e)); }
try { V.validateOutput({ value: "a", extra: 1 }, zentry); show("runtime ok", null); } catch (e) { show("runtime ok", err(e)); }

const logs: unknown[] = [];
const logger = { warn: (m: string, c: unknown) => logs.push(["warn", m, c]), info: (m: string, c: unknown) => logs.push(["info", m, c]) };
const deps: any = { logger, getWorkingDirectory: () => "/w", sessionId: "s" };
const call = { id: "c1", name: "v", input: {} };
const trace = { traceId: "t", spanId: "p" };
const display = { kind: "text", text: "preview" };
show("approval none", resolveToolApproval(deps, call, entry, {}, trace));
show("approval none no", resolveToolApproval(deps, call, { ...entry, permission: { askOptions: { allowAlways: false } } }, {}, trace));
show("approval none session", resolveToolApproval(deps, call, { ...entry, permission: { askOptions: { allowAlways: "session" } } }, {}, trace));
show("approval proceed", resolveToolApproval(deps, call, { ...entry, permission: { askOptions: { allowAlways: false } }, prepareApproval: () => ({ gate: "proceed" }) }, {}, trace));
show("approval ask", resolveToolApproval(deps, call, { ...entry, permission: { askOptions: { allowAlways: "session" } }, prepareApproval: () => ({ gate: "ask", display }) }, {}, trace));
show("approval throw", resolveToolApproval(deps, call, { ...entry, permission: { askOptions: { allowAlways: false } }, prepareApproval: () => { throw new Error("boom"); } }, {}, trace));
show("approval logs", logs.splice(0));

const base = { deps, toolCall: call, executionInput: { a: 1 }, traceContext: trace };
show("adjust none", applyPermissionInputAdjustments({ ...base, entry }));
show("adjust empty", applyPermissionInputAdjustments({ ...base, entry, adjustments: {} }));
show("adjust no applier", applyPermissionInputAdjustments({ ...base, entry, adjustments: { b: 2 } }));
show("adjust applied", applyPermissionInputAdjustments({ ...base, entry: { ...entry, applyInputAdjustments: (input: any, adj: any, ctx: any) => ({ input: { ...input, ...adj, cwd: ctx.workingDirectory }, applied: { b: 2 } }) }, adjustments: { b: 2 } }));
show("adjust logs", logs.splice(0));

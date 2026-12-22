// handlers/cron.ts.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/cron_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const cron = await import(`${C}/core/src/tool/handlers/cron.ts`);

// Non-ASCII as Rust escapes, so the Rust text can be compared line by line.
const esc = (s: string) => s.replace(/[^\x20-\x7e]/gu, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const show = (label: string, value: unknown) => console.log(`${label}\t${esc(JSON.stringify(value ?? null))}`);

for (const e of [cron.cronCreateToolEntry, cron.cronListToolEntry, cron.cronUpdateToolEntry, cron.cronDeleteToolEntry]) {
  show(`meta:${e.metadata.name}`, e.metadata);
  show(`perm:${e.metadata.name}`, e.permission);
}
const automation = {
  automationId: "a1", title: "every 20 minutes", cronExpr: "*/20 * * * *", prompt: "check", enabled: true,
  lifecycleStatus: "active", runCount: 0, recurring: true,
  modelSelection: { providerId: "p", modelId: "m" },
};
const seen: unknown[] = [];
const port = {
  create: async (input: unknown, ctx: unknown) => { seen.push(["create", input, ctx]); return automation; },
  list: async () => [automation],
  update: async (input: unknown) => { seen.push(["update", input]); return automation; },
  delete: async (input: { id: string }) => input.id === "a1",
};
const ctx = { toolCallId: "c", sessionId: "s", automationPort: port };
const err = async (f: () => Promise<unknown>) => { try { return await f(); } catch (e: any) { return { type: e.type, code: e.code, message: e.message, context: e.context, recoverable: e.recoverable, retryable: e.retryable }; } };
show("create", await cron.cronCreateHandler({ title: "t", cron: "*/20 * * * *", prompt: "check" }, ctx));
show("createModel", await cron.cronCreateHandler({ title: "t", cron: "*/20 * * * *", prompt: "check" }, { ...ctx, model: { providerId: "p", modelId: "m" } }));
show("list", await cron.cronListHandler({}, ctx));
show("update", await cron.cronUpdateHandler({ id: "a1", title: "t2" }, ctx));
show("delete", await cron.cronDeleteHandler({ id: "a1" }, ctx));
show("deleteMissing", await cron.cronDeleteHandler({ id: "zz" }, ctx));
show("seen", seen);
show("autoTurn", await err(() => cron.cronCreateHandler({}, { ...ctx, automationTurn: true })));
show("noPort", await err(() => cron.cronListHandler({}, { toolCallId: "c" })));

// Lane t8, fourth brief step 1: memory/directory.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const D = await import(`${R}/core/src/memory/directory.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const calls: unknown[] = [];
const logger = { debug: (message: string, context: unknown) => calls.push([message, context]) };
const ok = { createDirectory: async (request: unknown) => (calls.push(["create", request]), { path: "x" }) };
const failing = { createDirectory: async () => { throw new Error("unused"); } };
await D.ensureMemoryDirectoryExists(ok, "/r/mem", undefined, logger);
out("ok", calls.splice(0));
await D.ensureMemoryDirectoryExists(failing, "/r/mem", undefined, logger);
out("fail", calls.splice(0));
await D.ensureMemoryDirectoryExists(failing, "/r/mem", { traceId: "t1", spanId: "s1" }, logger);
out("fail_trace", calls.splice(0));
await D.ensureMemoryDirectoryExists(failing, "/r/mem");
out("fail_nologger", "resolved");

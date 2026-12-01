// Lane t3, eleventh brief, R20 item 7: what the original stores as the project's mode after the
// TUI's mode switch (session-facade.ts `setMode` -> `saveProjectPermissionMode({ mode:
// runtime.getMode() })`) and in which mode a second app on the same database and directory starts
// (create-app.ts reads `readProjectPermissionMode` when the start configuration names no mode).
// The real bootstrap app over a REAL FILE DATABASE in a fresh scratch directory.
// Run: HOME=$PWD/lanes/t3/scratch/mode-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t3/project_mode_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const home = process.env.HOME ?? "";
if (!home.includes("/lanes/t3/scratch/") || !homedir().includes("/lanes/t3/scratch/")) {
  throw new Error("HOME must be a scratch directory under lanes/t3/scratch");
}
mkdirSync(home, { recursive: true });
const root = `${process.cwd()}/lanes/t3/scratch/project-mode/${Date.now()}`;
const dir = `${root}/project`;
mkdirSync(dir, { recursive: true });
mkdirSync(`${root}/db`, { recursive: true });
const dbPath = `${root}/db/db.sqlite`;
const store = await storage.SqliteSessionStore.openStartup({ dbPath });
const db = new Database(dbPath, { readonly: true });
const row = () =>
  JSON.stringify(
    db.query("select scope, namespace, key, value from local_setting where key = 'mode'").all(),
  ).split(root).join("<ROOT>");
const generate = async () => ({ finishReason: "stop", text: "ok", usage: { inputTokens: 1, outputTokens: 1 } });
const make = async (name: string, mode?: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir, ...(mode ? { mode } : {}) },
    sessionId: createSessionId(name),
  })) as Record<string, (...args: never[]) => Promise<unknown>> & {
    runtime: { getMode(): string; getPlanEnabled(): boolean };
  };
const state = (app: { runtime: { getMode(): string; getPlanEnabled(): boolean } }) =>
  `${app.runtime.getMode()}|plan=${app.runtime.getPlanEnabled()}`;

const a = await make("project-mode-a");
console.log("start.empty", state(a), row());
for (const next of ["plan", "build", "guarded", "plan", "yolo", "edit"]) {
  const result = await a.setMode(next as never);
  console.log(`set.${next}`, JSON.stringify(result), state(a), row());
}
// The project's last mode is now edit; a second app without a start mode takes it.
const b = await make("project-mode-b");
console.log("second.start", state(b));
await a.setMode("guarded" as never);
const c = await make("project-mode-c");
console.log("third.start.after.guarded", state(c));
const d = await make("project-mode-d", "build");
console.log("fourth.start.with.mode.build", state(d), row());

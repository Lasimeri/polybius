// Lane t18 run 12 item 1: the environment part of the original's first MAIN request for a
// project that is a git repository (fixed identity and dates, one commit, one untracked file)
// and for one that is not. Real registry (user file provider `local`) and real app against a
// scripted server on 127.0.0.1. Printed: for each case, every message (role, index) and the
// lines of its text from the first line that mentions git or the environment to the end.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/env_facts_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir, release } from "node:os";
import { spawnSync } from "node:child_process";
// The record: the project's directory is <DIR> and the kernel release KERNEL in it.
const record = `${process.cwd()}/lanes/t18/env_facts_probe.out`;
const lines: string[] = [];
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const home = process.env.HOME as string;
// The scratch directory lies inside the port's own repository: the ceiling makes PLAIN a
// directory outside every repository for git (and for the original's git calls).
process.env.GIT_CEILING_DIRECTORIES = scratch.replace(/\/$/, "");

const bodies: Record<string, unknown>[] = [];
const sse = (text: string) =>
  [
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta: { role: "assistant", content: text }, finish_reason: null }] },
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } },
  ].map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n";
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    if (req.method === "GET") {
      return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
    }
    const body = (await req.json()) as Record<string, unknown>;
    bodies.push(body);
    return new Response(sse("Answer."), { headers: { "content-type": "text/event-stream" } });
  },
});
const base = `http://127.0.0.1:${server.port}/v1`;
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const gitEnv = {
  ...process.env,
  HOME: home,
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_AUTHOR_NAME: "Probe User",
  GIT_AUTHOR_EMAIL: "probe@example.invalid",
  GIT_COMMITTER_NAME: "Probe User",
  GIT_COMMITTER_EMAIL: "probe@example.invalid",
  GIT_AUTHOR_DATE: "2026-01-02T03:04:05Z",
  GIT_COMMITTER_DATE: "2026-01-02T03:04:05Z",
};
const git = (cwd: string, ...args: string[]) => {
  const r = spawnSync("git", args, { cwd, env: gitEnv, encoding: "utf8" });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr}`);
};

for (const kase of ["GIT", "PLAIN"]) {
  const dir = `${scratch}env-facts-${kase}-${Date.now()}`;
  const project = `${dir}/project`;
  mkdirSync(project, { recursive: true });
  if (kase === "GIT") {
    git(project, "init", "-q", "-b", "main");
    git(project, "config", "user.name", "Probe User");
    writeFileSync(`${project}/a.txt`, "a\n");
    git(project, "add", "a.txt");
    git(project, "commit", "-q", "-m", "first commit");
    writeFileSync(`${project}/b.txt`, "b\n");
  }
  const env: Record<string, string> = {
    HOME: home,
    ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
    ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
    ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  };
  const userFile = `${dir}/user/config.json`;
  mkdirSync(`${dir}/user`, { recursive: true });
  writeFileSync(userFile, JSON.stringify({
    provider: { local: { kind: "openai-compatible", options: { baseURL: base, apiKey: "k-test" }, models: { m: {} } } },
    model: "local/m",
  }));
  const registry: any = await startProcessProviderRegistryRuntime(env, { standalone: { legacyCliUserConfigFilePath: userFile } } as never);
  const before = bodies.length;
  try {
    const app = await createZCodeApp({
      modelSelectionMode: "cli-default",
      env,
      providerRegistry: registry.runtime.registryService,
      configuredDefaultModelSelection: registry.configuredDefaultModelSelection,
      eventStore: createInMemorySessionEventStore(),
      permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
      runtimeConfig: { workingDirectory: project },
      sessionId: createSessionId(`env-facts-${kase}`),
      skipUserConfig: true,
    } as never);
    await (app as any).submitPrompt("Say hi.", { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) });
    await new Promise((r) => setTimeout(r, 500));
    await (app as any).close?.();
  } catch (error) {
    lines.push(`${kase} app failed ${String(error).slice(0, 300)}`);
  }
  const body = bodies.slice(before).find((b) => JSON.stringify(b).includes("Say hi."));
  const messages = (body?.messages ?? []) as { role: string; content: unknown }[];
  messages.forEach((m, i) => {
    // Masked before anything is measured: the lengths and places depend on no fact of the machine.
    const text = (typeof m.content === "string" ? m.content : JSON.stringify(m.content)).split(dir).join("<DIR>").split(release()).join("KERNEL");
    const env = text.indexOf("# Environment");
    const snap = text.indexOf("gitStatus:");
    if (env < 0 && snap < 0) return;
    lines.push(`${kase} MESSAGE ${i} ${m.role} length ${text.length} env@${env} gitStatus@${snap}`);
    const show = (from: number, to: number) => lines.push(`${kase} ${JSON.stringify(text.slice(from, to))}`);
    if (env >= 0) show(env, text.indexOf("# Context management"));
    if (snap >= 0) show(snap - 4, text.length);
  });
  registry.dispose?.();
}
server.stop(true);
writeFileSync(record, `${lines.join("\n")}\n`);
console.log(`env_facts_probe: ${lines.length} lines, kernel release ${lines.filter((line) => line.includes(release())).length}`);
process.exit(0);

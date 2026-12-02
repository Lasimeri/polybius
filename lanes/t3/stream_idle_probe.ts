// Lane t3, BRIEF-21 part 2 (R-CFG-9): what the ORIGINAL command line program does when the model
// stream stalls and the user file sets `modelStream.idleTimeoutMs`. A stand-in OpenAI-compatible
// server on 127.0.0.1 (in this process) answers every chat request with the SSE headers, one
// role delta, then nothing (the connection stays open). The original runs `--prompt hi` in a
// fresh scratch HOME per case (cli/src/main.ts through lanes/t4/cli_main_probe.ts, netjail kept).
// Printed: per request its arrival time since the start, the exit status, the elapsed time and
// what the program printed (scratch paths masked).
// Run: env -i HOME=$PWD/lanes/t3/scratch/idle-home PATH=$PATH TERM=dumb \
//   ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/stream_idle_probe.ts [case ...]
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const scratch = `${process.cwd()}/lanes/t3/scratch`;
const home0 = process.env.HOME ?? "";
if (!home0.startsWith(`${scratch}/`) || homedir() !== home0) {
  console.log(`REFUSED: HOME must be under ${scratch}`);
  process.exit(2);
}
const stamp = `${Date.now()}`;
const root = `${scratch}/idle/${stamp}`;
mkdirSync(root, { recursive: true });
const mask = (s: string) => s.split(root).join("<ROOT>").split(scratch).join("<SCRATCH>");

let t0 = Date.now();
const arrivals: number[] = [];
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  idleTimeout: 0,
  fetch(req) {
    const url = new URL(req.url);
    if (url.pathname.endsWith("/models")) return Response.json({ data: [{ id: "m1" }] });
    arrivals.push(Date.now() - t0);
    const stream = new ReadableStream({
      start(controller) {
        const chunk = { id: "c1", object: "chat.completion.chunk", created: 1, model: "m1", choices: [{ index: 0, delta: { role: "assistant", content: "" }, finish_reason: null }] };
        controller.enqueue(new TextEncoder().encode(`data: ${JSON.stringify(chunk)}\n\n`));
        // Nothing more: the stream stalls until the client gives up.
      },
    });
    return new Response(stream, { headers: { "content-type": "text/event-stream", "cache-control": "no-cache" } });
  },
});
const baseURL = `http://127.0.0.1:${server.port}/v1`;
const provider = { local: { kind: "openai-compatible", options: { baseURL, apiKey: "placeholder-key" }, models: { m1: { limit: { context: 32768, output: 4096 } } } } };
// Run 1 (idle-1000, default retries) showed the original retrying: requests at 1104, 3646, 36932
// and 104181 ms, the idle window growing by 30 s per retry (10 retries by default), still running
// when killed at 150 s. The final error is pinned with the original's own retry variable.
const cases: Array<{ name: string; config: unknown; limitMs: number; env?: Record<string, string> }> = [
  { name: "idle-1000", config: { provider, model: "local/m1", modelStream: { idleTimeoutMs: 1000 } }, limitMs: 150_000 },
  { name: "idle-1000-r0", config: { provider, model: "local/m1", modelStream: { idleTimeoutMs: 1000 } }, limitMs: 60_000, env: { ZCODE_MODEL_RETRY_MAX_RETRIES: "0" } },
  { name: "idle-1500-r0", config: { provider, model: "local/m1", modelStream: { idleTimeoutMs: 1500 } }, limitMs: 60_000, env: { ZCODE_MODEL_RETRY_MAX_RETRIES: "0" } },
  { name: "idle-1000-r1", config: { provider, model: "local/m1", modelStream: { idleTimeoutMs: 1000 } }, limitMs: 90_000, env: { ZCODE_MODEL_RETRY_MAX_RETRIES: "1" } },
];
const wanted = process.argv.slice(2);
const passEnv = Object.fromEntries(
  ["LD_PRELOAD", "ZCODE_NETJAIL_HOSTS", "ZCODE_NETJAIL_LOG", "TMPDIR", "NODE_PATH", "PATH"].flatMap((k) =>
    process.env[k] ? [[k, process.env[k]!]] : [],
  ),
);
for (const c of cases) {
  if (wanted.length > 0 && !wanted.includes(c.name)) continue;
  const home = `${root}/${c.name}/home`;
  const ws = `${root}/${c.name}/ws`;
  mkdirSync(`${ws}/.git`, { recursive: true });
  mkdirSync(home, { recursive: true });
  const env = { ...passEnv, HOME: home, TERM: "dumb", ...(c.env ?? {}) };
  // The data root is initialized first (as lanes/t4/model_e2e_probe.ts): a ~/.zcodium without
  // its marker would be moved aside. This happens in the scratch HOME only.
  const v = Bun.spawn([process.execPath, "--preload", "./lanes/t3/sea_stub.ts", "lanes/t3/cli_main_probe.ts", "--version"], { cwd: process.cwd(), env, stdout: "pipe", stderr: "pipe" });
  await v.exited;
  mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
  writeFileSync(`${home}/.zcodium/cli/config.json`, `${JSON.stringify(c.config, null, 2)}\n`);
  arrivals.length = 0;
  t0 = Date.now();
  const child = Bun.spawn([process.execPath, "--preload", "./lanes/t3/sea_stub.ts", "lanes/t3/cli_main_probe.ts", "--cwd", ws, "--prompt", "hi"], { cwd: process.cwd(), env, stdout: "pipe", stderr: "pipe" });
  let killed = false;
  const timer = setTimeout(() => {
    killed = true;
    child.kill();
  }, c.limitMs);
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const code = await child.exited;
  const elapsed = Date.now() - t0;
  clearTimeout(timer);
  console.log(`${c.name}.requests\t${JSON.stringify(arrivals)}`);
  console.log(`${c.name}.exit\t${code}\tkilled ${killed}\telapsed ${elapsed}`);
  console.log(`${c.name}.stdout\t${JSON.stringify(mask(stdout)).slice(0, 3000)}`);
  console.log(`${c.name}.stderr\t${JSON.stringify(mask(stderr)).slice(0, 3000)}`);
}
server.stop(true);

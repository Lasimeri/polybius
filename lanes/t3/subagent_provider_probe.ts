// Lane t3, BRIEF-22 part 3 (R-CFG-12): what the ORIGINAL command line program does when an agent
// profile names a `provider/model` (and a `thoughtLevel`). Runs `zcode --prompt "Use <type>."`
// (cli/src/main.ts of the reference build) once per profile in a scratch HOME whose user file
// declares two openai-compatible providers on a scripted stand-in server (127.0.0.1 only):
// `main` (the parent's model p1, path /main/v1) and `local` (the llama example's m1 and m2,
// path /local/v1). The stand-in answers the parent's first request with an Agent call for the
// profile, a child's request (it offers RespondToCoordinator) with a text, and the parent's next
// request with a text; it records each request's path, model, body fields besides messages and
// tools, and the tool result the parent's model received.
// Run (HOME a scratch directory; the probe works in lanes/t3/scratch/subagent-provider):
//   env -i HOME=$PWD/lanes/t3/scratch/subagent-provider/home PATH=$PATH TERM=dumb \
//     ./x js lanes/t3/subagent_provider_probe.ts [type ...]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const here = import.meta.dir;
const scratch = `${here}/scratch/`;
const refuse = (why: string): never => {
  console.log(`REFUSED: ${why}`);
  process.exit(2);
};
// `./x js` starts in the repository root: the probe moves into its scratch directory itself, so
// that nothing it or the original writes lands outside lanes/t3/scratch.
mkdirSync(`${scratch}subagent-provider`, { recursive: true });
process.chdir(`${scratch}subagent-provider`);
if (!`${process.cwd()}/`.startsWith(scratch)) refuse(`the working directory must be under ${scratch}`);
const home = process.env.HOME ?? "";
if (!home.startsWith(scratch) || homedir() !== home) refuse("HOME must be a directory under lanes/t3/scratch");
const uid = String(process.getuid?.() ?? -1);
const realHome =
  readFileSync("/etc/passwd", "utf8")
    .split("\n")
    .map((line) => line.split(":"))
    .find((fields) => fields[2] === uid)?.[5] ?? "";
if (realHome.length < 2) refuse("the real home directory could not be read");
const leaks = Object.entries(process.env).filter(
  ([key, value]) => key !== "PATH" && key !== "_" && typeof value === "string" && value.includes(realHome) && !value.startsWith(scratch),
);
if (leaks.length > 0) refuse(`variables naming the real home: ${leaks.map(([k]) => k).join(",")}`);

const PK = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const stamp = `${Date.now()}`;
const root = `${scratch}subagent-provider/run-${stamp}`;
mkdirSync(root, { recursive: true });
const ascii = (s: string) => s.replace(/[^\x00-\x7f]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const mask = (s: string) =>
  ascii(s.split(root).join("<ROOT>").split(home).join("<HOME>"))
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
    .replace(/\b(agent|sess|subagent)_[0-9A-Za-z_-]{6,}/g, (m) => `<${m.split("_")[0]}-id>`);
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${mask(typeof value === "string" ? JSON.stringify(value) : JSON.stringify(value))}`);

// ---- the scripted stand-in ----
type Msg = { role: string; content?: unknown; tool_call_id?: string };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content ?? ""));
let current = "";
let counter = 0;
const sse = (model: string, deltas: unknown[], finish: string) => {
  const base = { id: "chatcmpl-standin", created: 1, model };
  const chunk = (choice: unknown, extra: Record<string, unknown> = {}) =>
    `data: ${JSON.stringify({ ...base, object: "chat.completion.chunk", choices: [choice], ...extra })}\n\n`;
  return (
    deltas.map((delta) => chunk({ index: 0, delta, finish_reason: null })).join("") +
    chunk({ index: 0, delta: {}, finish_reason: finish }, { usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 } }) +
    "data: [DONE]\n\n"
  );
};
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const url = new URL(request.url);
    const body = request.method === "POST" ? JSON.parse((await request.text()) || "{}") : {};
    const messages: Msg[] = body.messages ?? [];
    const tools: string[] = (body.tools ?? []).map((t: { function?: { name?: string } }) => t.function?.name ?? "");
    const fields = Object.fromEntries(Object.entries(body).filter(([k]) => k !== "messages" && k !== "tools"));
    const child = tools.includes("RespondToCoordinator");
    const role = child ? "child" : tools.length === 0 ? "aux" : "parent";
    counter++;
    out(`${current}.req${counter}`, {
      role,
      method: request.method,
      path: url.pathname,
      auth: request.headers.get("authorization") ? "set" : "none",
      fields,
      tools: tools.length,
    });
    if (request.method !== "POST" || !url.pathname.endsWith("/chat/completions")) {
      return url.pathname.endsWith("/models")
        ? Response.json({ object: "list", data: [] })
        : new Response("not found", { status: 404 });
    }
    const model = String(body.model ?? "");
    const stream = body.stream === true;
    const reply = (deltas: unknown[], finish: string) =>
      stream
        ? new Response(sse(model, deltas, finish), { headers: { "content-type": "text/event-stream" } })
        : Response.json({
            id: "chatcmpl-standin",
            created: 1,
            model,
            object: "chat.completion",
            choices: [{ index: 0, message: { role: "assistant", content: "ok" }, finish_reason: "stop" }],
            usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 },
          });
    if (role === "child") return reply([{ role: "assistant", content: `child ${current} done` }], "stop");
    if (role === "aux") return reply([{ role: "assistant", content: "ok" }], "stop");
    const result = [...messages].reverse().find((m) => m.role === "tool");
    if (result) {
      out(`${current}.toolResult`, text(result).slice(0, 1200));
      return reply([{ role: "assistant", content: "parent done" }], "stop");
    }
    const type = /Use (\S+)\./.exec(text(messages[messages.length - 1] ?? { role: "user" }))?.[1] ?? "none";
    const args = JSON.stringify({ description: `Run ${type}`, prompt: `Do the ${type} work.`, subagent_type: type });
    return reply(
      [{ role: "assistant", tool_calls: [{ index: 0, id: `call_${type}`, type: "function", function: { name: "Agent", arguments: args } }] }],
      "tool_calls",
    );
  },
});
const port = server.port;

// ---- the scratch machine ----
const llamaModels = { m1: { limit: { context: 32768, output: 4096 } }, m2: { limit: { context: 16384, output: 2048 } } };
const userConfig = {
  provider: {
    main: {
      kind: "openai-compatible",
      options: { baseURL: `http://127.0.0.1:${port}/main/v1`, apiKey: "placeholder-main" },
      models: { p1: { limit: { context: 65536, output: 8192 } } },
    },
    local: {
      kind: "openai-compatible",
      options: { baseURL: `http://127.0.0.1:${port}/local/v1`, apiKey: "any-non-empty-text" },
      models: llamaModels,
    },
  },
  model: "main/p1",
};
const md = (front: string) => `---\n${front}\n---\nYou are the profile's child. Answer briefly.\n`;
const profiles: Record<string, string> = {
  "on-local": "name: on-local\ndescription: Runs on local/m1 without thinking.\nmodel: local/m1\nthoughtLevel: disabled",
  "on-local-high": "name: on-local-high\ndescription: Runs on local/m2 high.\nmodel: local/m2\nthoughtLevel: high",
  "no-level": "name: no-level\ndescription: Names local/m1 without a level.\nmodel: local/m1",
  "bad-level": "name: bad-level\ndescription: Names a level m1 lacks.\nmodel: local/m1\nthoughtLevel: turbo",
  "local-nope": "name: local-nope\ndescription: Names a model local lacks.\nmodel: local/nope",
  "nowhere": "name: nowhere\ndescription: Names a provider nobody has.\nmodel: nowhere/none",
  "inherit": "name: inherit\ndescription: Names no model.",
  "model-only": "name: model-only\ndescription: Names a bare model id.\nmodel: m2",
};
const ws = `${root}/ws`;
mkdirSync(`${ws}/.git`, { recursive: true });
const passEnv = Object.fromEntries(
  ["LD_PRELOAD", "ZCODE_NETJAIL_HOSTS", "ZCODE_NETJAIL_LOG", "TMPDIR", "NODE_PATH", "PATH"].flatMap((k) =>
    process.env[k] ? [[k, process.env[k]!]] : [],
  ),
);
const env = { ...passEnv, HOME: home, TERM: "dumb" };
const cli = async (args: string[], label: string) => {
  const child = Bun.spawn([process.execPath, "--preload", `${here}/sea_stub.ts`, `${PK}/cli/src/main.ts`, ...args], {
    cwd: process.cwd(),
    env,
    stdout: "pipe",
    stderr: "pipe",
  });
  const timer = setTimeout(() => child.kill(), 120_000);
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const code = await child.exited;
  clearTimeout(timer);
  out(`${label}.exit`, code);
  out(`${label}.stdout`, stdout.slice(0, 1500));
  if (stderr.trim()) out(`${label}.stderr`, stderr.slice(0, 1500));
};
// The data root first (the original writes its marker into the scratch HOME and moves a
// `.zcodium` without one aside), then the profiles and the user file.
if (!existsSync(`${home}/.zcodium/.zcodium-root.json`)) {
  current = "version";
  await cli(["--version"], "version");
}
mkdirSync(`${home}/.zcodium/agents`, { recursive: true });
for (const [name, front] of Object.entries(profiles)) writeFileSync(`${home}/.zcodium/agents/${name}.md`, md(front));
mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
writeFileSync(`${home}/.zcodium/cli/config.json`, `${JSON.stringify(userConfig, null, 2)}\n`);
const wanted = process.argv.slice(2);
for (const type of wanted.length > 0 ? wanted : Object.keys(profiles)) {
  current = type;
  counter = 0;
  await cli(["--cwd", ws, "--prompt", `Use ${type}.`], type);
}
server.stop(true);
out("done", { port: "masked", cases: wanted.length > 0 ? wanted : Object.keys(profiles) });

// Lane t23 run 1: the ORIGINAL's headless prompt mode (`zcode -p`), end to end. The built CLI
// (ref/ZCodium-build/apps/zcode-cli/packages/cli/dist/zcode.cjs) runs as a child process under
// bun with HOME, the data root and the session database in a scratch directory, against a
// scripted chat-completions server of this probe on 127.0.0.1 (system-assigned port). The user
// file `<home>/<data root>/cli/config.json` declares provider `local` (openai-compatible) with
// model `m`, `model: "local/m"`.
// Recorded per case: the argv, the exit status, standard output and standard error (JSON
// escaped), and the requests the server saw (kind of each). No machine path is in the record:
// the scratch root is written SCRATCH, the reference build ORIGINAL, this repository REPO, and the
// server takes the project directory out of a tool result (PROJECT) before it cuts the text.
// Each case has ONE home under target/t23/probe-scratch/headless/, reused by every run.
// Printed: one line. Run: ./x js lanes/t23/headless_probe.ts [case]
//   (all cases: writes lanes/t23/headless_probe.out; one case: one.out in the scratch directory)
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
// The bundle (dist/zcode.cjs) stops under bun with "Failed to fetch builtin module"; the
// source entry is the same program.
const CLI = `${ROOT}/apps/zcode-cli/packages/cli/src/main.ts`;
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const scratch = "/path/to/polybius-dev/target/t23/probe-scratch/headless";
// The original's data root name, assembled so no literal names it.
const DATA_ROOT = "." + "zcod" + "ium";

const chunk = (delta: Record<string, unknown>, finish: string | null) => ({
  id: "c", object: "chat.completion.chunk", created: 1, model: "m",
  choices: [{ index: 0, delta, finish_reason: finish }],
});
const usage = { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } };
const stream = (chunks: unknown[]) =>
  new Response([...chunks, usage].map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n", {
    headers: { "content-type": "text/event-stream" },
  });
const text = (t: string) => stream([chunk({ role: "assistant", content: t }, null), chunk({}, "stop")]);
const toolCall = (name: string, args: Record<string, unknown>) =>
  stream([
    chunk({ role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name, arguments: JSON.stringify(args) } }] }, null),
    chunk({}, "tool_calls"),
  ]);

let seen: string[] = [];
let projectDir = "";
// The homes are reused, so the file of the write cases has a new name in every run.
const newFile = `new-${Date.now()}.txt`;
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
    const body = (await req.json()) as { messages: { role: string; content: unknown }[]; tools?: unknown[] };
    const all = JSON.stringify(body.messages);
    const last = body.messages[body.messages.length - 1];
    const lastText = typeof last.content === "string" ? last.content : JSON.stringify(last.content);
    if (!body.tools || body.tools.length === 0) {
      seen.push("aux");
      return text("Probe title");
    }
    if (last.role === "tool") {
      seen.push("after-tool");
      const plain = lastText.replaceAll(newFile, "new.txt").replaceAll(projectDir, "PROJECT");
      return text(`Tool said: ${plain.slice(0, 60).replace(/\s+/g, " ")}`);
    }
    // The start of the prompt as the model gets it: what a slash command became.
    if (lastText.includes("ECHO")) { seen.push("main"); return text(`Prompt: ${lastText.replaceAll(projectDir, "PROJECT").slice(0, 220).replace(/\s+/g, " ")}`); }
    if (all.includes("PLAIN")) { seen.push("main"); return text("Plain answer."); }
    if (all.includes("SECOND")) { seen.push("main"); return text(all.includes("PLAIN") ? "remembers" : "forgot"); }
    if (all.includes("READFILE")) { seen.push("main-tool"); return toolCall("Read", { file_path: `${projectDir}/note.txt` }); }
    if (all.includes("WRITEFILE")) { seen.push("main-tool"); return toolCall("Write", { file_path: `${projectDir}/${newFile}`, content: "x" }); }
    if (all.includes("FAILFAST")) { seen.push("main-500"); return new Response(JSON.stringify({ error: { message: "scripted failure" } }), { status: 500, headers: { "content-type": "application/json", "retry-after": "0" } }); }
    if (all.includes("FAIL500")) { seen.push("main-500"); return new Response(JSON.stringify({ error: { message: "scripted failure" } }), { status: 500, headers: { "content-type": "application/json" } }); }
    seen.push("main-other");
    return text("Other.");
  },
});
const base = `http://127.0.0.1:${server.port}/v1`;
const LOG: string[] = [];
let exits = "";
const say = (line: string) => {
  LOG.push(line.replaceAll(scratch, "SCRATCH").replaceAll(ROOT, "ORIGINAL").replaceAll(REPO, "REPO"));
};

const setup = (name: string) => {
  const dir = `${scratch}/orig-${name}`;
  const home = `${dir}/home`;
  projectDir = `${dir}/project`;
  mkdirSync(`${projectDir}/.git`, { recursive: true });
  mkdirSync(`${home}/${DATA_ROOT}/cli`, { recursive: true });
  // Without the root marker the CLI's data root initialization moves the directory aside
  // (`<root>.unowned-<time>`) and starts a fresh one: the user file would be lost.
  writeFileSync(
    `${home}/${DATA_ROOT}/${DATA_ROOT}-root.json`,
    JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-12-22T00:00:00.000Z", firstSeenVersion: "0.0.0-dev" }, null, 2) + "\n",
  );
  // The first start of a home imports the user file into this one and keeps the server's address:
  // a later run has another port.
  const imported = `${home}/${DATA_ROOT}/v2/provider_config.json`;
  if (existsSync(imported)) {
    writeFileSync(imported, readFileSync(imported, "utf8").replace(/127\.0\.0\.1:\d+/g, `127.0.0.1:${server.port}`));
  }
  if (name.startsWith("hooks-")) {
    // Hooks of the project that nobody has trusted.
    mkdirSync(`${projectDir}/.zcode`, { recursive: true });
    writeFileSync(`${projectDir}/.zcode/config.json`, JSON.stringify({ hooks: { enabled: true, events: {
      UserPromptSubmit: [{ hooks: [{ type: "command", command: "echo hooked" }, { type: "command", command: "echo off", enabled: false }] }],
      PreToolUse: [{ matcher: "Read", hooks: [{ type: "command", command: "echo tool" }] }],
    } } }));
  }
  writeFileSync(`${projectDir}/note.txt`, "hello from note\n");
  writeFileSync(
    `${home}/${DATA_ROOT}/cli/config.json`,
    JSON.stringify({ provider: { local: { kind: "openai-compatible", options: { baseURL: base, apiKey: "k-test" }, models: { m: {} } } }, model: "local/m", ...(name.startsWith("hooks-on-") ? { hooks: { enabled: true } } : {}) }),
  );
  return { dir, home };
};

const run = async (name: string, home: string, argv: string[], stdin?: string) => {
  seen = [];
  const env: Record<string, string> = {
    PATH: process.env.PATH ?? "",
    HOME: home,
    TMPDIR: process.env.TMPDIR ?? "",
    LD_PRELOAD: process.env.LD_PRELOAD ?? "",
    ZCODE_NETJAIL_HOSTS: "localhost",
    NODE_PATH: process.env.NODE_PATH ?? "",
    ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
    NO_COLOR: "1",
  };
  const child = Bun.spawn(["bun", "--preload", `${process.cwd()}/lanes/t3/sea_stub.ts`, CLI, ...argv], {
    cwd: projectDir, env, stdin: stdin === undefined ? "ignore" : new TextEncoder().encode(stdin), stdout: "pipe", stderr: "pipe",
  });
  // A goal continues by itself: a run that finds no end is stopped (its exit status says so).
  const stop = name.startsWith("goal-") ? setTimeout(() => child.kill(9), 60_000) : undefined;
  const [out, err] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const code = await child.exited;
  if (stop) clearTimeout(stop);
  say(`CASE ${name}`);
  say(`  argv ${JSON.stringify(argv)}${stdin === undefined ? "" : ` stdin ${JSON.stringify(stdin)}`}`);
  say(`  exit ${code}`);
  say(`  stdout ${JSON.stringify(out)}`);
  say(`  stderr ${JSON.stringify(err)}`);
  say(`  requests ${JSON.stringify(seen)}`);
  exits += code;
  return out;
};

const only = process.argv[2];
const cases: [string, string[], string?][] = [
  ["text", ["-p", "PLAIN please"]],
  ["json", ["-p", "PLAIN please", "--output-format", "json"]],
  ["stream-json", ["-p", "PLAIN please", "--output-format", "stream-json"]],
  ["json-flag", ["-p", "PLAIN please", "--json"]],
  ["read-tool", ["-p", "READFILE note.txt"]],
  ["write-build-mode", ["-p", "WRITEFILE now", "--mode", "build"]],
  ["write-yolo", ["-p", "WRITEFILE now"]],
  ["server-error", ["-p", "FAIL500 now"]],
  ["server-error-fast", ["-p", "FAILFAST now"]],
  ["empty-prompt", ["-p", "  "]],
  ["stdin-dash", ["-p", "-"], "PLAIN from stdin"],
  ["stdin-missing-value", ["-p"], "PLAIN from stdin"],
  ["bad-format", ["-p", "PLAIN", "--output-format", "xml"]],
  ["init-command", ["-p", "/init ECHO this"]],
  ["workflow-command", ["-p", "/workflow ECHO this", "--workflow-mode", "onDemand"]],
  ["workflow-disabled", ["-p", "/workflow ECHO this"]],
  ["help-command", ["-p", "/help init"]],
  // Hooks are off in the user's file: the project's hook leaves no trace.
  ["hooks-off-text", ["-p", "PLAIN please"]],
  // Hooks are on in the user's file, and the project's file has one for the Read tool: no trace
  // either (the configuration keeps the hooks of an untrusted project out).
  ["hooks-on-text", ["-p", "READFILE please"]],
  ["hooks-on-json", ["-p", "READFILE please", "--json"]],
];
for (const [name, argv, stdin] of cases) {
  if (only && only !== name) continue;
  const { home } = setup(name);
  await run(name, home, argv, stdin);
}
if (!only || only === "resume") {
  const { home } = setup("resume");
  const out = await run("resume-first", home, ["-p", "PLAIN please", "--output-format", "json"]);
  const id = (() => { try { return JSON.parse(out).sessionId as string; } catch { return "none"; } })();
  await run("resume-second", home, ["-p", "SECOND turn", "--resume", id]);
  await run("continue", home, ["-p", "SECOND again", "-c"]);
  await run("resume-unknown", home, ["-p", "SECOND turn", "--resume", "ses_unknown"]);
}
// Run 6: `/goal`, only when asked for (`headless_probe.ts goal`), into a record of its own. One home,
// one session after the first two cases; the session id in argv is that of `goal-set`.
if (only === "goal") {
  const { home } = setup("goal");
  await run("goal-none", home, ["-p", "/goal"]);
  await run("goal-replace-usage", home, ["-p", "/goal replace"]);
  const out = await run("goal-set", home, ["-p", "/goal PLAIN please", "--json"]);
  const id = (() => { try { return JSON.parse(out).sessionId as string; } catch { return "none"; } })();
  for (const [name, command, ...rest] of [
    ["goal-show", "/goal"], ["goal-exists", "/goal another PLAIN"], ["goal-pause", "/goal pause"], ["goal-resume", "/goal resume"], ["goal-replace", "/goal replace PLAIN two"],
    ["goal-show-json", "/goal", "--json"], ["goal-clear", "/goal clear"], ["goal-clear-again", "/goal clear"], ["goal-pause-none", "/goal pause"], ["goal-stream", "/goal", "--output-format", "stream-json"],
  ]) await run(name, home, ["-p", command, ...rest, "--resume", id]);
}
server.stop(true);
const record = only === "goal" ? `${REPO}/lanes/t23/headless_goal_probe.out` : only ? `${scratch}/one.out` : `${REPO}/lanes/t23/headless_probe.out`;
writeFileSync(record, LOG.join("\n") + "\n");
console.log(`${exits.length} runs, exit statuses ${exits}, record ${record}`);
process.exit(0);

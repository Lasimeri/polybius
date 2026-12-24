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
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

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
let refused = false;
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
    // A prompt of the expert workflow: `seen` gets its phase and node, and the phase that is asked
    // for a graph answers with one of two nodes in a row.
    const phase = /^You are running (?:the ZCode workflow phase|a ZCode workflow node inside phase): (\w+)\./.exec(lastText)?.[1];
    // FAILTASK: the scheduled phase (its first node) gets one refusal that is not tried again.
    if (phase && /GRAPHTASK|FAILTASK/.test(lastText)) {
      const node = /^Node id: (\S+)$/m.exec(lastText)?.[1];
      if (node && lastText.includes("FAILTASK") && !refused) {
        refused = true;
        seen.push(`expert-refused:${phase}:${node}`);
        return new Response(JSON.stringify({ error: { message: "scripted refusal" } }), { status: 400, headers: { "content-type": "application/json" } });
      }
      seen.push(`expert:${phase}${node ? `:${node}` : ""}`);
      if (!lastText.includes("Architecture graph contract:")) return text(`Artifact of ${phase}.`);
      return text(JSON.stringify({ nodes: [
        { id: "one", title: "First node", description: "the first unit", prompt: "Do the first." },
        { id: "two", title: "Second node", description: "the second unit", dependsOn: ["one"] },
      ], edges: [] }));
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
// The recorded request headers that describe this machine: placeholders in their place.
const noMachineFacts = (text: string) => text.replace(/"(x-client-language|x-client-timezone|x-os-category|x-os-version|x-platform)":"[^"]*"/gi,
  (_, name: string) => `"${name}":"${name.toUpperCase().replaceAll("-", "_")}"`);
const say = (line: string) => {
  LOG.push(line.replaceAll(scratch, "SCRATCH").replaceAll(ROOT, "ORIGINAL").replaceAll(REPO, "REPO").replace(/\/project-\d{13}/g, "/project")
    .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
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

// A list of skills without those the original brings along, in its plugins and in its package of
// bundled skills (nothing of them is copied).
const OFFICIAL = /\/zcode-plugins-official\/|\/bundled-skills\//;
const withoutOfficialSkills = (out: string) => {
  if (out.startsWith("{")) {
    const answer = JSON.parse(out) as { skills: { directory: string }[]; totalDiscovered: number };
    const skills = answer.skills.filter((skill) => !OFFICIAL.test(skill.directory));
    const totalDiscovered = answer.totalDiscovered - (answer.skills.length - skills.length);
    return `${JSON.stringify({ ...answer, skills, totalDiscovered }, null, 2)}\n`;
  }
  // One skill is three lines: its name, its description, its path.
  const [head = "", ...lines] = out.split("\n");
  const kept: string[] = [];
  let dropped = 0;
  for (let at = 0; at < lines.length; at += 3) {
    const skill = lines.slice(at, at + 3);
    if (skill.length === 3 && OFFICIAL.test(skill[2]!)) dropped += 1;
    else kept.push(...skill);
  }
  return [head.replace(/\d+/, (count) => String(Number(count) - dropped)), ...kept].join("\n");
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
  say(`  stdout ${JSON.stringify(noMachineFacts(name.startsWith("custom-skill") && name !== "custom-skilled" ? withoutOfficialSkills(out) : out))}`);
  // A refused activity: bun dumps the error object there, of which its first line is recorded.
  say(`  stderr ${JSON.stringify(name.startsWith("expert-fails") ? (/^AI_APICallError: .*$/m.exec(err)?.[0] ?? err) : err)}`);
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
// Run 15: the custom commands (`headless_probe.ts custom`), a record of its own; the files are in
// headless_custom_files.json, which the test reads too.
if (only === "custom") {
  const { dir, home } = setup("custom");
  const given = JSON.parse(readFileSync(`${REPO}/lanes/t23/headless_custom_files.json`, "utf8")) as { files: Record<string, string>; locked: string };
  const place = (path: string) => `${dir}/${path.replace("DATAROOT", DATA_ROOT).replace("PROJECTDIR", ".zcode")}`;
  for (const [path, content] of Object.entries(given.files)) {
    const full = place(path);
    mkdirSync(dirname(full), { recursive: true });
    if (existsSync(full)) chmodSync(full, 0o644);
    writeFileSync(full, content);
  }
  chmodSync(place(given.locked), 0);
  for (const [name, command, ...rest] of [
    ["custom-greet", "/greet Ann  and Bob"], ["custom-case", " /GREET Ann"], ["custom-bare", "/greet"], ["custom-json", "/greet Ann", "--json"], ["custom-plain", "/plain with words"],
    ["custom-nested", "/deep:er one two"], ["custom-shell", "/shell"], ["custom-skilled", "/skilled x"], ["custom-user", "/mine too"], ["custom-attachment", "/greet Ann", "--attach", "note.txt"],
    ["custom-unknown", "/nothing ECHO here"], ["custom-unknown-json", "/nothing", "--json"], ["custom-unknown-stream", "/nothing", "--output-format", "stream-json"], ["custom-reserved", "/compress ECHO"], ["custom-reserved-json", "/compress ECHO", "--json"],["custom-locked", "/locked"], ["custom-slash", "/"],
    ["custom-path", "/usr/bin ECHO is a path"],
    ["custom-help", "/help"], ["custom-help-one", "/help greet"], ["custom-help-none", "/help nothing"], ["custom-skill", "/skill"], ["custom-skill-json", "/skill", "--json"],
  ]) await run(name!, home, ["-p", command!, ...rest]);
}
// Run 15: `/expert` (`headless_probe.ts expert`), a record of its own. RUN stands for the id of the
// run that the case `from` answered. The homes are reused and the storage of an earlier run cannot
// be deleted, so each recording takes a project directory of its own (the runs are listed by it).
if (only === "expert") {
  const { home } = setup("expert");
  projectDir = `${projectDir}-${Date.now()}`;
  mkdirSync(`${projectDir}/.git`, { recursive: true });
  const ids: Record<string, string> = {};
  for (const [name, from, command, ...rest] of [
    ["expert-none", "", "/expert"], ["expert-status-unknown", "", "/expert status run_none"], ["expert-resume-none", "", "/expert resume"], ["expert-stop-none", "", "/expert stop"],
    ["expert-run", "", "/expert GRAPHTASK please"], ["expert-status", "", "/expert"], ["expert-status-id", "expert-run", "/expert status RUN"], ["expert-resume-done", "expert-run", "/expert resume RUN"], ["expert-stop-done", "expert-run", "/expert stop RUN"],
    ["expert-plain", "", "/expert PLAIN task"], ["expert-echo", "", "/expert ECHO task"], ["expert-fails", "", "/expert FAILTASK first"], ["expert-status-failed", "expert-fails", "/expert status RUN"], ["expert-resume", "expert-fails", "/expert resume RUN"], ["expert-status-resumed", "expert-fails", "/expert status RUN"],
    ["expert-fails-again", "", "/expert FAILTASK second"], ["expert-stop", "expert-fails-again", "/expert cancel RUN"], ["expert-status-stopped", "expert-fails-again", "/expert status RUN"], ["expert-resume-stopped", "expert-fails-again", "/expert resume RUN"],
    ["expert-json", "", "/expert GRAPHTASK again", "--json"], ["expert-build-mode", "", "/expert GRAPHTASK third", "--mode", "build"], ["expert-stream", "", "/expert status", "--output-format", "stream-json"],
  ]) {
    if (command!.includes("FAILTASK")) refused = false;
    const out = await run(name!, home, ["-p", command!.replace("RUN", ids[from!] ?? ""), ...rest]);
    ids[name!] = /\b(?:expert|run|workflow)_[A-Za-z0-9_-]{6,}/.exec(out)?.[0] ?? "";
  }
}
server.stop(true);
const record = only === "expert" ? `${REPO}/lanes/t23/headless_expert_probe.out` : only === "custom" ? `${REPO}/lanes/t23/headless_custom_probe.out` : only === "goal" ? `${REPO}/lanes/t23/headless_goal_probe.out` : only ? `${scratch}/one.out` : `${REPO}/lanes/t23/headless_probe.out`;
writeFileSync(record, LOG.join("\n") + "\n");
console.log(`${exits.length} runs, exit statuses ${exits}, record ${record}`);
process.exit(0);

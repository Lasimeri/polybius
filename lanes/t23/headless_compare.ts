// Lane t23 run 2: the whole-program proof. The BUILT `polybius` binary runs the cases of
// headless_probe.ts against the same scripted server, and its standard output, standard error,
// exit status and request kinds are compared with the original's record (headless_probe.out).
// The same cases are a test of the workspace: crates/polybius/tests/headless.rs.
// Each case has ONE home under target/t23/probe-scratch/headless-port, reused. Masked: ids, times, ports, scratch paths, versions; of
// the server-error case only the last line of standard error counts (before it bun dumps the
// error object).
// Run: ./x js lanes/t23/headless_compare.ts [case]   (needs ZC_LANE=t23 ./x build -p polybius)
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

const PROGRAM = "/path/to/polybius-dev/target/t23/debug/polybius";
const here = `${process.cwd()}/lanes/t23`;
if (here !== "/path/to/polybius-dev/Rust-Port/lanes/t23") throw new Error("run from Rust-Port");
const scratch = "/path/to/polybius-dev/target/t23/probe-scratch/headless-port";
const ORIGINAL = "." + "zcod" + "ium";
const ROOT = "." + "polybius";

const chunk = (delta: Record<string, unknown>, finish: string | null) => ({
  id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }],
});
const usage = { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } };
const stream = (chunks: unknown[]) =>
  new Response([...chunks, usage].map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n", { headers: { "content-type": "text/event-stream" } });
const text = (t: string) => stream([chunk({ role: "assistant", content: t }, null), chunk({}, "stop")]);
const toolCall = (name: string, args: Record<string, unknown>) => stream([
  chunk({ role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name, arguments: JSON.stringify(args) } }] }, null),
  chunk({}, "tool_calls"),
]);
let seen: string[] = [];
let projectDir = "";
const newFile = `new-${Date.now()}.txt`;
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  async fetch(req) {
    if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
    const body = (await req.json()) as { messages: { role: string; content: unknown }[]; tools?: unknown[] };
    const all = JSON.stringify(body.messages);
    const last = body.messages[body.messages.length - 1];
    const lastText = typeof last.content === "string" ? last.content : JSON.stringify(last.content);
    if (!body.tools || body.tools.length === 0) { seen.push("aux"); return text("Probe title"); }
    if (last.role === "tool") { seen.push("after-tool"); return text(`Tool said: ${lastText.replaceAll(newFile, "new.txt").replaceAll(projectDir, "PROJECT").slice(0, 60).replace(/\s+/g, " ")}`); }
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

type Row = { argv: string[]; exit: number; stdout: string; stderr: string; requests: string[] };
const record = new Map<string, Row>();
{
  let name = "";
  for (const line of readFileSync(`${here}/headless_probe.out`, "utf8").split("\n")) {
    const field = (key: string) => line.startsWith(`  ${key} `) ? line.slice(key.length + 3) : undefined;
    if (line.startsWith("CASE ")) { name = line.slice(5); record.set(name, { argv: [], exit: 0, stdout: "", stderr: "", requests: [] }); continue; }
    const row = record.get(name);
    if (!row) continue;
    const argv = field("argv"); if (argv) row.argv = JSON.parse(argv.replace(/ stdin ".*"$/, ""));
    const exit = field("exit"); if (exit) row.exit = Number(exit);
    const stdout = field("stdout"); if (stdout) row.stdout = JSON.parse(stdout);
    const stderr = field("stderr"); if (stderr) row.stderr = JSON.parse(stderr);
    const requests = field("requests"); if (requests) row.requests = JSON.parse(requests);
  }
}
const mask = (value: string) => value
  .replaceAll(ORIGINAL, ROOT)
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
  .replace(/msg_[0-9a-z]+_/g, "msg_").replace(/127\.0\.0\.1:\d+/g, "127.0.0.1:<port>")
  .replace(/\b1[78]\d{11}(\.\d+)?\b/g, "<ms>").replace(/^zcode \d+\.\d+\.\d+$/m, "zcode <version>")
  .replace(/\/media\/1TB-NVMe\/zcode-TUI_RustPort\/[^\s"\\]*/g, "<path>")
  // Of the event stream: what differs between two runs of the same program.
  .replace(/"(spanId|parentSpanId|operationId)":"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{2}"/g, "\"$1\":\"<span>\"")
  .replace(/"(durationMs|duration|timeToFirst[A-Za-z]+Ms)":\d+(\.\d+)?/g, "\"$1\":0")
  .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>").replace(/[A-Z][a-z]{2}, \d\d [A-Z][a-z]{2} \d{4} \d\d:\d\d:\d\d GMT/g, "<date>")
  .replace(/"ZCode\/\d+\.\d+\.\d+"/g, "\"ZCode/<version>\"").replace(/"x-zcode-app-version":"[^"]*"/g, "\"x-zcode-app-version\":\"<version>\"");
const lastLine = (value: string) => value.trimEnd().split("\n").at(-1) ?? "";

const setup = (name: string) => {
  const dir = `${scratch}/${name}`;
  projectDir = `${dir}/project`;
  mkdirSync(`${projectDir}/.git`, { recursive: true });
  mkdirSync(`${dir}/home/${ROOT}/cli`, { recursive: true });
  mkdirSync(`${dir}/tmp`, { recursive: true });
  // The first start of a home imports the user file here and keeps the server's address.
  const imported = `${dir}/home/${ROOT}/v2/provider_config.json`;
  if (existsSync(imported)) writeFileSync(imported, readFileSync(imported, "utf8").replace(/127\.0\.0\.1:\d+/g, `127.0.0.1:${server.port}`));
  if (name.startsWith("hooks-")) {
    mkdirSync(`${projectDir}/.zcode`, { recursive: true });
    writeFileSync(`${projectDir}/.zcode/config.json`, JSON.stringify({ hooks: { enabled: true, events: { PreToolUse: [{ matcher: "Read", hooks: [{ type: "command", command: "echo tool" }] }] } } }));
  }
  writeFileSync(`${projectDir}/note.txt`, "hello from note\n");
  // No marker file: the root is adopted (ruling R-ROOT-5).
  writeFileSync(`${dir}/home/${ROOT}/cli/config.json`, JSON.stringify({ provider: { local: { kind: "openai-compatible", options: { baseURL: `http://127.0.0.1:${server.port}/v1`, apiKey: "k-test" }, models: { m: {} } } }, model: "local/m", ...(name.startsWith("hooks-on-") ? { hooks: { enabled: true } } : {}) }));
  return dir;
};
const LOG: string[] = [];
const say = (line: string) => { LOG.push(line); console.log(line); };
let equal = 0, different = 0;
const run = async (name: string, dir: string, argv: string[]) => {
  seen = [];
  const env = { PATH: process.env.PATH ?? "", HOME: `${dir}/home`, TMPDIR: `${dir}/tmp`, XKSM_HOME: `${dir}/home/xksm`, NO_COLOR: "1", LD_PRELOAD: process.env.LD_PRELOAD ?? "", ZCODE_NETJAIL_HOSTS: "localhost" };
  const child = Bun.spawn([PROGRAM, ...argv], { cwd: projectDir, env, stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  // The original's server-error case takes 247 s (10 retries, delays of 2 s doubling to 60 s).
  const timer = setTimeout(() => child.kill("SIGKILL"), 420_000);
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const exit = await child.exited;
  clearTimeout(timer);
  const expected = record.get(name);
  if (!expected) { say(`${name}: no recorded case`); return stdout; }
  const pick = name.startsWith("server-error") ? lastLine : (value: string) => value;
  const pairs: [string, unknown, unknown][] = [
    ["exit", expected.exit, exit],
    ["stdout", mask(expected.stdout), mask(stdout)],
    ["stderr", mask(pick(expected.stderr)), mask(pick(stderr))],
    ["requests", JSON.stringify(expected.requests), JSON.stringify(seen)],
  ];
  const wrong = pairs.filter(([, a, b]) => a !== b);
  if (wrong.length === 0) { equal += 1; say(`EQUAL ${name}`); return stdout; }
  different += 1;
  say(`DIFFERENT ${name}`);
  if (name === "stream-json") {
    // One JSON document per line: name every key path that differs.
    const paths = (a: unknown, b: unknown, at: string): string[] => {
      if (JSON.stringify(a) === JSON.stringify(b)) return [];
      const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
      if (isObject(a) && isObject(b)) {
        const keys = [...new Set([...Object.keys(a), ...Object.keys(b)])];
        const inner = keys.flatMap((key) => paths(a[key], b[key], `${at}.${key}`));
        return inner.length > 0 ? inner : [`${at}: key order ${Object.keys(a)} | ${Object.keys(b)}`];
      }
      return [`${at}: original ${JSON.stringify(a)?.slice(0, 300)} | polybius ${JSON.stringify(b)?.slice(0, 300)}`];
    };
    const lines = (value: string) => value.trimEnd().split("\n").map((line) => { try { return JSON.parse(line.replace(/<ms>/g, "0")); } catch { return line; } });
    const [original, port] = [lines(mask(expected.stdout)), lines(mask(stdout))];
    say(`  lines: original ${original.length} | polybius ${port.length}`);
    for (let i = 0; i < Math.max(original.length, port.length); i++) for (const path of paths(original[i], port[i], `line ${i + 1}`)) say(`  ${path}`);
    return stdout;
  }
  for (const [field, a, b] of wrong) { say(`  ${field} original ${JSON.stringify(a).slice(0, 700)}`); say(`  ${field} polybius ${JSON.stringify(b).slice(0, 700)}`); }
  return stdout;
};
const only = process.argv[2];
for (const [name, row] of record) {
  if (name.startsWith("resume") || name === "continue" || (only && only !== name)) continue;
  await run(name, setup(name), row.argv);
}
if (!only || only === "resume") {
  const dir = setup("resume");
  const out = await run("resume-first", dir, ["-p", "PLAIN please", "--output-format", "json"]);
  const id = (() => { try { return JSON.parse(out).sessionId as string; } catch { return "none"; } })();
  await run("resume-second", dir, ["-p", "SECOND turn", "--resume", id]);
  await run("continue", dir, ["-p", "SECOND again", "-c"]);
  await run("resume-unknown", dir, ["-p", "SECOND turn", "--resume", "ses_unknown"]);
}
server.stop(true);
say(`${equal} equal, ${different} different`);
if (!only) writeFileSync(`${here}/headless_compare.out`, LOG.join("\n") + "\n");
process.exit(different === 0 ? 0 : 1);

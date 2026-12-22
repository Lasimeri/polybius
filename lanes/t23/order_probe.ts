// Lane t23 run 4: the order of the events around tool calls that arrive during a model stream.
// The ORIGINAL or the built `polybius` runs `-p <shape> --output-format stream-json` n times
// against a scripted server on 127.0.0.1; per shape the distinct orders are counted, from the
// first `tool_call` event of the first model step to that step's `session.updated`.
// Shapes: the wire (oa = openai-compatible, an = anthropic) and the content of the stream:
//   one         one Read                          two        two Reads
//   textafter   a Read, then text                 approval   a Read outside the project, --mode build
//   bash        a Bash call, --mode build         mixed      a Read, then a Bash call, --mode build
// The suffix `-slow` puts 150 ms before each part that follows the first call.
// Run: ./x js lanes/t23/order_probe.ts original|polybius <n> [shape ...]
// Record: order_probe_<program>.out, one JSON line per shape: [shape, [[count, order], ...]].
// The standard error of a run that gave no result line goes to scratch/order-<program>.err.
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
const here = `${process.cwd()}/lanes/t23`;
const scratch = `${here}/scratch`;
if (!scratch.startsWith("/path/to/polybius-dev/Rust-Port/lanes/t23/")) throw new Error("run from Rust-Port");
const CLI = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/main.ts";
const PROGRAM = "/path/to/polybius-dev/target/t23/debug/polybius";
const ORIGINAL = "." + "zcod" + "ium";
const ROOT = "." + "polybius";
const program = process.argv[2] === "polybius" ? "polybius" : "original";
// `ticks`: the original with tick_preload.ts; an order is then `<epoch>.<round>:<event>`.
const ticks = process.argv[2] === "ticks";
const runs = Number(process.argv[3] ?? 20);
const contents = ["one", "two", "textafter", "approval", "bash", "mixed"];
const all = ["oa", "an"].flatMap((wire) => contents.flatMap((name) => [`${wire}-${name}`, `${wire}-${name}-slow`]));
const shapes = process.argv.length > 4 ? process.argv.slice(4) : all;

// More content, asked for by name only: the costs of the pairs of stream events that the shapes
// above do not hold. `split`: the second call's arguments in three pieces with line breaks.
//   three       three Reads                       split      a Read, then a split Read
//   long        a Read, text in three deltas, a Read, text      think   a Read, then thinking (an)
type Part = { call: string; name: string; input: unknown; split?: boolean } | { text: string; deltas?: string[] } | { think: string[] };
let project = "";
const partsOf = (name: string): Part[] => {
  const read = (id: string, path: string): Part => ({ call: id, name: "Read", input: { file_path: path } });
  const bash = (id: string): Part => ({ call: id, name: "Bash", input: { command: "touch made.txt", description: "make a file" } });
  if (name === "two") return [read("call_1", `${project}/note.txt`), read("call_2", `${project}/other.txt`)];
  if (name === "textafter") return [read("call_1", `${project}/note.txt`), { text: "After the call." }];
  if (name === "approval") return [read("call_1", `${project}/../outside.txt`)];
  if (name === "bash") return [bash("call_1")];
  if (name === "three") return [read("call_1", `${project}/note.txt`), read("call_2", `${project}/other.txt`), read("call_3", `${project}/note.txt`)];
  if (name === "split") return [read("call_1", `${project}/note.txt`), { ...read("call_2", `${project}/other.txt`), split: true } as Part];
  if (name === "long") return [read("call_1", `${project}/note.txt`), { text: "", deltas: ["one ", "two ", "three"] }, read("call_2", `${project}/other.txt`), { text: "end" }];
  if (name === "think") return [read("call_1", `${project}/note.txt`), { think: ["first ", "second"] }];
  if (name === "mixed") return [read("call_1", `${project}/note.txt`), bash("call_2")];
  return [read("call_1", `${project}/note.txt`)];
};
const oa = (delta: unknown, finish: string | null) => `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`;
const an = (event: { type: string; [key: string]: unknown }) => `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`;
// Pretty JSON in three pieces, each with a line break, so that the runtime flushes each.
const splitInput = (input: unknown): string[] => {
  const text = JSON.stringify({ ...(input as object), offset: 1, limit: 5 }, null, 1);
  const cut = text.split(/(?<=,\n)/);
  return cut.length === 3 ? cut : [text];
};
// The stream as a list of pieces; the slow form waits before every piece but the first.
const pieces = (wire: string, parts: Part[], calls: boolean): string[] => {
  if (wire === "oa") {
    let index = 0;
    const out = parts.map((part) => ("think" in part ? part.think.map((text) => oa({ reasoning_content: text }, null)).join("")
      : "text" in part ? (part.deltas ?? [part.text]).map((text) => oa({ content: text }, null)).join("")
      : part.split ? splitInput(part.input).map((piece, i) => oa({ tool_calls: [{ index: i === 0 ? index++ : index - 1, ...(i === 0 ? { id: part.call, type: "function" } : {}), function: { ...(i === 0 ? { name: part.name } : {}), arguments: piece } }] }, null)).join("")
      : oa({ tool_calls: [{ index: index++, id: part.call, type: "function", function: { name: part.name, arguments: JSON.stringify(part.input) } }] }, null)));
    out.push(oa({}, calls ? "tool_calls" : "stop") + `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\ndata: [DONE]\n\n`);
    return out;
  }
  const out = parts.map((part, index) => ("think" in part
    ? an({ type: "content_block_start", index, content_block: { type: "thinking", thinking: "", signature: "" } }) + part.think.map((thinking) => an({ type: "content_block_delta", index, delta: { type: "thinking_delta", thinking } })).join("") + an({ type: "content_block_delta", index, delta: { type: "signature_delta", signature: "s" } })
    : "text" in part
    ? an({ type: "content_block_start", index, content_block: { type: "text", text: "" } }) + (part.deltas ?? [part.text]).map((text) => an({ type: "content_block_delta", index, delta: { type: "text_delta", text } })).join("")
    : an({ type: "content_block_start", index, content_block: { type: "tool_use", id: part.call, name: part.name, input: {} } }) + (part.split ? splitInput(part.input) : [JSON.stringify(part.input)]).map((partial_json) => an({ type: "content_block_delta", index, delta: { type: "input_json_delta", partial_json } })).join(""))
    + an({ type: "content_block_stop", index }));
  out[0] = an({ type: "message_start", message: { id: "msg_1", type: "message", role: "assistant", model: "m", content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 10, output_tokens: 1 } } }) + out[0];
  out.push(an({ type: "message_delta", delta: { stop_reason: calls ? "tool_use" : "end_turn", stop_sequence: null }, usage: { output_tokens: 2 } }) + an({ type: "message_stop" }));
  return out;
};
const reply = (list: string[], slow: boolean) => new Response(slow ? new ReadableStream({ async start(controller) {
  for (const [i, piece] of list.entries()) {
    if (i > 0) await Bun.sleep(150);
    controller.enqueue(new TextEncoder().encode(piece));
  }
  controller.close();
} }) : list.join(""), { headers: { "content-type": "text/event-stream" } });
const server = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(req) {
  if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
  const wire = new URL(req.url).pathname.endsWith("/messages") ? "an" : "oa";
  const body = (await req.json()) as { messages: { role: string; content: unknown }[]; tools?: unknown[] };
  if (!body.tools?.length) return reply(pieces(wire, [{ text: "Title" }], false), false);
  const asked = /SHAPE:([a-z]+)(-slow)?/.exec(JSON.stringify(body.messages));
  const answered = /"role":"tool"|"type":"tool_result"/.test(JSON.stringify(body.messages));
  if (!asked || answered) return reply(pieces(wire, [{ text: "Done." }], false), false);
  return reply(pieces(wire, partsOf(asked[1]!), true), asked[2] !== undefined);
} });

let stamp = 0;
const run = async (shape: string): Promise<string> => {
  const [wire, name, slow] = shape.split("-") as [string, string, string | undefined];
  const dir = `${scratch}/order-${Date.now()}-${stamp++}`;
  const root = program === "original" ? ORIGINAL : ROOT;
  project = `${dir}/project`;
  for (const path of [`${project}/.git`, `${dir}/home/${root}/cli`, `${dir}/tmp`]) mkdirSync(path, { recursive: true });
  for (const file of [`${project}/note.txt`, `${project}/other.txt`, `${dir}/outside.txt`]) writeFileSync(file, "hello\n");
  if (program === "original") writeFileSync(`${dir}/home/${root}/${root}-root.json`, JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-12-22T00:00:00.000Z", firstSeenVersion: "0.0.0-dev" }));
  writeFileSync(`${dir}/home/${root}/cli/config.json`, JSON.stringify({ provider: { local: { kind: wire === "an" ? "anthropic" : "openai-compatible", options: { baseURL: `http://127.0.0.1:${server.port}/v1`, apiKey: "k-test" }, models: { m: {} } } }, model: "local/m" }));
  const env = { PATH: process.env.PATH ?? "", HOME: `${dir}/home`, TMPDIR: `${dir}/tmp`, XKSM_HOME: `${dir}/home/xksm`, NO_COLOR: "1", LD_PRELOAD: process.env.LD_PRELOAD ?? "", ZCODE_NETJAIL_HOSTS: "localhost", NODE_PATH: process.env.NODE_PATH ?? "", ZCODE_CREDENTIAL_SECRET: "probe-placeholder", ZCODE_MODEL_RETRY_BASE_DELAY_MS: "20", ORDER_TICKS_FILE: `${dir}/ticks` };
  const command = program === "original" ? ["bun", "--preload", `${process.cwd()}/lanes/t3/sea_stub.ts`, ...(ticks ? ["--preload", `${here}/tick_preload.ts`] : []), CLI] : [PROGRAM];
  const mode = ["approval", "bash", "mixed"].includes(name) ? ["--mode", "build"] : [];
  const child = Bun.spawn([...command, "-p", `SHAPE:${name}${slow ? "-slow" : ""}`, ...mode, "--output-format", "stream-json"], { cwd: project, env, stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  const timer = setTimeout(() => child.kill("SIGKILL"), 60_000);
  const [out, err] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  await child.exited;
  clearTimeout(timer);
  if (ticks && existsSync(`${dir}/ticks`)) {
    const rows = readFileSync(`${dir}/ticks`, "utf8").trimEnd().split("\n").map((row) => row.split(" "));
    const end = rows.findIndex((row) => row[2] === "session.updated");
    return rows.slice(0, end < 0 ? undefined : end + 1).map(([epoch, round, name]) => `${epoch}.${round}:${name}`).join(" ");
  }
  const kinds = out.trimEnd().split("\n").flatMap((line) => {
    let event: { type?: string; payload?: Record<string, unknown> };
    try { event = JSON.parse(line); } catch { return []; }
    const { type, payload } = event;
    const id = String(payload?.toolCallId ?? "").replace("call_", "#");
    return [`${String(payload?.status ?? payload?.type ?? payload?.kind ?? type)}${id}`];
  });
  if (!kinds.includes("result")) appendFileSync(`${scratch}/order-${program}.err`, `== ${shape}\n${out.slice(0, 2000)}\n${err.slice(0, 4000)}\n`);
  const first = kinds.findIndex((kind) => kind.startsWith("tool_call#"));
  if (first < 0) return `NO TOOL CALL: ${kinds.slice(-6).join(" ")}`;
  const end = kinds.indexOf("session.updated", first);
  return kinds.slice(first, end < 0 ? undefined : end + 1).join(" ");
};
const record = `${here}/order_probe_${ticks ? "ticks" : program}.out`;
const rows = new Map<string, string>(existsSync(record)
  ? readFileSync(record, "utf8").trimEnd().split("\n").map((line) => [(JSON.parse(line) as [string])[0], line]) : []);
for (const shape of shapes) {
  const seen = new Map<string, number>();
  for (let i = 0; i < runs; i++) {
    const order = await run(shape);
    seen.set(order, (seen.get(order) ?? 0) + 1);
  }
  const sorted = [...seen].sort((a, b) => b[1] - a[1]).map(([order, count]) => [count, order]);
  rows.set(shape, JSON.stringify([shape, sorted]));
  writeFileSync(record, [...rows.values()].join("\n") + "\n");
  console.log(`${ticks ? "ticks" : program} ${shape}: ${sorted.length} order(s), ${sorted.map(([count]) => count).join("+")}`);
}
server.stop(true);
process.exit(0);

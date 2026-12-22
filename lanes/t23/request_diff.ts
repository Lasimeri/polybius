// Lane t23 run 3: what differs between the last main request of the original and of the built
// `polybius` in the newest pair of stream_compare.ts runs of one scenario. The names of the data
// root and the scenario directory are mapped; prints at most 60 lines of at most 300 characters.
// Run: ./x js lanes/t23/request_diff.ts <scenario>   (after ./x js lanes/t23/stream_compare.ts <scenario>)
import { readdirSync, readFileSync } from "node:fs";
const scratch = `${process.cwd()}/lanes/t23/scratch`;
const name = process.argv[2] ?? "plain";
const load = (program: string) => {
  const dir = readdirSync(scratch).filter((d) => d.startsWith("stream-") && d.endsWith(`-${program}-${name}`)).sort().at(-1);
  const text = readFileSync(`${scratch}/${dir}/request.json`, "utf8").replaceAll(`${scratch}/${dir}`, "<dir>").replaceAll("." + "zcod" + "ium", "." + "polybius");
  return JSON.parse(text) as { messages: { role: string; content: unknown }[]; tools: { function: { name: string; description: string; parameters: unknown } }[] } & Record<string, unknown>;
};
const out: string[] = [];
const [a, b] = [load("original"), load("polybius")];
const lines = (left: string, right: string, at: string) => {
  if (left === right) return;
  const [l, r] = [left.split("\n"), right.split("\n")];
  const [inL, inR] = [new Set(l), new Set(r)];
  for (const line of l) if (!inR.has(line)) out.push(`${at} - ${line}`);
  for (const line of r) if (!inL.has(line)) out.push(`${at} + ${line}`);
  if (l.length !== r.length) out.push(`${at}: ${l.length} | ${r.length} lines`);
};
const textOf = (content: unknown) => typeof content === "string" ? content : JSON.stringify(content);
out.push(`messages: ${a.messages.map((m) => `${m.role}:${textOf(m.content).length}`).join(" ")} | ${b.messages.map((m) => `${m.role}:${textOf(m.content).length}`).join(" ")}`);
const rest = [...b.messages];
for (const message of a.messages) {
  const same = rest.findIndex((m) => m.role === message.role && textOf(m.content) === textOf(message.content));
  if (same >= 0) { rest.splice(same, 1); continue; }
  const near = rest.findIndex((m) => m.role === message.role && textOf(m.content).slice(0, 40) === textOf(message.content).slice(0, 40));
  if (near < 0) { out.push(`only original: ${message.role} ${textOf(message.content).slice(0, 160)}`); continue; }
  lines(textOf(message.content), textOf(rest[near].content), message.role);
  rest.splice(near, 1);
}
for (const message of rest) out.push(`only polybius: ${message.role} ${textOf(message.content).slice(0, 160)}`);
const names = (request: typeof a) => request.tools.map((tool) => tool.function.name);
if (names(a).join() !== names(b).join()) out.push(`tools: ${names(a)} | ${names(b)}`);
for (const tool of a.tools) {
  const other = b.tools.find((t) => t.function.name === tool.function.name);
  if (!other) continue;
  lines(tool.function.description, other.function.description, tool.function.name);
  if (JSON.stringify(tool.function.parameters) !== JSON.stringify(other.function.parameters)) out.push(`${tool.function.name} parameters differ`);
}
const fields = (request: typeof a) => JSON.stringify({ ...request, messages: 0, tools: 0 });
if (fields(a) !== fields(b)) out.push(`fields: ${fields(a)} | ${fields(b)}`);
for (const line of out.slice(0, 60)) console.log(line.slice(0, 300));
if (out.length > 60) console.log(`... ${out.length - 60} more`);

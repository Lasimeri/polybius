// Rows of packages/services/src/bots/replyFormatter.ts, over values in memory alone. Every key in it
// is INVENTED. No program is started, nothing is opened but the record.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/reply_formatter_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/reply_formatter_probe.ts record
//
// In a value @MARK@ stands for a pictogram of the original and @HALF@ for half a pair of UTF-16 units.
import { existsSync, readFileSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";

// bots/messages.ts of the original is closed: it is neither read nor run. A stand-in takes its place,
// which answers the language that a case names and refuses any other value. The hook is proven on an
// open file with the same filter BEFORE the formatter is imported: where it does not hold, the probe
// ends here and the closed file is not reached.
const standIn = globalThis as unknown as { standInCalls: number };
standIn.standInCalls = 0;
Bun.plugin({
  name: "stand-in for bots/messages.ts",
  setup(build) {
    build.onLoad({ filter: /\/services\/src\/bots\/(messages|statusFormatting)\.ts$/ }, () => ({
      loader: "js",
      contents: `export const isStandIn = true;
export function normalizeBotMessageLocale(locale) {
  globalThis.standInCalls += 1;
  if (locale !== "zh-CN" && locale !== "en-US") throw new Error("a case names no language");
  return locale;
}`,
    }));
  },
});
const proof = await import(`${PACKAGES}/services/src/bots/statusFormatting.ts`);
if (proof.isStandIn !== true) throw new Error("the hook does not hold");
const reply = await import(`${PACKAGES}/services/src/bots/replyFormatter.ts`);
reply.formatBotToolCallReply({ toolId: "id", title: "T", status: "denied" }, { locale: "en-US" });
if (standIn.standInCalls !== 2) throw new Error("the stand-in was not called twice");

type Row = Record<string, unknown>;
const rows: Row[] = [];
const PAIR = "\ud834\udd1e";
const words = (length: number): string => "ab ".repeat(Math.ceil(length / 3)).slice(0, length - 1) + "z";
const dots = (length: number): string => ".".repeat(length);

const tool = (toolCall: Row, options?: Row, more: Row = {}): void => {
  const call = { toolId: "id", ...toolCall };
  rows.push({
    kind: "tool", ...more, toolCall: call, options: options ?? null,
    value: reply.formatBotToolCallSummaryLine(call, options),
    reply: reply.formatBotToolCallReply(call, options),
  });
};
const permission = (request: Row, options?: Row, more: Row = {}): void => {
  const whole = { description: "", kind: "execute", raw: null, ...request };
  rows.push({
    kind: "permission", ...more, request: whole, options: options ?? null,
    value: reply.formatBotPermissionRequestSummary(whole, options),
  });
};
const blocks = (list: Row[], options?: Row, more: Row = {}): void => {
  rows.push({
    kind: "blocks", ...more, blocks: list, options: options ?? null,
    value: reply.formatBotAssistantReplyBlocks(list, options),
  });
};
const extract = (buffer: string, force: boolean | null, more: Row = {}): void => {
  rows.push({
    kind: "extract", ...more, buffer, force,
    value: force === null
      ? reply.extractBotAssistantResponseMessages(buffer)
      : reply.extractBotAssistantResponseMessages(buffer, force),
  });
};
const change = (files: Row[], more: Row = {}): Row => ({
  type: "change-summary",
  changeSummary: { fileCount: files.length, added: 3, removed: 2, files, ...more },
});
const file = (path: string, added = 1, removed = 1): Row => ({ path, added, removed });

const EN = { locale: "en-US" };
const locales: Row[] = [{ locale: "zh-CN" }, EN];
const states = [undefined, "pending", "in_progress", "completed", "failed", "denied", "stopped"];

// The locale and the status.
for (const options of locales) {
  for (const status of states) tool({ title: "T", status }, options);
  permission({ title: "T" }, options);
  for (const word of ["delete", "write", "update", "other"]) {
    permission({ title: "Edit a.txt", description: word, kind: "edit", raw: { path: "a.txt" } }, options);
  }
  blocks([change([file("a.txt")])], options);
  blocks([change(Array.from({ length: 12 }, (_, at) => file(`f${at}.txt`)))], options);
}
for (const status of states) {
  rows.push({ kind: "terminal", status: status ?? null, value: reply.isBotToolCallReplyTerminal(status) });
}

// The title, the input, the line counts and the error of a tool call.
for (const title of [undefined, "", "  ", " a \n b ", "a`b\\c"]) tool({ title }, EN);
for (const input of [
  undefined, null, "", " ", " a \n b ", 5, true, [], ["ls"], {}, { other: "x" }, { command: " " },
  { command: 5, prompt: "p" }, { command: "  ls   -l " }, { command: "a`b\\c`" },
  { prompt: "the prompt", filePath: "the filePath", file_path: "the file_path", path: "the path", command: "the command" },
  { command: " ", path: "the path" }, { filePath: "the filePath", prompt: "the prompt" },
]) {
  tool({ title: "T", input }, EN);
  tool({ title: "T", kind: "edit", input }, EN);
}
for (const [before, after] of [["", ""], ["a", ""], ["", "a"], ["a\nb\n", "a"], ["a", "a\nb\nc"]]) {
  tool({ title: "T", kind: "edit", input: { path: "a.txt", old_string: before, new_string: after } }, EN);
}
tool({ title: "T", kind: "read", input: { old_string: "a", new_string: "b" } }, EN);
tool({ title: "T", input: { old_string: "a", new_string: "b" } }, EN);
tool({ title: "T", kind: "MultiEdit", input: { path: "/w/a.txt" }, output: { oldText: "a", newText: "b\nc" } }, { workspacePath: "/w", ...EN });
tool({ title: "T", kind: "edit", raw: { before: "a\nb", after: "c" } }, EN);
for (const status of ["failed", "completed"]) {
  for (const error of [undefined, "", " ", " a \n b "]) tool({ title: "T", status, error }, EN);
}

// A path and its workspace.
const pairs: [string, string | undefined][] = [
  ["/w/a.txt", undefined], ["/w/a.txt", ""], ["/w/a.txt", " "], ["/w/a.txt", "/w"], ["/w/a.txt", " /w/ "],
  ["/W/A.txt", "/w"], ["/w", "/w"], ["/w/", "/W"], ["/wx/a.txt", "/w"], [" /w/a/ ", "/w"], ["", "/w"],
  ["/", "/w"], ["///", "/w"], ["/a.txt", "/"], ["/a.txt", "//"], ["C:\\w\\a.txt", "C:\\w"], ["C:\\w\\a.txt", "c:/w/"],
  ["a\\b", undefined], ["/w/a\n b.txt", "/w"], ["/\u0130/a.txt", "/\u0130"], ["/\u0130\u0130/abc.txt", "/\u0130\u0130"],
  ["/w/`a`.txt", "/w"],
];
for (const [path, workspacePath] of pairs) {
  const options = { ...EN, workspacePath };
  for (const key of ["path", "file_path", "filePath"]) tool({ title: "T", kind: "edit", input: { [key]: path } }, options);
  tool({ title: "T", kind: "Edit", input: { path } }, options);
  permission({ title: "T", raw: { path } }, options);
  permission({ title: "Edit", kind: "edit", raw: { path } }, options);
  permission({ title: "Edit", kind: "edit", raw: { changes: { [path]: { type: "add" } } } }, options);
}

// The title, the label and the texts of a permission request.
for (const title of [
  undefined, "", " ", "Edit", "edit", "Edit a.txt", "EDIT:  a.txt", "Edit\uff1aa.txt", "Edit:", "Editor a.txt",
  "Edit\u017f a.txt", "Edit-a", "x Edit a.txt", "Edit \n a.txt", "Permission",
]) {
  for (const raw of [null, { path: "/w/b.txt" }, { paths: ["b.txt", "c.txt"] }, { command: "ls" }]) {
    permission({ title, description: "the description", kind: "edit", raw }, { ...EN, workspacePath: "/w" });
  }
  permission({ title, description: "the description", kind: "execute", raw: { path: "/w/b.txt" } }, EN);
}
for (const text of [
  "delete", "deleted", "remove", "removed", "erase", "erased", "unlink", "rm", "write", "wrote", "create", "created",
  "add", "added", "save", "saved", "new", "update", "updating", "updated", "DELETE", "undelete", "rm_x", "farm", "newer",
  "delete new update", "new update", "\u00e9rm", "rm\u00e9", "\u212aadd",
]) {
  for (const request of [
    { title: text }, { title: "Edit", description: text }, { title: "Edit", raw: { path: "a", kind: text } },
    { title: "Edit", raw: { path: "a", title: text } }, { title: "Edit", raw: [{ path: "a", kind: text }] },
  ]) permission({ kind: "edit", raw: { path: "a" }, ...request }, EN);
}
for (const changes of [
  { "a.txt": { type: "add" } }, { "a.txt": { type: "update" } }, { "a.txt": { type: "delete" } }, {},
  { "a.txt": { type: "add" }, "b.txt": { type: "add" } }, { "b.txt": { type: "update" }, "10": { type: "add" }, "2": { type: "add" } },
]) {
  for (const more of [{}, { path: "c.txt" }, { command: "ls" }]) {
    permission({ title: "Edit", kind: "edit", raw: { changes, ...more } }, EN);
    permission({ title: "T", raw: { changes, ...more } }, EN);
  }
}
for (const raw of [
  { input: { command: " a \n b ", args: ["c", 5, true, " d "] } }, { rawInput: "ls  -l" }, { input: "ls" },
  { input: { command: "a`b\\c" } }, { paths: ["a", "b", "c", "d"] }, { paths: ["a", "a", " b "] },
]) permission({ title: "T", raw }, EN);

// Texts around the bounds, and a cut inside a pair.
for (const length of [95, 96, 97, 200]) {
  tool({ title: "T", input: { command: words(length) } }, EN);
  permission({ title: "T", raw: { command: words(length) } }, EN);
}
for (const length of [159, 160, 161, 400]) tool({ title: "T", status: "failed", error: words(length) }, EN);
for (const length of [157, 158, 159, 300]) permission({ title: "T", raw: { path: words(length) } }, EN);
tool({ title: words(300), status: "completed" }, EN);
permission({ title: words(300) }, EN);
for (const lead of [58, 59, 60]) {
  tool({ title: "T", input: { command: `${words(lead)}${PAIR}${words(80)}` } }, EN);
  permission({ title: "T", raw: { command: `${words(lead)}${PAIR}${words(80)}` } }, EN);
}
for (const tail of [29, 30, 31]) tool({ title: "T", input: `${words(80)}${PAIR}${words(tail)}` }, EN);
for (const lead of [155, 156, 157]) {
  tool({ title: "T", status: "failed", error: `${words(lead)}${PAIR}${words(20)}` }, EN);
  permission({ title: "T", raw: { path: `${words(lead - 1)}${PAIR}${words(20)}` } }, EN);
}

// The model's own text.
const long = [
  "", " ", " \r\n ", "a", " a \r\n b ", "a\rb", words(3500), words(3501), dots(3500), dots(3501), dots(7001),
  `${dots(3499)} ${dots(10)}`, `${dots(3500)} ${dots(10)}`, `${dots(3500)}\n${dots(10)}`, `${dots(3501)} ${dots(10)}`,
  `${dots(100)}\n${dots(100)} ${dots(3400)}`, `${dots(100)} ${dots(100)}\n${dots(3400)}`,
  `${dots(3490)}   \n  ${dots(3490)}\n\n`, ` ${dots(3500)} `,
  ...[3498, 3499, 3500].map((lead) => `${dots(lead)}${PAIR}${dots(10)}`),
];
for (const text of long) {
  extract(text, true);
  blocks([{ type: "content", content: text }]);
}
for (const force of [false, null]) for (const text of ["", " a \r\n b ", "a\r"]) extract(text, force);
blocks([]);
blocks([
  { type: "content", content: "one" }, { type: "tool-call", toolCall: { toolId: "id", title: "T", status: "completed" } },
  { type: "content", content: " " }, change([file("a.txt")]), change([]), { type: "content", content: "two" },
], EN);
blocks([{ type: "tool-call", toolCall: { toolId: "id", title: words(3600), status: "completed" } }], EN);
for (const [added, removed] of [[0, 0], [1, 0], [0, 1]]) {
  blocks([change([file("a`b\\c", added, removed)], { added, removed })], EN);
}
blocks([change([file("a")], { fileCount: 0 })], EN);
for (const count of [10, 11]) blocks([change(Array.from({ length: count }, (_, at) => file(`f${at}`)), { fileCount: 99 })], EN);

// The states of the tool calls.
const call = (more: Row): Row => ({
  type: "tool_call", taskId: "t1", traceId: "tr", toolId: "a", kind: "Bash", title: "Run", input: null, raw: null, ...more,
});
const update = (more: Row): Row => ({
  type: "tool_call_update", taskId: "t1", traceId: "tr", toolId: "a", status: "completed", raw: null, ...more,
});
const full = { title: "U", kind: "K", input: { a: 1 }, content: "out", error: "e", raw: { r: 1 }, parentToolUseId: "p" };
for (const events of [
  [call({})], [call({ parentToolUseId: "p", input: { command: "ls" }, raw: { r: 0 } })], [call({ parentToolUseId: null })],
  [update({})], [update(full)], [call({ parentToolUseId: "q", input: "i", raw: "r" }), update({ status: "in_progress" })],
  [call({ parentToolUseId: "q", input: "i", raw: "r" }), update(full)],
  [update(full), update({ status: "failed" })], [update(full), update({ status: "failed", parentToolUseId: null, title: "", error: "" })],
  [update(full), call({})], [call({}), call({ toolId: "b" }), update({}), call({ toolId: "a", title: "again" })],
  [{ type: "agent_message_chunk", taskId: "t1", traceId: "tr", content: "c" }],
]) {
  const map = new Map<string, unknown>();
  for (const event of events) reply.updateBotReplyToolCalls(map, event);
  rows.push({ kind: "update", events, value: [...map.values()], keys: [...map.keys()] });
}

// A key, invented, in every form and through every door.
const K = "Invented1234567890abcdefKEY";
const forms: Record<string, string> = {
  "option and blank": `tool --api-key ${K} run`, "option and equals": `tool --token=${K} run`,
  "-p and blank": `tool -p ${K} run`, "-p joined": `mysql -p${K} base`,
  "-u name and key": `curl -u name:${K} https://host.example.test/a`,
  "variable": `EXAMPLE_API_KEY=${K} tool run`, "variable quoted": `GITHUB_TOKEN="${K}" tool run`,
  "address, name and key": `psql postgres://name:${K}@host.example.test/base`,
  "address, query": `curl "https://host.example.test/a?token=${K}&b=1"`,
  "address, path": `curl https://host.example.test/hooks/${K}`,
  "header": `curl -H "Authorization: Bearer ${K}" https://host.example.test`,
  "json": `curl -d '{"apiKey":"${K}","a":1}' https://host.example.test`,
  "json escaped": `curl -d "{\\"token\\":\\"${K}\\"}" https://host.example.test`,
  "bare": `echo ${K}`, "bare, known beginning": `echo sk-${K}`,
  "option and a line break": `tool --password \\\n  ${K} run`,
  "across the cut at 96": `${words(50)} ${K} ${words(60)}`,
  "across the cut at 160": `${words(145)} ${K} ${words(30)}`,
  "across the cut at 3500": `${dots(3490)}${K} ${dots(20)}`,
  "across the cut at 3500, named": `${dots(3480)} --token ${K} ${dots(20)}`,
};
for (const [form, text] of Object.entries(forms)) {
  const key = (door: string): Row => ({ door, form });
  tool({ title: text }, EN, key("title"));
  tool({ title: "T", input: text }, EN, key("input, a text"));
  for (const name of ["command", "path", "file_path", "filePath", "prompt"]) {
    tool({ title: "T", input: { [name]: text } }, EN, key(`input, ${name}`));
  }
  tool({ title: "T", kind: "edit", input: { file_path: `/w/${text}` } }, { ...EN, workspacePath: "/w" }, key("path of an edit"));
  tool({ title: "T", status: "failed", error: text }, EN, key("error"));
  permission({ title: text }, EN, key("request, title"));
  permission({ description: text }, EN, key("request, description"));
  permission({ title: `Edit ${text}`, kind: "edit", raw: { path: "a.txt" } }, EN, key("request, title of an edit"));
  permission({ title: "T", raw: { input: { command: text } } }, EN, key("request, command"));
  permission({ title: "T", raw: { command: text.split(" ")[0], args: text.split(" ").slice(1) } }, EN, key("request, args"));
  permission({ title: "T", raw: { path: `/w/${text}` } }, { ...EN, workspacePath: "/w" }, key("request, path"));
  permission({ title: "Edit", kind: "edit", raw: { path: text } }, EN, key("request, path of an edit"));
  permission({ title: "T", raw: { changes: { [text]: { type: "add" } } } }, EN, key("request, changes"));
  blocks([change([file(text)])], EN, key("change summary"));
  blocks([{ type: "content", content: text }], EN, key("model's text"));
  blocks([{ type: "tool-call", toolCall: { toolId: "id", title: "T", input: { command: text } } }], EN, key("tool block"));
  extract(text, true, key("model's text, forced"));
}

// A workspace whose own path holds a long id: a path inside it, one outside it, one that only begins
// like it.
const HOME_OF_ID = "/work/a1b2c3d4e5f60718a9b0/repo";
for (const path of [
  `${HOME_OF_ID}/src/a.txt`, HOME_OF_ID, "/other/a1b2c3d4e5f60718a9b0/b.txt", "/other/b.txt", `${HOME_OF_ID}x/src/a.txt`,
]) {
  const options = { ...EN, workspacePath: HOME_OF_ID };
  const at = (door: string): Row => ({ note: "workspace with an id", door });
  tool({ title: "T", kind: "edit", input: { file_path: path } }, options, at("path of an edit"));
  tool({ title: "T", kind: "read", input: { file_path: path } }, options, at("input, file_path"));
  permission({ title: "T", raw: { path } }, options, at("request, path"));
  permission({ title: "Edit", kind: "edit", raw: { path } }, options, at("request, path of an edit"));
  permission({ title: `Edit ${path}`, kind: "edit", raw: { path } }, options, at("request, title of an edit"));
  permission({ title: "T", raw: { changes: { [path]: { type: "add" } } } }, options, at("request, changes"));
  blocks([change([file(path)])], options, at("change summary"));
}

// A value with a blank or a quote in it, as one member of a list of arguments; two neighbouring blocks
// that hold half a key each.
const FIRST = "Firstinvented1234";
const SECOND = "Secondinvented5678";
const secrets = [FIRST, SECOND];
for (const args of [
  ["--password", `${FIRST} ${SECOND}`, "run"], [`--password=${FIRST} ${SECOND}`, "run"],
  ["--password", `${FIRST}"${SECOND}`, "run"], ["--password", `${FIRST}'${SECOND}`, "run"],
  ["--password", `${FIRST}\\" ${SECOND}`, "run"], ["-u", `name:${FIRST} ${SECOND}`], ["-H", `Authorization: Bearer ${FIRST}`, SECOND],
  ["-c", `EXAMPLE_API_KEY="${FIRST} ${SECOND}" tool`], ["plain words", "a", 5, " ", "it's"],
]) {
  for (const name of ["args", "argv", "Arguments"]) {
    permission({ title: "T", raw: { input: { command: "tool", [name]: args } } }, EN, { note: "list of arguments", secrets });
  }
}
blocks([{ type: "content", content: `the key is ${K.slice(0, 13)}` }, { type: "content", content: K.slice(13) }], EN,
  { note: "half a key in each of two blocks" });
extract("one token: ", false, { note: "a name in front of the boundary" });

// Texts beyond a bound of the port: the test makes the same text from its length.
for (const length of [65_536, 65_537]) {
  const text = words(length);
  const beyond = (door: string, value: unknown): void => { rows.push({ kind: "beyond", door, length, value }); };
  beyond("input", reply.formatBotToolCallSummaryLine({ toolId: "id", title: "T", input: { command: text } }, EN));
  beyond("error", reply.formatBotToolCallSummaryLine({ toolId: "id", title: "T", status: "failed", error: text }, EN));
  const request = (more: Row): Row => ({ title: "T", description: "", kind: "execute", raw: null, ...more });
  beyond("command", reply.formatBotPermissionRequestSummary(request({ raw: { command: text } }), EN));
  beyond("path", reply.formatBotPermissionRequestSummary(request({ raw: { path: text } }), EN));
  beyond("title", reply.formatBotToolCallSummaryLine({ toolId: "id", title: text }, EN).length);
  beyond("request title", reply.formatBotPermissionRequestSummary(request({ title: text }), EN).length);
  beyond("model's text", reply.extractBotAssistantResponseMessages(text, true).messages.map((part: string) => part.length));
}

const masked = (value: unknown): unknown => {
  if (typeof value === "string") {
    return value.replace(/\p{Extended_Pictographic}/gu, "@MARK@").replace(/\p{Cs}/gu, "@HALF@");
  }
  if (Array.isArray(value)) return value.map(masked);
  if (typeof value !== "object" || value === null) return value;
  return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, masked(member)]));
};
for (const row of rows) {
  const answers = JSON.stringify([row.value, row.reply ?? null]);
  if ("form" in row) row.passes = answers.includes(K);
  if (Array.isArray(row.secrets)) row.passes = row.secrets.some((secret) => answers.includes(secret));
  row.value = masked(row.value);
  if ("reply" in row) row.reply = masked(row.reply);
}

const mode = process.argv[2];
// A run of "ab " or of dots is held once, by its count: @AB:n@ and @DOT:n@.
const escape = (text: string): string =>
  text.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)
    .replace(/(?:ab ){8,}/g, (run) => `@AB:${run.length / 3}@`)
    .replace(/\.{20,}/g, (run) => `@DOT:${run.length}@`);
const count = (kind: string): number => rows.filter((row) => row.kind === kind).length;
const kinds = [...new Set(rows.map((row) => String(row.kind)))];
const meta = {
  kind: "meta", rows: rows.length, counts: Object.fromEntries(kinds.map((kind) => [kind, count(kind)])),
  language: "the choice of the language is the stand-in's, not the original's: bots/messages.ts is closed",
  standInCalls: standIn.standInCalls,
  taken: "twice: the first record, 1,095 rows, held the choice of the closed file and is void",
};
const text = `${[meta, ...rows].map((row) => escape(JSON.stringify(row))).join("\n")}\n`;
const VOID_BYTES = 798_223;
if (mode === "small") {
  for (const kind of kinds) {
    const row = rows.find((candidate) => candidate.kind === kind);
    console.log(kind, count(kind), escape(JSON.stringify(row?.value)).slice(0, 300));
  }
  console.log("bytes", text.length, "keys that pass", rows.filter((row) => row.passes === true).length);
} else if (mode === "record") {
  const out = new URL("./reply_formatter_probe.out", import.meta.url).pathname;
  if (existsSync(out) && readFileSync(out).length !== VOID_BYTES) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${rows.length + 1}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}

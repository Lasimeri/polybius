// Lane t3, BRIEF-23 part 1: what the ORIGINAL stores for a turn of a configured session (message
// providerId / modelId, the user message's modelSelection, the level, the model-change timeline
// row, the `runtime/model_selection` entry, model_usage) and what it does on a resume when the
// stored selection differs from the configured default (`/resume <id>` inside the program, `-c`
// and `--resume <id>` at start), and when the stored selection is no longer in the registry.
// Runs the command line program's own prompt handler (`createTuiSubmitPrompt`,
// cli/src/tui-prompt-handler.ts) as main.ts prepares it, against a scripted stand-in on 127.0.0.1
// serving two openai-compatible providers of the legacy user file: `local` (m1, path /local/v1,
// the default `local/m1`) and `main` (p1, path /main/v1).
// Run (HOME a fresh scratch directory; the probe works in lanes/t3/scratch/resume-selection):
//   env -i HOME=$PWD/lanes/t3/scratch/resume-selection/<case>-<n> PATH=$PATH TERM=dumb \
//     ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/resume_selection_probe.ts <case>
// Cases: `switch` (turn, /model, turn, /new, /model, /resume, turn, then -c and --resume at
// start), `gone` (a session stored on main/p1, then `main` removed from both provider files,
// then --resume at start and a turn).
import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const here = import.meta.dir;
const scratch = `${here}/scratch/`;
const refuse = (why: string): never => {
  console.log(`REFUSED: ${why}`);
  process.exit(2);
};
const base = process.env.HOME ?? "";
if (!base.startsWith(`${scratch}resume-selection/`) || homedir() !== base) refuse("HOME must be under lanes/t3/scratch/resume-selection");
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
if (existsSync(`${base}/.zcodium`)) refuse("HOME must be a fresh directory");
mkdirSync(`${scratch}resume-selection`, { recursive: true });
process.chdir(`${scratch}resume-selection`);
if (!`${process.cwd()}/`.startsWith(scratch)) refuse("the working directory must be under lanes/t3/scratch");
const wanted = process.argv.slice(2);
if (wanted.length !== 1 || !["switch", "gone", "gone-default", "effort", "agents"].includes(wanted[0]!))
  refuse("name exactly one case: switch, gone, gone-default, effort or agents");
const which = wanted[0]!;

const PK = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const stamp = `${Date.now()}`;
const root = `${scratch}resume-selection/run-${stamp}`;
const ascii = (s: string) => s.replace(/[^\x00-\x7f]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const ids = new Map<string, string>();
const idOf = (raw: string, kind: string) => {
  if (!ids.has(raw)) ids.set(raw, `<${kind}${[...ids.values()].filter((v) => v.startsWith(`<${kind}`)).length + 1}>`);
  return ids.get(raw)!;
};
const mask = (s: string) =>
  ascii(s.split(root).join("<ROOT>").split(base).join("<HOME>"))
    .replace(/sess_[0-9a-f-]{36}/g, (m) => idOf(m, "sess"))
    .replace(/msg_[0-9A-Za-z_-]{8,}/g, "<msg>")
    .replace(/prt_[0-9A-Za-z_-]{8,}/g, "<prt>")
    .replace(/turn_[0-9A-Za-z_-]{8,}/g, "<turn>")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
    .replace(/"(created|completed|updated|start|end|admittedAt|time_created|time_updated)":\d{12,}/g, '"$1":"<ms>"');
const out = (label: string, value: unknown) => console.log(`${label}\t${mask(JSON.stringify(value))}`);
const redact = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(redact);
  if (typeof value !== "object" || value === null) return value;
  return Object.fromEntries(
    Object.entries(value as Record<string, unknown>).map(([k, v]) => [
      k,
      /key|token|secret/i.test(k) && typeof v === "string" ? `<len ${v.length}>` : redact(v),
    ]),
  );
};

// ---- the scripted stand-in ----
let step = "start";
let counter = 0;
const sse = (model: string, content: string) => {
  const head = { id: "chatcmpl-standin", created: 1, model, object: "chat.completion.chunk" };
  return (
    `data: ${JSON.stringify({ ...head, choices: [{ index: 0, delta: { role: "assistant", content }, finish_reason: null }] })}\n\n` +
    `data: ${JSON.stringify({ ...head, choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\n` +
    "data: [DONE]\n\n"
  );
};
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const url = new URL(request.url);
    const body = request.method === "POST" ? JSON.parse((await request.text()) || "{}") : {};
    const tools: string[] = (body.tools ?? []).map((t: { function?: { name?: string } }) => t.function?.name ?? "");
    const fields = Object.fromEntries(Object.entries(body).filter(([k]) => k !== "messages" && k !== "tools"));
    counter++;
    const role = tools.length === 0 ? "aux" : tools.includes("RespondToCoordinator") ? "child" : "main";
    out(`${step}.req${counter}`, { method: request.method, path: url.pathname, role, tools: tools.length, fields });
    if (request.method !== "POST" || !url.pathname.endsWith("/chat/completions")) {
      return url.pathname.endsWith("/models") ? Response.json({ object: "list", data: [] }) : new Response("not found", { status: 404 });
    }
    const model = String(body.model ?? "");
    // Case `agents`: the parent's prompt `Use <type>[ in background].` is answered with an Agent
    // call, a child (it is offered RespondToCoordinator) and the parent after a tool result
    // with a text.
    const messages: Array<{ role: string; content?: unknown }> = body.messages ?? [];
    const textOf = (m: { content?: unknown } | undefined) =>
      typeof m?.content === "string" ? m.content : JSON.stringify(m?.content ?? "");
    const last = messages[messages.length - 1];
    if (which === "agents" && tools.length > 0 && !tools.includes("RespondToCoordinator")) {
      if (last?.role === "tool") out(`${step}.toolResult`, textOf(last).slice(0, 600));
      const asked = last?.role === "user" ? /Use (\S+?)( in background)?\./.exec(textOf(last)) : null;
      if (asked && body.stream === true) {
        const args = JSON.stringify({
          description: `Run ${asked[1]}`,
          prompt: `Do the ${asked[1]} work.`,
          subagent_type: asked[1],
          ...(asked[2] ? { run_in_background: true } : {}),
        });
        const head = { id: "chatcmpl-standin", created: 1, model, object: "chat.completion.chunk" };
        const call = { index: 0, id: `call_${asked[1]}`, type: "function", function: { name: "Agent", arguments: args } };
        return new Response(
          `data: ${JSON.stringify({ ...head, choices: [{ index: 0, delta: { role: "assistant", tool_calls: [call] }, finish_reason: null }] })}\n\n` +
            `data: ${JSON.stringify({ ...head, choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\n` +
            "data: [DONE]\n\n",
          { headers: { "content-type": "text/event-stream" } },
        );
      }
    }
    const content =
      tools.length === 0
        ? "A title"
        : tools.includes("RespondToCoordinator")
          ? "child done"
          : `answer from ${url.pathname.split("/")[1]}/${model}`;
    if (body.stream === true) return new Response(sse(model, content), { headers: { "content-type": "text/event-stream" } });
    return Response.json({
      id: "chatcmpl-standin",
      created: 1,
      model,
      object: "chat.completion",
      choices: [{ index: 0, message: { role: "assistant", content }, finish_reason: "stop" }],
      usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 },
    });
  },
});
const port = server.port;

// ---- the scratch machine ----
const home = base;
const ws = `${root}/ws`;
mkdirSync(`${ws}/.git`, { recursive: true });
const providers = {
  local: {
    kind: "openai-compatible",
    options: { baseURL: `http://127.0.0.1:${port}/local/v1`, apiKey: "any-non-empty-text" },
    models: { m1: { limit: { context: 32768, output: 4096 } } },
  },
  main: {
    kind: "openai-compatible",
    options: { baseURL: `http://127.0.0.1:${port}/main/v1`, apiKey: "placeholder-main" },
    models: { p1: { limit: { context: 65536, output: 8192 } } },
  },
};
const userFile = `${home}/.zcodium/cli/config.json`;
mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
writeFileSync(userFile, `${JSON.stringify({ provider: providers, model: "local/m1" }, null, 2)}\n`);
const personal = `${home}/.zcodium/v2/provider_config.json`;
const showPersonal = (label: string) => {
  if (!existsSync(personal)) return out(`${label}.personal`, null);
  const text = readFileSync(personal, "utf8");
  let parsed: unknown = `<unparsed ${text.length}>`;
  try {
    parsed = redact(JSON.parse(text));
  } catch {}
  out(`${label}.personal`, { bytes: text.length, json: parsed });
};

const { createTuiSubmitPrompt } = await import(`${PK}/cli/src/tui-prompt-handler.ts`);
const { prepareCliProviderRuntimeEnv } = await import(`${PK}/cli/src/provider-runtime-env.ts`);
const baseEnv = { HOME: home, PATH: process.env.PATH ?? "" };
const providerEnv = await prepareCliProviderRuntimeEnv({ argv: ["tui"], env: baseEnv, dataBaseDir: home, entrypoint: `${PK}/cli/src/main.ts` });
type Submit = ((input: string, options: unknown) => Promise<Record<string, unknown>>) & {
  close?: () => Promise<void>;
  getSessionMetadata?: () => Promise<Record<string, unknown>>;
  readSubagents?: (input: unknown) => Promise<unknown>;
};
// What the TUI reads at its start (cli/src/tui-command.ts `loadInitialTuiSessionMetadata`).
const metadata = async (submit: Submit, label: string) => {
  try {
    const m = (await submit.getSessionMetadata?.()) ?? {};
    out(`${label}.metadata`, { model: m.model, thoughtLevel: m.thoughtLevel });
  } catch (error) {
    out(`${label}.metadata`, { threw: error instanceof Error ? error.message : String(error) });
  }
};
const handler = (resume?: Record<string, unknown>): Submit =>
  createTuiSubmitPrompt({ cwd: () => ws, env: { ...baseEnv, ...providerEnv } } as never, { current: "build" } as never, "0.0.0", resume as never) as Submit;
const send = async (submit: Submit, label: string, input: string) => {
  step = label;
  counter = 0;
  let result: Record<string, unknown>;
  try {
    result = await submit(input, {});
  } catch (error) {
    result = { threw: error instanceof Error ? error.message : String(error) };
  }
  out(`${label}.answer`, {
    input,
    response: typeof result.response === "string" ? result.response.slice(0, 600) : result.response,
    model: result.model,
    thoughtLevel: result.thoughtLevel,
    sessionId: result.sessionId,
    selection: result.selection,
    threw: result.threw,
    restored: Array.isArray(result.restoredMessages) ? result.restoredMessages.length : undefined,
  });
  return result;
};
const dbPath = `${home}/.zcodium/cli/db/db.sqlite`;
const dump = (label: string, session: string) => {
  if (!existsSync(dbPath)) return out(`${label}.db`, null);
  const db = new Database(dbPath, { readonly: true });
  try {
    const messages = db.query("select id, data from message where session_id = ? order by sequence, time_created, id").all(session) as Array<{ id: string; data: string }>;
    for (const [index, row] of messages.entries()) {
      const data = JSON.parse(row.data) as Record<string, unknown>;
      const pick = Object.fromEntries(
        ["role", "providerId", "modelId", "modelSelection", "model", "variant", "mode", "agent", "finish", "synthetic", "semantics"].flatMap((k) =>
          data[k] === undefined ? [] : [[k, k === "semantics" ? (data[k] as Record<string, unknown>).kind : data[k]]],
        ),
      );
      const parts = (db.query("select data from part where message_id = ? order by sequence, time_created, id").all(row.id) as Array<{ data: string }>).map(
        (p) => JSON.parse(p.data) as Record<string, unknown>,
      );
      out(`${label}.msg${index}`, { ...pick, parts: parts.map((p) => (p.type === "timeline" ? p : { type: p.type, text: typeof p.text === "string" ? p.text.slice(0, 60) : undefined })) });
      out(`${label}.msg${index}.keys`, Object.keys(data));
    }
    const entries = db.query("select id, type, data from session_entry where session_id = ? order by time_created, id").all(session) as Array<{ id: string; type: string; data: string }>;
    for (const entry of entries) out(`${label}.entry`, { id: entry.id.replace(session, "<s>"), type: entry.type, data: JSON.parse(entry.data) });
    const usage = db.query("select query_source, provider_id, model_id, variant, status from model_usage where session_id = ? order by started_at, id").all(session);
    out(`${label}.model_usage`, usage);
  } finally {
    db.close();
  }
};
const latestSession = (): string => {
  const db = new Database(dbPath, { readonly: true });
  try {
    const row = db.query("select id from session where parent_id is null order by time_updated desc, id limit 1").get() as { id: string } | null;
    return row?.id ?? "";
  } finally {
    db.close();
  }
};

if (which === "agents") {
  // The sidebar's directory (`readSubagents`, what the TUI's subagent section lists) after a
  // child whose selection the registry refuses, then a background child on `local/m1`.
  mkdirSync(`${home}/.zcodium/agents`, { recursive: true });
  const md = (front: string) => `---\n${front}\n---\nYou are the profile's child. Answer briefly.\n`;
  writeFileSync(`${home}/.zcodium/agents/local-nope.md`, md("name: local-nope\ndescription: Names a model local lacks.\nmodel: local/nope"));
  writeFileSync(
    `${home}/.zcodium/agents/on-local.md`,
    md("name: on-local\ndescription: Runs on local/m1 without thinking.\nmodel: local/m1\nthoughtLevel: disabled"),
  );
  const a = handler();
  await send(a, "R1", "Use local-nope.");
  out("R1.subagents", await a.readSubagents?.({}));
  await send(a, "R2", "Use on-local in background.");
  step = "R2.later";
  await Bun.sleep(4000);
  out("R2.subagents", await a.readSubagents?.({}));
  const s1 = latestSession();
  const db = new Database(dbPath, { readonly: true });
  out("R.children", db.query("select title, parent_id is not null as child from session where parent_id = ?").all(s1));
  db.close();
  await a.close?.();
} else if (which === "effort") {
  // A level change alone: what is stored (entry, timeline row, the next turn's messages).
  const a = handler();
  await send(a, "E1", "first prompt");
  await send(a, "E2", "/effort disabled");
  await send(a, "E3", "second prompt");
  const s1 = latestSession();
  dump("E.db", s1);
  await send(a, "E4", "/new");
  await send(a, "E5", "/effort enabled");
  await send(a, "E6", `/resume ${s1}`);
  await send(a, "E7", "third prompt");
  // `/new` after the resume: the stored level of the resumed session, or the default?
  await send(a, "E8", "/new");
  await send(a, "E9", "/effort");
  await send(a, "E10", "fourth prompt");
  await a.close?.();
} else if (which === "switch") {
  const a = handler();
  showPersonal("A.start");
  await send(a, "A1", "first prompt");
  await send(a, "A2", "/model main/p1$disabled");
  showPersonal("A2");
  await send(a, "A3", "second prompt");
  const s1 = latestSession();
  out("A.session", s1);
  dump("A.db", s1);
  await send(a, "B1", "/new");
  await send(a, "B2", "/model local/m1$enabled");
  showPersonal("B2");
  await send(a, "B3", "/model");
  await send(a, "B4", `/resume ${s1}`);
  showPersonal("B4");
  await send(a, "B5", "/model");
  await send(a, "B6", "/effort");
  await send(a, "B7", "third prompt");
  dump("B.db", s1);
  await a.close?.();
  // `-c` at start: the default is still local/m1 enabled, the newest session stored main/p1.
  const c = handler({ continueSession: true });
  await metadata(c, "C0");
  await send(c, "C1", "/model");
  await send(c, "C2", "fourth prompt");
  await metadata(c, "C3");
  await send(c, "C4", "/effort");
  await c.close?.();
  // `--resume <id>` at start.
  const d = handler({ continueSession: false, resumeSessionId: s1 });
  await send(d, "D1", "/model");
  await send(d, "D2", "fifth prompt");
  dump("D.db", s1);
  await d.close?.();
} else {
  const a = handler();
  await send(a, "G1", "/model main/p1$disabled");
  await send(a, "G2", "first prompt");
  const s1 = latestSession();
  out("G.session", s1);
  dump("G.db", s1);
  await a.close?.();
  showPersonal("G.before");
  // Remove `main` from the legacy user file and from the personal provider file.
  writeFileSync(userFile, `${JSON.stringify({ provider: { local: providers.local }, model: "local/m1" }, null, 2)}\n`);
  if (existsSync(personal)) {
    const json = JSON.parse(readFileSync(personal, "utf8")) as Record<string, unknown>;
    const strip = (value: unknown): unknown => {
      const named = (v: unknown) =>
        typeof v === "object" && v !== null && ((v as Record<string, unknown>).id === "main" || (v as Record<string, unknown>).providerId === "main");
      if (Array.isArray(value)) return value.filter((v) => !named(v)).map(strip);
      if (typeof value !== "object" || value === null) return value;
      return Object.fromEntries(Object.entries(value as Record<string, unknown>).filter(([k]) => k !== "main").map(([k, v]) => [k, strip(v)]));
    };
    const next = strip(json) as Record<string, unknown>;
    // `gone-default`: the default for new sessions is a model that still exists.
    if (which === "gone-default") {
      (next.config as Record<string, unknown>).defaultModelSelection = { providerId: "local", modelId: "m1", options: { reasoningLevel: "enabled" } };
    }
    writeFileSync(personal, `${JSON.stringify(next, null, 2)}`);
  }
  showPersonal("G.after");
  const d = handler({ continueSession: false, resumeSessionId: s1 });
  await metadata(d, "H0");
  await send(d, "H1", "/model");
  await send(d, "H2", "/effort");
  await send(d, "H3", "second prompt");
  dump("H.db", s1);
  await d.close?.();
}
server.stop(true);
out("done", which);
process.exit(0);

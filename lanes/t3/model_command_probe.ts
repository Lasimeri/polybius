// Lane t3, BRIEF-22 part 3 (R-CFG-13): the ORIGINAL's `/model` and `/effort` answers and saves.
// Runs the command line program's own prompt handler (`createTuiSubmitPrompt`,
// cli/src/tui-prompt-handler.ts: the command center over the real provider registry runtime and
// its `saveConfiguredDefault`) in a scratch HOME per case; every answer (response, model,
// thoughtLevel) and the personal provider file after it are printed (keys as lengths). No model
// request is made (the commands only read the registry).
// Run (HOME a fresh scratch directory per case; the probe works in lanes/t3/scratch/model-command):
//   env -i HOME=$PWD/lanes/t3/scratch/model-command/<case>-<n> PATH=$PATH TERM=dumb \
//     ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/model_command_probe.ts <case>
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const here = import.meta.dir;
const scratch = `${here}/scratch/`;
const refuse = (why: string): never => {
  console.log(`REFUSED: ${why}`);
  process.exit(2);
};
const base = process.env.HOME ?? "";
if (!base.startsWith(`${scratch}model-command/`) || homedir() !== base) refuse("HOME must be under lanes/t3/scratch/model-command");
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
mkdirSync(`${scratch}model-command`, { recursive: true });
process.chdir(`${scratch}model-command`);

const PK = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const stamp = `${Date.now()}`;
const root = `${scratch}model-command/run-${stamp}`;
const ascii = (s: string) => s.replace(/[^\x00-\x7f]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const mask = (s: string) => ascii(s.split(root).join("<ROOT>").split(base).join("<HOME>"));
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

const { createTuiSubmitPrompt } = await import(`${PK}/cli/src/tui-prompt-handler.ts`);
const { prepareCliProviderRuntimeEnv } = await import(`${PK}/cli/src/provider-runtime-env.ts`);

const llama = {
  provider: {
    local: {
      kind: "openai-compatible",
      options: { baseURL: "http://127.0.0.1:8080/v1", apiKey: "any-non-empty-text" },
      models: { m1: { limit: { context: 32768, output: 4096 } } },
    },
  },
  model: "local/m1",
};
const two = {
  provider: {
    main: {
      kind: "openai-compatible",
      name: "Main server",
      options: { baseURL: "http://127.0.0.1:8081/v1", apiKey: "placeholder-main" },
      models: { p1: { name: "P One", limit: { context: 65536, output: 8192 } } },
    },
    local: llama.provider.local,
  },
  model: "main/p1",
};
type Case = { name: string; config: unknown; commands: string[]; breakPersonalAfter?: number };
const cases: Case[] = [
  {
    name: "llama",
    config: llama,
    commands: ["/model", "/model list", "/effort", "/effort list", "/effort DISABLED", "/effort turbo", "/effort enabled", "/model local/nope", "/model nope", "/model local/m1$disabled", "/model local/m1", "/model local/m1$turbo", "/model  local/m1 "],
  },
  { name: "two", config: two, commands: ["/model", "/model local/m1", "/effort", "/model main/p1$disabled", "/model"] },
  { name: "broken-save", config: llama, commands: ["/model", "/model local/m1", "/effort disabled"], breakPersonalAfter: 1 },
];
// One case per process: the HOME of the run is the case's home (bun's `os.homedir()` does not
// follow a changed HOME variable), a fresh directory per run.
const wanted = process.argv.slice(2);
if (wanted.length !== 1) refuse("name exactly one case: llama, two or broken-save");
if (existsSync(`${base}/.zcodium`)) refuse("HOME must be a fresh directory");
for (const c of cases) {
  if (!wanted.includes(c.name)) continue;
  const home = base;
  const ws = `${root}/ws`;
  mkdirSync(`${ws}/.git`, { recursive: true });
  mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
  writeFileSync(`${home}/.zcodium/cli/config.json`, `${JSON.stringify(c.config, null, 2)}\n`);
  const personal = `${home}/.zcodium/v2/provider_config.json`;
  const show = (label: string) => {
    if (!existsSync(personal)) return out(`${label}.personal`, null);
    const text = readFileSync(personal, "utf8");
    let parsed: unknown = text;
    try {
      parsed = redact(JSON.parse(text));
    } catch {
      parsed = `<unparsed ${text.length}>`;
    }
    out(`${label}.personal`, { bytes: text.length, mode: (statSync(personal).mode & 0o777).toString(8), json: parsed });
  };
  // As cli/src/main.ts prepares them for the TUI: the bundled built-in release and the personal
  // provider file of this HOME.
  const baseEnv = { HOME: home, PATH: process.env.PATH ?? "" };
  const providerEnv = await prepareCliProviderRuntimeEnv({
    argv: ["tui"],
    env: baseEnv,
    dataBaseDir: home,
    entrypoint: `${PK}/cli/src/main.ts`,
  });
  out(`${c.name}.providerEnv`, Object.fromEntries(Object.entries(providerEnv).map(([k, v]) => [k, String(v).split(home).join("<HOME>").split(PK).join("<PK>")])));
  const submit = createTuiSubmitPrompt(
    { cwd: () => ws, env: { ...baseEnv, ...providerEnv } } as never,
    { current: "build" } as never,
    "0.0.0",
  );
  show(`${c.name}.start`);
  let index = 0;
  for (const command of c.commands) {
    if (c.breakPersonalAfter !== undefined && index === c.breakPersonalAfter) {
      writeFileSync(personal, "{bad json\n");
      out(`${c.name}.broke`, personal.slice(home.length));
    }
    index++;
    let result: Record<string, unknown>;
    try {
      result = (await submit(command, {})) as Record<string, unknown>;
    } catch (error) {
      result = { threw: String(error) };
    }
    out(`${c.name}.${JSON.stringify(command)}`, {
      response: result.response,
      model: result.model,
      thoughtLevel: result.thoughtLevel,
      threw: result.threw,
      modelOptions: Array.isArray(result.modelOptions)
        ? (result.modelOptions as Array<Record<string, unknown>>).map((o) => ({ ref: o.ref, label: o.label, providerLabel: o.providerLabel, reasoning: o.reasoning, disabledReason: o.disabledReason }))
        : undefined,
      effortOptions: result.effortOptions,
    });
    show(`${c.name}.${JSON.stringify(command)}`);
  }
  await (submit as { close?: () => Promise<void> }).close?.();
}
out("done", wanted.length > 0 ? wanted : cases.map((c) => c.name));
process.exit(0);

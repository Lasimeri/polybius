// Lane t23 run 2: the ORIGINAL's leaf functions of the headless path, one JSON array per line:
//   ["slash", input, parsed or null]            command-center/slash-commands.ts parseSlashCommand
//   ["skill-prompt", [name, task], text]        buildManualSkillPrompt
//   ["slash-help", [args, custom, mode], text]  formatSlashCommandHelp
//   ["suggestions", [custom, mode], list]       listSlashCommandSuggestions
//   ["reserved", name, boolean]                 bootstrap slash-command-surface.ts
//   ["cli-help", [locale, detected], text]      help.ts
//   ["locale", env, detected or null]           locale.ts detectCliLocale
//   ["display-locale", [locale, detected], x]   locale.ts resolveDisplayLocale
//   ["dotenv", [text, env before], {result, env after}]  env.ts loadCliDotenv (paths relative)
//   ["find-dotenv", start (relative), path or null]
//   ["runtime-env", [env, argv], env after]     env.ts prepareCliRuntimeEnv
//   ["split-args" | "short-text" | "short-id" | "format-time", input, output]  utils.ts
//   ["expand", [args, command], expansion]      custom-command-expand.ts
// Run: ./x js lanes/t23/leaves_probe.ts  (writes lanes/t23/leaves_probe.out)
import { mkdirSync, writeFileSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const cli = `${P}/cli/src`;
const slash = await import(`${cli}/command-center/slash-commands.ts`);
const utils = await import(`${cli}/command-center/utils.ts`);
const envs = await import(`${cli}/env.ts`);
const locales = await import(`${cli}/locale.ts`);
const { formatCliHelp } = await import(`${cli}/help.ts`);
const { expandCliCustomCommandPrompt } = await import(`${cli}/custom-command-expand.ts`);
const surface = await import(`${P}/bootstrap/src/slash-command-surface.ts`);

const LOG: string[] = [];
const say = (kind: string, input: unknown, output: unknown) => LOG.push(JSON.stringify([kind, input, output ?? null]));

const names = ["compact", "expert", "effort", "variant", "dwf", "fork", "help", "init", "workflow", "login", "logout", "locale", "language", "resume", "continue", "new", "clear", "rewind", "mode", "mcp", "plugins", "plugin", "model", "goal", "target", "skill", "compress", "plan", "nothing"];
for (const name of names) say("slash", `/${name}`, slash.parseSlashCommand(`/${name}`));
for (const input of ["hello", "", " /help", "/", "/ help", "/HELP Me  Now ", "/goal\tbuild it\nnow", "/skill  pdf   make a file ", "/skill pdf", "/skill", "/skill\npdf\n\ntask", "/x/y z", "//help", "/goal\u00a0a", "/\u00c9t\u00c9 q"])
  say("slash", input, slash.parseSlashCommand(input));
for (const pair of [["pdf", "make it"], ["pdf", "  "], ["a`b", " x \n y "]]) say("skill-prompt", pair, slash.buildManualSkillPrompt(pair[0], pair[1]));
const custom = { commands: [
  { name: "deploy", description: "Deploys it", argumentHint: "<env>", scope: "project", source: "polybius", path: "/w/deploy.md" },
  { name: "plain", description: "No hint", scope: "user", source: "polybius", path: "/h/plain.md" },
], diagnostics: [], totalDiscovered: 2 };
for (const args of ["", "help", "/HELP", "variant", "deploy", "plain x", "nope", "workflow", "goal"])
  for (const mode of [undefined, "disabled", "onDemand"])
    for (const list of [undefined, custom]) say("slash-help", [args, list ?? null, mode ?? null], slash.formatSlashCommandHelp(args, list, { workflowMode: mode }));
for (const mode of [undefined, "disabled"]) say("suggestions", [custom, mode ?? null], slash.listSlashCommandSuggestions(custom, { workflowMode: mode }));
for (const name of [...names, "/HELP ", " //goal", "", "deploy"]) say("reserved", name, surface.isReservedZCodeSlashCommandName(name));
for (const pair of [[undefined, undefined], ["auto", "zh-CN"], ["zh-CN", undefined], ["fa-IR", "en-US"], ["auto", undefined], [undefined, "zh-CN"]])
  say("cli-help", pair.map((x) => x ?? null), formatCliHelp("1.2.3", pair[0] as never, pair[1] as never));
for (const env of [{}, { LANG: "zh_CN.UTF-8" }, { LANG: "C" }, { LC_ALL: "fa", LANG: "en_US" }, { LANGUAGE: "de:zh" }, { LANG: "de_DE" }])
  say("locale", env, locales.detectCliLocale(env));
for (const pair of [[undefined, "zh-CN"], ["auto", "zh-CN"], ["auto", undefined], ["fa-IR", "zh-CN"]])
  say("display-locale", pair.map((x) => x ?? null), locales.resolveDisplayLocale(pair[0] as never, pair[1] as never));

const dir = `${process.cwd()}/lanes/t23/scratch/leaves-${Date.now()}`;
if (!dir.startsWith("/path/to/polybius-dev/Rust-Port/lanes/t23/")) throw new Error("run from Rust-Port");
let n = 0;
const rel = (path: string | undefined, base: string) => (path === undefined ? null : path.replace(base, "<base>"));
for (const text of [
  "A=1\nB = two words \n", "export A=x\nexport  B=y", "A='s q'\nB=\"d\\nq\\r\"\nC=`b t`", "A=1 # note\nB='#x' # y\nC=#only\n#D=1\nE=a#b",
  "A: yaml\nB:no\nC : z", "A=\nB=''\nC", "A=1\r\nB=2\rC=3", "A=\"multi\nline\"\nB=1", "A.b-c=1\n1X=2\n=3", "A=it's\nB=\"open\nC=3", "  A = 1\n\tB\t=\t2", "A='a\\'b'\nB=\"a\\\"b\"", "SET=file\nNEW=file", "A=1\nA=2", "A=\u00e9\u4e2d", "",
]) {
  const base = `${dir}/dotenv-${n++}`;
  mkdirSync(base, { recursive: true });
  writeFileSync(`${base}/.env`, text);
  const env: Record<string, string> = { SET: "before" };
  const result = envs.loadCliDotenv({ cwd: base, env });
  say("dotenv", [text, { SET: "before" }], { result: { keys: result.keys, loaded: result.loaded, path: rel(result.path, base) }, env });
}
mkdirSync(`${dir}/find/a/.env`, { recursive: true });
mkdirSync(`${dir}/find/a/b`, { recursive: true });
writeFileSync(`${dir}/find/.env`, "X=1\n");
for (const start of ["find", "find/a", "find/a/b", "find/a/b/missing", "find/a/../a/b/"]) say("find-dotenv", start, rel(envs.findDotenv(`${dir}/${start}`), dir));

for (const [env, argv] of [
  [{ A: "1" }, ["bun", "zcode"]],
  [{ NODE_ENV: "production", HTTP_PROXY: "http://p", https_proxy: "http://q", NODE_EXTRA_CA_CERTS: "/c", KEEP: "k" }, ["bun", "zcode"]],
  [{ ZCODE_RUNTIME_ENV: "Test" }, ["bun", "zcode"]],
  [{ ZCODE_RUNTIME_ENV: "bogus" }, ["bun", "zcode"]],
  [{}, ["bun", "/x/packages/cli/src/main.ts"]],
  [{}, ["bun", "C:\\x\\packages\\cli\\src\\main.ts"]],
  [{ ZCODE_STORAGE_DIR: "/s", ZCODE_BETA: "1" }, ["bun", "zcode"]],
] as [Record<string, string>, string[]][]) say("runtime-env", [env, argv], envs.prepareCliRuntimeEnv(env, argv));

for (const input of ["", "  A  B c ", "ONE", "\u00a0X y"]) say("split-args", input, utils.splitArgs(input));
for (const input of [["a  b\nc", 10], ["abcdefghij", 5], ["abcdef", 2], ["\ud83d\ude00\ud83d\ude00\ud83d\ude00", 5]] as [string, number][]) say("short-text", input, utils.shortText(...input));
for (const input of ["short", "123456789012345678", "1234567890123456789"]) say("short-id", input, utils.shortId(input));
for (const input of [0, 1797928432658, "2026-12-22T03:04:05Z", "junk"]) say("format-time", input, utils.formatTime(input));
const command = (content: string, extra = {}) => ({ content, metadata: { name: "deploy", scope: "project", source: "polybius", ...extra } });
for (const [args, cmd] of [
  ["", command("Body")], ["one two", command("Body  \n")], ["one 'two three' \"f\\\"o\" tail\\", command("A $1 B $2 C $3 D $4 E $5")],
  [" all of it ", command("Do $ARGUMENTS and $ARGUMENTS")], ["$1 x", command("Do $ARGUMENTS then $2")], ["a", command("Zero $0 ten $10")],
  ["a", command("Skills", { skills: ["pdf", "docx"] })], ["a", command("Run !`ls -la` now $1")], ["$& $1", command("X $ARGUMENTS")],
] as [string, ReturnType<typeof command>][]) say("expand", [args, cmd], expandCliCustomCommandPrompt({ args, command: cmd as never }));

writeFileSync(`${process.cwd()}/lanes/t23/leaves_probe.out`, LOG.join("\n") + "\n");
const counts: Record<string, number> = {};
for (const line of LOG) { const kind = JSON.parse(line)[0]; counts[kind] = (counts[kind] ?? 0) + 1; }
console.log(LOG.length, JSON.stringify(counts));

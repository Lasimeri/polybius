// Lane t23 run 13: the ORIGINAL's cli/src/skills-command.ts and commands-command.ts with fixed
// answers of the bootstrap functions (their own dependency seams).
// First line: the answers, { skills: { name: answer }, commands: { name: answer } }.
// Then one JSON object per line: { command, args, options, answer, exit, stdout, stderr, call }
//   answer: the name of the fixed answer; "fail" throws an Error, "fail-text" throws a string.
//   call: [ "list" | "inspect", its input without env ] or null.
//   A stack (option verbose) is recorded as its first line and STACK.
// The working directory is /w/project; nothing is read or written there. The record is ASCII.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/list_commands_probe.ts
import { writeFileSync } from "node:fs";
type Json = any;
Bun.plugin({
  name: "bun has no node:sea",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src";
const { runSkillsCommand } = await import(`${SRC}/skills-command.ts`);
const { runCommandsCommand } = await import(`${SRC}/commands-command.ts`);
const skill = (name: string, more: Json = {}) => ({
  name, description: `about ${name}`, path: `/s/${name}/SKILL.md`, directory: `/s/${name}`, rootPath: "/s", scope: "project", source: "zcode",
  safeToAutoLoad: true, frontmatterKeys: ["name", "description"], policy: { allowImplicitInvocation: true }, ...more,
});
const skillDiagnostics = [
  { code: "skill_missing_name", severity: "error", message: "no name", path: "/s/x/SKILL.md" },
  { code: "skill_scan_failed", severity: "warning", message: "no \"scan\"", skillName: "x" },
  { code: "skill_read_failed", severity: "warning", message: "", path: "", skillName: "" },
];
const FULL = skill("full", { whenToUse: "at times", pluginName: "plug", pluginId: "plug@m", qualifiedName: "plug:full", scope: "user", source: "plugin", safeToAutoLoad: false, frontmatterKeys: [] });
const HOLLOW = skill("hollow", { description: "", whenToUse: "", pluginName: "", qualifiedName: "", scope: "system", source: "bundled" });
const content = (metadata: Json, more: Json = {}) => ({ metadata, content: "line 1\nline 2\n", baseDirectory: "/s/base", bytesRead: 14, sizeBytes: 14, truncated: false, ...more });
const command = (name: string, more: Json = {}) => ({
  name, description: `about ${name}`, allowedTools: [], disableNonInteractive: false, frontmatterKeys: ["description"], path: `/c/${name}.md`, rootPath: "/c",
  scope: "project", skills: [], source: "zcode", ...more,
});
const commandDiagnostics = [
  { code: "custom_command_read_failed", severity: "error", message: "cannot read", path: "/c/x.md" },
  { code: "custom_command_scan_failed", severity: "warning", message: "no scan", commandName: "x" },
  { code: "custom_command_too_large", severity: "warning", message: "", path: "", commandName: "" },
];
const RICH = command("rich", { argumentHint: "<what>", allowedTools: ["Bash", "Read"], skills: ["s1", "s2"], model: "m", disableNonInteractive: true, scope: "user", source: "plugin", frontmatterKeys: [] });
const EMPTY = command("empty", { description: "", argumentHint: "", model: "", allowedTools: [""], source: "agents" });
const body = (metadata: Json, more: Json = {}) => ({ metadata, content: "Say $1\n", bytesRead: 7, sizeBytes: 7, truncated: false, ...more });
const ANSWERS: Record<string, Record<string, Json>> = {
  skills: {
    none: { skills: [], diagnostics: [], totalDiscovered: 0 },
    "none-diagnosed": { skills: [], diagnostics: skillDiagnostics, totalDiscovered: 3 },
    one: { skills: [skill("one")], diagnostics: [], totalDiscovered: 1 },
    all: { skills: [skill("one"), FULL, HOLLOW, skill("lines", { description: "a\nb", whenToUse: "\u00fc" })], diagnostics: skillDiagnostics, totalDiscovered: 7 },
    plain: { diagnostics: [], skill: content(skill("one")) },
    full: { diagnostics: skillDiagnostics, skill: content(FULL, { bytesRead: 5, sizeBytes: 100, truncated: true }) },
    hollow: { diagnostics: [], skill: content(HOLLOW, { content: "", bytesRead: 0, sizeBytes: 0 }) },
  },
  commands: {
    none: { commands: [], diagnostics: [], totalDiscovered: 0 },
    "none-diagnosed": { commands: [], diagnostics: commandDiagnostics, totalDiscovered: 3 },
    one: { commands: [command("one")], diagnostics: [], totalDiscovered: 1 },
    all: { commands: [command("one"), RICH, EMPTY, command("lines", { description: "a\nb \u00fc" })], diagnostics: commandDiagnostics, totalDiscovered: 7 },
    plain: { diagnostics: [], command: body(command("one")) },
    full: { diagnostics: commandDiagnostics, command: body(RICH, { bytesRead: 5, sizeBytes: 100, truncated: true }) },
    hollow: { diagnostics: [], command: body(EMPTY, { content: "", bytesRead: 0, sizeBytes: 0 }) },
  },
};
const OPTIONS: Json[] = [{}, { json: true }, { verbose: true }, { json: true, verbose: true }];
const cases: [string[], Json, string][] = [];
for (const options of OPTIONS) {
  for (const answer of ["none", "none-diagnosed", "one", "all", "fail", "fail-text"]) cases.push([["list"], options, answer]);
  for (const answer of ["plain", "full", "hollow", "fail", "fail-text"]) cases.push([["inspect", "some"], options, answer]);
}
for (const args of [[], ["list", "more"], ["list", ""], ["inspect"], ["inspect", ""], ["inspect", "  "], ["inspect", "\ufeff\u00a0"], ["inspect", "a", "b"], ["inspect", " a "], ["other"], [""], ["List"], ["other", "more"]])
  cases.push([args, {}, args[0] === "inspect" ? "plain" : "one"]);
cases.push([["other"], { json: true, verbose: true }, "one"]);
const LOG: string[] = [];
const say = (row: Json) => LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
say(ANSWERS);
for (const [name, run] of [["skills", runSkillsCommand], ["commands", runCommandsCommand]] as [string, Json][]) {
  for (const [args, options, answer] of cases) {
    let [stdout, stderr] = ["", ""];
    let call: Json = null;
    const seam = (kind: string) => async ({ env, ...input }: Json) => {
      call = [kind, input];
      if (answer === "fail") throw new Error("it broke");
      if (answer === "fail-text") throw "only a text";
      return ANSWERS[name]![answer];
    };
    const exit = await run(
      { argv: [name, ...args], stdout: { write: (text: string) => { stdout += text; return true; } }, stderr: { write: (text: string) => { stderr += text; return true; } } },
      options,
      { cwd: () => "/w/project", env: {}, listSkills: seam("list"), inspectSkill: seam("inspect"), listCustomCommands: seam("list"), inspectCustomCommand: seam("inspect") },
      args,
    );
    stderr = stderr.replace(/(\n {4}at .*)+/, "\nSTACK");
    say({ command: name, args, options, answer, exit, stdout, stderr, call });
  }
}
writeFileSync(`${process.cwd()}/lanes/t23/list_commands_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length - 1} rows, ${LOG.join("\n").length} characters`);

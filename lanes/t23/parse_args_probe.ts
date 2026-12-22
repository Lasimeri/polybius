// Lane t23: the original's argument parser (`parseGlobalArgs` of cli/src/arguments.ts, node:util
// parseArgs under bun) on edge cases, `extractDisallowedToolsArgs`, `isProtocolServerInvocation`
// and `normalizeWorkflowModeOption`. One JSON array per line:
//   ["args", argv, {values, positionals, disallow}]  or  ["args", argv, {error}]
//   ["protocol", argv, boolean]
//   ["workflow-mode", value, {mode} or {error}]
// Run: ./x js lanes/t23/parse_args_probe.ts  (writes lanes/t23/parse_args_probe.out)
import { writeFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src";
const { parseGlobalArgs, extractDisallowedToolsArgs, isProtocolServerInvocation } = await import(`${R}/arguments.ts`);
const { normalizeWorkflowModeOption } = await import(`${R}/workflow-mode.ts`);
const cases: string[][] = [
  ["-p", "hi"],
  ["--prompt=hi", "--json"],
  ["-phi"],
  ["-p"],
  ["--prompt"],
  ["-p", "--json"],
  ["-p", "-x"],
  ["-p", "-"],
  ["--bogus"],
  ["-z"],
  ["--json=1"],
  ["-p", "a", "-p", "b"],
  ["-cf", "-p", "x"],
  ["-cp", "x"],
  ["tui", "extra", "--", "-p", "y"],
  ["--attach", "a.png", "--attach=b.txt", "-p", "x"],
  ["--no-color", "-p", "x", "--mode", "plan", "--output-format", "json"],
  ["-p", "x", "--disallowed-tools", "Bash", "web_search(a, b)", "--json"],
  ["-p", "x", "--disallowedTools"],
  ["-p", "x", "--disallowedTools=Read,Write Bash(ls -la),Read"],
  // run 2: the edges
  [],
  [""],
  ["-"],
  ["---"],
  ["--=x"],
  ["--json="],
  ["--prompt="],
  ["-p", ""],
  ["-p", "--"],
  ["-p", "--", "x"],
  ["-p=hi"],
  ["-pc"],
  ["-cz"],
  ["-zc"],
  ["-fcp"],
  ["-cp"],
  ["-cp", "-x"],
  ["-ap", "-x"],
  ["-c=1"],
  ["--continue=1"],
  ["--attach"],
  ["--attach", "-x"],
  ["--cwd", "--json"],
  ["--bogus=1"],
  ["--no-json"],
  ["--PROMPT", "x"],
  ["-p", "a b=c"],
  ["--prompt=a=b"],
  ["-p", "x", "more", "--json", "even"],
  ["-\u00e9"],
  ["-p\u00e9\ud83d\ude00"],
  ["-\ud83d\ude00"],
  ["--sparse", "a", "--sparse", "b", "-s", "user", "-a"],
  ["--disallowed-tools", "a(b", "c)", "-p", "x"],
  ["--disallowed-tools= , ,", "-p", "x"],
  ["--disallowed-tools=", "-p", "x"],
  ["--disallowedTools=a\nb", "-p", "x"],
  ["--disallowed-tools", "a\tb", "a\tb", "web_search", "WebSearch"],
  ["--disallowed-tools", "-"],
  ["--disallowed-tools", "Bash", "--disallowedTools", "Read", "-p", "x"],
  ["--", "--disallowed-tools", "x"],
  ["--prompt", "-x"],
  ["-fpx"],
  ["-fpzc", "y"],
  ["-as"],
  ["-as", "user"],
  ["-\u00e9c"],
  ["-c\u00e9"],
  ["-ps", "x"],
];
const LOG: string[] = [];
const say = (row: unknown) => { const line = JSON.stringify(row); LOG.push(line); console.log(line); };
for (const argv of cases) {
  try {
    const extracted = extractDisallowedToolsArgs(argv);
    const parsed = parseGlobalArgs(extracted.args);
    say(["args", argv, { values: parsed.values, positionals: parsed.positionals, disallow: extracted.toolDisallowlist ?? null }]);
  } catch (error) {
    say(["args", argv, { error: (error as Error).message }]);
  }
}
const protocol: string[][] = [
  ["app-server"], ["agent-server"], ["--prompt", "app-server"], ["agent-server", "--bogus"],
  ["--bogus", "app-server"], ["app-server", "-h"], ["app-server", "--target", "x"], ["-v", "app-server"],
  ["--cwd", "app-server"], ["--stdio", "app-server"], ["tui", "app-server"], [],
];
for (const argv of protocol) say(["protocol", argv, isProtocolServerInvocation(argv)]);
for (const value of [undefined, "disabled", "onDemand", "alwaysOn", "ondemand", "x", "", " onDemand "]) {
  try { say(["workflow-mode", value ?? null, { mode: normalizeWorkflowModeOption(value) ?? null }]); }
  catch (error) { say(["workflow-mode", value ?? null, { error: (error as Error).message }]); }
}
writeFileSync(`${process.cwd()}/lanes/t23/parse_args_probe.out`, LOG.join("\n") + "\n");

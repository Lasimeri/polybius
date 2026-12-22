// Lane t23 run 5: the ORIGINAL's bootstrap/src/{skill-command-overrides, builtin-workflow-command,
// builtin-prompt-command}.ts. One JSON array per line:
//   ["disabled", overrides, paths]                       collectDisabledPaths
//   ["workflow-command", BUILTIN_WORKFLOW_COMMAND]
//   ["expand", args, prompt]                             expandBuiltinWorkflowCommandPrompt
//   ["resolve", input, options, invocation | null]       resolveZCodeBuiltinPromptCommandInvocation
// Run: ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/builtin_commands_probe.ts
//   (writes lanes/t23/builtin_commands_probe.out)
import { writeFileSync } from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const { collectDisabledPaths } = await import(`${SRC}/skill-command-overrides.ts`);
const workflow = await import(`${SRC}/builtin-workflow-command.ts`);
const { resolveZCodeBuiltinPromptCommandInvocation: resolve } = await import(`${SRC}/builtin-prompt-command.ts`);
const LOG: string[] = [];
const say = (row: unknown) => LOG.push(JSON.stringify(row));
for (const overrides of [null, {}, { "/b": { enable: false }, "/a": { enable: true }, "/c": {}, "/a2": { enable: false }, "7": { enable: false } }])
  say(["disabled", overrides, collectDisabledPaths(overrides ?? undefined)]);
say(["workflow-command", workflow.BUILTIN_WORKFLOW_COMMAND]);
for (const args of ["", "review the code", "a $ARGUMENTS b", "  spaced  ", "line\nbreak", "$1 `x` !`ls`"]) say(["expand", args, workflow.expandBuiltinWorkflowCommandPrompt(args)]);
const cwd = { workingDirectory: "/w/project" };
for (const [input, options] of [
  ["/init", cwd], ["  /INIT  ", cwd], ["/init focus on tests\nand docs  ", cwd], ["/init", { workingDirectory: "/w/a b/../c/" }],
  ["/workflow", cwd], ["/workflow do it", cwd], ["/Workflow do it", { ...cwd, dynamicWorkflowEnabled: true }], ["/workflow do it", { ...cwd, dynamicWorkflowEnabled: false }],
  ["/init x", { ...cwd, dynamicWorkflowEnabled: false }], ["/other", cwd], ["init", cwd], ["", cwd], ["/", cwd], ["/ init", cwd], ["//init", cwd], ["text /init", cwd], ["/init\u00a0nbsp", cwd],
] as [string, object][]) say(["resolve", input, options, resolve(input, options) ?? null]);
writeFileSync(`${process.cwd()}/lanes/t23/builtin_commands_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows`);

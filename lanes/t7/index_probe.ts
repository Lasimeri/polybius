// The names registerBuiltInTools hands the registry, in order, for several option sets.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/index_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { registerBuiltInTools, builtInTools, isDynamicWorkflowToolName } = await import(
  `${C}/core/src/tool/handlers/index.ts`
);

console.log(`all\t${builtInTools.map((e: any) => e.metadata.name).join(",")}`);
const cases: [string, object][] = [
  ["default", {}],
  ["everything", {
    includeAgent: true, includeSendMessage: true, includeRespondToCoordinator: true,
    includeSubmitResult: true, includeEscalate: true, includeWorkflow: true,
    includeAutomation: true, includeOffPeak: true, includeNodeRepl: true,
  }],
  ["embedded+noskill", { embeddedSearchEnabled: true, includeSkill: false }],
  ["allowed", { allowedTools: ["Read", "Bash", "Agent", "Skill", "Grep", "Nope"], includeAgent: true }],
  ["disallowed", { disallowedTools: ["Bash(git:*)", "Edit", " Write ", "Task"], includeAgent: true }],
  ["dwf-off", { includeDynamicWorkflow: false, includeAgent: true, includeSendMessage: true }],
  ["silent+empty-lists", { allowedTools: [], disallowedTools: [], silentDuplicateWarnings: true }],
  ["silent", { allowedTools: ["Read", "Edit"], silentDuplicateWarnings: true }],
];
for (const [label, options] of cases) {
  const seen: string[] = [];
  const flags: string[] = [];
  registerBuiltInTools(
    { register: (entry: any, o: any) => { seen.push(entry.metadata.name); flags.push(String(o?.silentDuplicateWarning)); } },
    options,
  );
  console.log(`${label}\t${seen.join(",")}\t${[...new Set(flags)].join(",")}`);
}
console.log(`dyn\t${["CreateWorkflow", "ListModels", "Workflow", "Agent"].map(isDynamicWorkflowToolName).join(",")}`);

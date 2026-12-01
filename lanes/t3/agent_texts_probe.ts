// BRIEF-6 part 1 of lane t3: the model-visible texts of the Agent tool and of a subagent's
// request, from the original's own functions with fixed inputs: the general-purpose and Explore
// prompts, the subagent notes and environment block, the child's context (system messages and
// meta user bodies) for a general-purpose child with instructions and date and for an Explore
// child without them, the result texts of a completed and a launched agent, the Task alias.
// Writes lanes/t3/agent_texts.json (read by the zc-core tests: subagent::context_builder,
// subagent::explore, tool::handlers::agent) and prints one summary line per text.
// Run: ./x js lanes/t3/agent_texts_probe.ts
import { writeFileSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const agent = await import(`${P}/core/src/tool/handlers/agent.ts`);
const { createSubagentContextBuilder } = await import(`${P}/core/src/subagent/context-builder.ts`);
const { buildExploreAgentPrompt } = await import(`${P}/core/src/subagent/explore.ts`);
const { buildGeneralPurposeSystemPrompt } = await import(`${P}/core/src/subagent/general-purpose.ts`);
const { buildSubagentCommonNotes, buildSubagentEnvironmentContext } = await import(
  `${P}/core/src/subagent/system-prompt.ts`
);

const envInfo = {
  cwd: "/work/project",
  platform: "linux",
  shell: "zsh",
  osVersion: "Linux 6.0.0",
  nodeVersion: "v0",
  isGitRepository: true,
};
const model = { providerId: "polybius", modelId: "test-model" };
const instructions = {
  filePath: "/home/user/CLAUDE.md",
  fileName: "CLAUDE.md",
  content: "Be brief.\n",
  bytesRead: 10,
  sizeBytes: 10,
  truncated: false,
  sources: [
    {
      scope: "user",
      filePath: "/home/user/CLAUDE.md",
      fileName: "CLAUDE.md",
      content: "Be brief.\n",
      bytesRead: 10,
      sizeBytes: 10,
      truncated: false,
    },
  ],
};
const build = (config: Record<string, unknown>) => {
  const built = createSubagentContextBuilder(config).build();
  return {
    system: built.systemMessages.map((m: { content: string }) => m.content),
    meta: built.metaUserAttachments.map((a: { source: string; content: string }) => [a.source, a.content]),
    sections: built.sections.map((s: { source: string; chars: number; tokens: number }) => [s.source, s.chars, s.tokens]),
  };
};
const format = (output: unknown) => agent.agentToolEntry.formatModelContent(output);
const completed = {
  status: "completed",
  agentId: "agent_1",
  agentType: "general-purpose",
  description: "Make a file",
  prompt: "p",
  content: [
    { type: "text", text: "First." },
    { type: "text", text: "Second." },
  ],
  totalToolUseCount: 1,
  totalDurationMs: 77,
  totalTokens: 4,
};
const launched = {
  status: "async_launched",
  isAsync: true,
  agentId: "agent_2",
  agentType: "Explore",
  description: "Look around",
  prompt: "Look.",
  childSessionId: "sess_subagent_agent_2",
  backgroundTaskId: "agent_2",
  outputFile: "/out/agent_2/output.txt",
  canReadOutputFile: true,
};
const texts = {
  generalPurpose: buildGeneralPurposeSystemPrompt(),
  explore: buildExploreAgentPrompt({}),
  exploreEmbedded: buildExploreAgentPrompt({ embeddedSearchEnabled: true }),
  notes: buildSubagentCommonNotes(),
  environment: buildSubagentEnvironmentContext({ agentPrompt: "x", envInfo, model }),
  environmentNoModel: buildSubagentEnvironmentContext({
    agentPrompt: "x",
    envInfo: { ...envInfo, isGitRepository: false },
  }),
  childGeneralPurpose: build({
    agentPrompt: buildGeneralPurposeSystemPrompt(),
    envInfo,
    model,
    currentDate: "2026-12-01",
    userInstructions: instructions,
  }),
  childExplore: build({ agentPrompt: buildExploreAgentPrompt({}), envInfo }),
  childEmptyPrompt: build({ agentPrompt: "  \n", envInfo, currentDate: "2026-12-01" }),
  resultCompleted: format(completed),
  resultEmpty: format({ ...completed, content: [{ type: "text", text: " \n" }], totalTokens: undefined }),
  resultLaunched: format(launched),
  resultLaunchedNoRead: format({ ...launched, canReadOutputFile: false }),
  resultUnparsed: format({ status: "completed" }),
  resultString: format("plain"),
  descriptionWithWorkflow: agent.createAgentToolEntry().metadata.description,
  descriptionNoWorkflow: agent.createAgentToolEntry({ dynamicWorkflowEnabled: false }).metadata.description,
  taskDescription: agent.taskToolEntry.metadata.description,
  taskMetadata: {
    name: agent.taskToolEntry.metadata.name,
    shouldDefer: agent.taskToolEntry.metadata.shouldDefer,
    providerVisible: agent.taskToolEntry.metadata.providerVisible,
    capability: agent.taskToolEntry.capability,
  },
  agentMetadata: agent.agentToolEntry.metadata,
  agentPermission: agent.agentToolEntry.permission,
  cancellation: agent.agentToolEntry.cancellation.userVisibleMessage,
};
// Every character outside ASCII is written as a JSON escape (the dashes U+2014 and the Chinese
// words of the workflow line), so that the file holds none of them literally.
const ascii = JSON.stringify(texts, null, 1).replace(
  /[^\x00-\x7e]/g,
  (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
writeFileSync(`${process.cwd()}/lanes/t3/agent_texts.json`, `${ascii}\n`);
for (const [key, value] of Object.entries(texts)) {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  console.log(`${key}\t${text.length}\t${JSON.stringify(text.slice(0, 60))}`);
}

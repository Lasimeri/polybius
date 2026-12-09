// Run 6 probe of lane t6: prints the values the Rust tests pin.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";

const rprm = await import(`${ROOT}/runtime/helpers/runtime-provider-request-messages.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

const model = {
  providerId: "test",
  modelId: "m",
  properties: { supportsToolCall: true, supportsMidConversationSystem: false },
};
const tool = (name: string) => ({ name, description: name, inputSchema: { type: "object" } });
const tools = [tool("Read"), tool("ToolSearch"), tool("DeferredToolCall"), tool("mcp__s__t")];
const entries = [{ message: { role: "user", content: "hello" } }];
for (const mode of [undefined, "off", "local"]) {
  const prepared = rprm.prepareRuntimeProviderRequest(
    { config: { toolSearch: mode === undefined ? undefined : { mode } } },
    { model, tools, entries, prompt: "summarize", applyCacheControl: false },
  );
  out(`prep ${mode ?? "none"}`, {
    tools: prepared.request.tools.map((t: { name: string }) => t.name),
    toolSearchEnabled: prepared.request.toolSearchEnabled,
    reason: prepared.reason,
    mode: prepared.toolSearch.mode,
    entries: prepared.entries.length,
    messages: prepared.request.messages,
    loaded: [...prepared.loadedToolCallIds],
  });
}

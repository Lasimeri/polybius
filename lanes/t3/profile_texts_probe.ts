// Texts of the profile work (lane t3, BRIEF-17 part 1) from the original's functions with fixed
// inputs: resolveSubagentSelection's results and failures. Non-ASCII is printed as JSON escapes.
// Run: ./x js lanes/t3/profile_texts_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { resolveSubagentSelection } = await import(`${R}/core/src/runtime/helpers/subagent-selection.ts`);
const ascii = (value: unknown) =>
  JSON.stringify(value).replace(/[^\x00-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => console.log(`${label}\t${ascii(value)}`);
const sel = (providerId: string, modelId: string) => ({ providerId, modelId });
const attempt = (label: string, input: Record<string, unknown>) => {
  try {
    out(label, resolveSubagentSelection(input));
  } catch (error) {
    out(label, { error: error instanceof Error ? error.message : String(error) });
  }
};
attempt("sel.inherited", { parentSelection: sel("zai", "glm-4.6") });
attempt("sel.named", { profileSelection: sel("zai", "glm-alt"), parentSelection: sel("zai", "glm-4.6") });
attempt("sel.override", { profileSelection: sel("zai", "glm-alt"), parentSelection: sel("zai", "glm-4.6"), overrideSelection: sel("zai", "glm-4.6") });
attempt("sel.providerNotFound", {
  profileSelection: sel("nowhere", "none"),
  parentSelection: sel("zai", "glm-4.6"),
  resolveSelection: () => ({ effectiveSelection: null, selectionIssue: "provider-not-found" }),
});
attempt("sel.nothing", {});

// What the original's getInitialInputValidationModelContent answers for each branch.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/validation_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { getInitialInputValidationModelContent } = await import(`${C}/core/src/tool/executor/validation.ts`);
const { CoreErrorType, createCoreError } = await import(`${C}/contracts/src/index.ts`);

const failure = (type: string, content?: unknown) =>
  createCoreError(type, "Tool input failed inputSchema validation", {
    context: { errors: ["e"], ...(content === undefined ? {} : { initialInputValidationModelContent: content }) },
    recoverable: true,
  });
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
show("with content", getInitialInputValidationModelContent(failure(CoreErrorType.ToolExecutionFailed, "fix x")));
show("other type", getInitialInputValidationModelContent(failure(CoreErrorType.ToolTimeout, "fix x")));
show("not a string", getInitialInputValidationModelContent(failure(CoreErrorType.ToolExecutionFailed, 1)));
show("absent", getInitialInputValidationModelContent(failure(CoreErrorType.ToolExecutionFailed)));
show("plain error", getInitialInputValidationModelContent(new Error("not a core error")));

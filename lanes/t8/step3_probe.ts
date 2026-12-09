// Lane t8, step 3: the original's error payload projection and tool input normalization.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const E = await import(`${R}/core/src/errors/error-payload.ts`);
const N = await import(`${R}/core/src/tool/input-normalization.ts`);
const { globToolEntry } = await import(`${R}/core/src/tool/handlers/glob.ts`);
const { createCoreError } = await import(`${R}/contracts/src/errors/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

const deepChain = (n: number): Record<string, unknown> => {
  let node: Record<string, unknown> = { message: `m${n}` };
  for (let i = n - 1; i >= 0; i -= 1) node = { message: `m${i}`, cause: node };
  return node;
};
const longText = "word ".repeat(150);
const errorCases: Array<[string, unknown, string | undefined]> = [
  ["undefined", undefined, undefined],
  ["string", "boom", undefined],
  ["plain", { message: "  boom  \n  x" }, undefined],
  ["fallback_ws", null, "  a \t b  "],
  ["fallback_blank", {}, "   "],
  ["wrapper_chain", {
    message: "Outer",
    errorPayloadRole: "wrapper",
    code: "OUTER",
    context: { code: "CTX", providerId: "zai", modelId: "glm", statusCode: 429, retryable: true, reason: "rate limited", requestId: "r1" },
    cause: { message: "Inner failure", code: "1302", detail: " d  1 ", retryable: false, cause: { message: "deep", errorDetails: "ed" } },
  }, undefined],
  ["context_role", {
    message: "Wrapped",
    context: { errorPayloadRole: "wrapper", providerCode: 0, status: 503, errorPhase: "stream", exceptionKind: "transport", transport: "sse", source: "provider", providerKind: "openai" },
    lastError: { message: "Last", providerCode: 1214, details: "x" },
  }, undefined],
  ["invalid_attr", {
    message: "Bad",
    context: { statusCode: 99, errorPhase: "nope", exceptionKind: "nope", transport: "tcp", source: "user", reason: "r".repeat(200), retryable: "yes", code: 7, provider: "p", model: "m" },
    error: { message: "Bad" },
  }, undefined],
  ["falsy_cause", { message: "A", cause: "", lastError: { message: "B" } }, undefined],
  ["deep", deepChain(20), undefined],
  ["long", { message: longText, detail: longText }, undefined],
  ["numbers", { message: "N", code: 0, context: { statusCode: 404.5, status: 404, retryable: false, providerCode: "  " } }, undefined],
  ["no_message", { code: "C1", context: { providerId: "x" }, cause: { message: "  " } }, undefined],
  ["core_error", createCoreError("tool_execution_failed", "Tool failed", { context: { providerId: "zai" }, cause: new Error("root cause"), retryable: true }), undefined],
];
for (const [name, error, fallback] of errorCases) {
  out(`project.${name}`, E.projectExecutionErrorPayload(error, fallback));
  out(`select.${name}`, E.selectExecutionErrorMessage(error, fallback));
}
out("role.none", E.withErrorPayloadRole(undefined, E.ErrorPayloadRole.Wrapper));
out("role.keep", E.withErrorPayloadRole({ a: 1, errorPayloadRole: "primary", b: 2 }, "wrapper"));

const warnings: unknown[] = [];
const logger = {
  warn: (message: string, context: unknown) => warnings.push({ message, context }),
  info() {}, debug() {}, error() {},
};
const inputs: Array<[string, unknown]> = [
  ["object", { pattern: "*.rs" }],
  ["json_string", '{"pattern":"*.rs","path":"src"}'],
  ["bad_string", "not json {"],
  ["missing", {}],
  ["wrong_type", { pattern: 5 }],
  ["extra_key", { pattern: "x", extra: 1 }],
  ["json_number", "42"],
];
for (const [name, input] of inputs) {
  out(`prepare.${name}`, N.prepareInitialToolExecutionInput({ entry: globToolEntry, input, logger }));
  out(`normalize.${name}`, N.normalizeToolExecutionInput({ entry: globToolEntry, input, logger, source: "hook" }));
}
out("no_schema", N.prepareInitialToolExecutionInput({ entry: { ...globToolEntry, runtimeInputSchema: undefined }, input: '{"a":1}' }));
out("warnings", warnings);

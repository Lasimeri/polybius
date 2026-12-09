// Eighteenth run of lane t5: pins
// `compact_summary_model_request::runtime_tests::a_streamed_summary_folds_into_one_result`.
// The original's runCompactSummaryModelRequest over a scripted model whose streamText yields
// text_start, two text_deltas, text_end and finish; prints the folded result as JSON, the request
// the model received (messages and options) and the error of a stream that ends before finish.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/compact_summary_stream_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t5/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { runCompactSummaryModelRequest } = await import(
  `${B}/core/src/runtime/methods/compact-summary-model-request.ts`
);

const full = [
  { type: "text_start", id: "txt" },
  { type: "text_delta", id: "txt", text: "Summary " },
  { type: "text_delta", id: "txt", text: "of the work." },
  { type: "text_end", id: "txt" },
  { type: "finish", finishReason: "stop", usage: { inputTokens: 10, outputTokens: 5 } },
];
const model = (events: unknown[], seen: unknown[]) => ({
  providerId: "test",
  modelId: "summary-model",
  async *streamText(request: any) {
    seen.push({ messages: request.messages, options: request.options });
    for (const event of events) yield event;
  },
});
const request = {
  messages: [{ role: "user", content: [{ type: "text", text: "Summarize." }] }],
  maxOutputTokens: 2000,
  metadata: {},
  statusSink: { publish() {} },
  traceContext: { traceId: "trace-1" },
};
const seen: unknown[] = [];
const result = await runCompactSummaryModelRequest({ model: model(full, seen), request });
console.log("result", JSON.stringify(result));
console.log("seen", JSON.stringify(seen));
try {
  await runCompactSummaryModelRequest({ model: model(full.slice(0, 4), []), request });
  console.log("nofinish ok");
} catch (error) {
  console.log("nofinish error", (error as Error).message);
}

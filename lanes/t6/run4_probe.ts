// Run 4 probe of lane t6: prints the values the Rust tests pin.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";

const ledger = await import(`${ROOT}/streaming-tool-ledger.ts`);

const rows: Array<[string, unknown]> = [
  ["attempt msg_1", ledger.createStreamingToolAttemptId("msg_1")],
  ["attempt empty", ledger.createStreamingToolAttemptId("")],
  ["anchor msg_1 call_a", ledger.createStreamRecoveryAnchorId("msg_1", "call_a")],
  ["anchor colon", ledger.createStreamRecoveryAnchorId("m:x", "c:y")],
];
for (const [label, value] of rows) {
  console.log(`ledger ${label} => ${JSON.stringify(value)}`);
}

// Probe (lane t10): isStartPlanBusyStreamRecoveryFailure of runtime/methods/streaming-recovery.ts
// over Error values with `code` and a `cause` chain (no runtime, no file write, no network).
import { isStartPlanBusyStreamRecoveryFailure } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/streaming-recovery.ts";

const err = (code: string | undefined, cause?: unknown) => {
  const e = new Error("boom") as Error & { code?: string; cause?: unknown };
  if (code !== undefined) e.code = code;
  if (cause !== undefined) e.cause = cause;
  return e;
};
const chain = (depth: number, code: string) => {
  let e: unknown = err(code);
  for (let i = 0; i < depth; i += 1) e = err(undefined, e);
  return e;
};
const rows: [string, unknown][] = [
  ["code3010", err("3010")],
  ["code3009", err("3009")],
  ["code4000", err("4000")],
  ["emptyCode", err("")],
  ["noCode", err(undefined)],
  ["causeDepth1", err(undefined, err("3008"))],
  ["causeDepth6", chain(6, "3008")],
  ["causeDepth7", chain(7, "3008")],
  ["outerWinsFirstNonBusy", err("4000", err("3009"))],
];
for (const [name, value] of rows) console.log(name, isStartPlanBusyStreamRecoveryFailure(value));

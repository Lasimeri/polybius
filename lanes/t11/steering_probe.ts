// Probe (lane t11, second run): the synchronous functions of runtime/methods/steering.ts that
// group 1 of steering.rs unwrapped, cut out of the original's own source text and run as they
// are against a plain object standing for `this` (no runtime, no file, no network).
import { readFileSync } from "node:fs";

const root =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/";
const source = readFileSync(root + "steering.ts", "utf8");
const cut = (name: string) => {
  const start = source.indexOf(`function ${name}(`);
  const end = source.indexOf("\n}\n", start) + 2;
  const text = source.slice(start, end);
  const open = text.indexOf("(");
  const body = text.indexOf("{\n", text.indexOf(")", open));
  const params = text.slice(open + 1, text.indexOf(")", open)).split(",")
    .map((p) => p.trim().split(":")[0].trim().replace("?", ""))
    .filter((p) => p.length > 0 && p !== "this");
  return `function ${name}(${params.join(", ")}) ${text.slice(body)}`;
};

const CoreErrorType = { TurnInProgress: "turn_in_progress" };
const createCoreError = (type: string, message: string, options: object) => ({
  type,
  message,
  ...options,
});
const names = ["createPendingInputId", "releaseTurnStart", "reserveTurnStart", "createTurnInProgressError"];
const fns = new Function(
  "CoreErrorType",
  "createCoreError",
  names.map(cut).join("\n") + `\nreturn { ${names.join(", ")} };`,
)(CoreErrorType, createCoreError);

const self: Record<string, unknown> = { pendingInputSequence: 0 };
console.log("createPendingInputId", fns.createPendingInputId.call(self, "turn_a"), fns.createPendingInputId.call(self, "turn_a"));
fns.reserveTurnStart.call(self, "turn_b", { traceId: "t" }, "regular");
console.log("reserved", JSON.stringify(self.activeTurnStartReservation));
fns.releaseTurnStart.call(self, "turn_other");
console.log("after release other", JSON.stringify(self.activeTurnStartReservation));
try {
  fns.reserveTurnStart.call(self, "turn_c", { traceId: "t" }, "compact");
} catch (error) {
  console.log("second reserve throws", JSON.stringify(error));
}
fns.releaseTurnStart.call(self, "turn_b");
console.log("after release own", JSON.stringify(self.activeTurnStartReservation));

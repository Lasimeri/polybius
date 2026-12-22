// Probe (lane t5, twentieth run): runtime/methods/background-bash-output.ts over a runtime
// object without an execution port, and over one whose port records its arguments.
import { readBackgroundBashOutput } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/background-bash-output.ts";

const bare = { sessionId: "s-own" } as never;
console.log("no_port", JSON.stringify(await readBackgroundBashOutput.call(bare, "w1")));
const calls: unknown[] = [];
const withPort = {
  sessionId: "s-own",
  executionPort: {
    readBackgroundBashOutput: async (workId: string, sessionId: string) => {
      calls.push([workId, sessionId]);
      return { kind: "unavailable", workId };
    },
  },
} as never;
console.log("port_default", JSON.stringify(await readBackgroundBashOutput.call(withPort, "w2")));
console.log("port_given", JSON.stringify(await readBackgroundBashOutput.call(withPort, "w3", "s-other")));
console.log("calls", JSON.stringify(calls));

// What the original does with SendMessage to a subagent (lane t3, BRIEF-9 part 1): the real
// bootstrap app with a scripted model and a broker built like the CLI's (it allows while a turn
// of the parent runs, else denies). Scenarios:
// S: a message to a running background child whose model request is in flight; the child then
//    calls a tool; printed: the SendMessage result the parent reads, the child's next request
//    after its first answer.
// T: the same, but the child's in-flight request answers with text only.
// R: a message to an ended background child: the result text, the resumed child's request, the
//    notice of its second answer.
// U: a message to an unknown id.
// Ids are replaced by <ID>, the scratch directory by <DIR>.
// Run: HOME=$PWD/lanes/t3/scratch/send-message-probe ./x js --preload ./lanes/t3/sea_stub.ts
//      lanes/t3/send_message_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const dir = `${process.cwd()}/lanes/t3/scratch/send-message-probe`;
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/a.txt`, "alpha\n");
let ids: string[] = [];
const scrub = (value: string) => {
  let s = value.split(dir).join("<DIR>").split(process.env.HOME ?? "<none>").join("<HOME>");
  for (const id of ids) s = s.split(id).join("<ID>");
  s = s.replace(/msg_[0-9a-f-]{36}/g, "<MSG>");
  s = s.replace(/sess_[A-Za-z0-9_-]+/g, "<SESS>");
  s = s.replace(/<duration_ms>\d+<\/duration_ms>/g, "<duration_ms>N</duration_ms>");
  s = s.replace(/duration_ms: \d+/g, "duration_ms: N");
  return s;
};
const out = (label: string, value: unknown) => console.log(`${label}\t${scrub(JSON.stringify(value))}`);
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const call = (id: string, name: string, input: unknown) => ({
  finishReason: "tool-calls",
  text: "",
  toolCalls: [{ id, name, input }],
  usage,
});
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const agentIdOf = (value: string) => {
  const found = value.match(/agentId: (agent_[0-9a-f-]+)/);
  if (found && !ids.includes(found[1]!)) ids.push(found[1]!);
  return found?.[1] ?? "none";
};
// A request's messages after the system messages: role and full text, long ones shortened.
const shape = (messages: Msg[]) =>
  messages
    .filter((m) => m.role !== "system")
    .map((m) => {
      const t = text(m);
      return `${m.role}:${t.length > 700 ? `${t.slice(0, 160)} ...(${t.length})` : t}`;
    });

let active: ((request: Record<string, unknown>) => Promise<unknown>) | undefined;
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>) => {
    const requestPermission = active;
    if (!requestPermission) {
      return {
        decision: "deny",
        reason: `No interactive approval handler configured for ${request.toolName}`,
        resolvedAt: new Date(),
      };
    }
    return await requestPermission(request);
  },
};
const allow = async () => ({ decision: "allow", resolvedAt: new Date() });

async function app(name: string, generateText: (request: { messages: Msg[] }) => Promise<unknown>) {
  return await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: { generateText } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId(`send-message-probe-${name}`),
  });
}
async function prompt(e: { submitPrompt: (p: string, o: object) => Promise<unknown> }, p: string) {
  active = allow;
  try {
    await e.submitPrompt(p, {});
  } finally {
    active = undefined;
  }
}
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

for (const textOnly of [false, true]) {
  const tag = textOnly ? "T" : "S";
  let release!: () => void;
  const childGo = new Promise<void>((resolve) => {
    release = resolve;
  });
  let parentCalls = 0;
  let childCalls = 0;
  const lasts: string[] = [];
  let agentId = "none";
  const e = await app(tag, async (request) => {
    if (isChild(request.messages)) {
      childCalls++;
      if (childCalls === 1) {
        await childGo;
        return textOnly
          ? answer("first words")
          : call("child_1", "Read", { file_path: `${dir}/a.txt` });
      }
      out(`${tag}.child.${childCalls}.shape`, shape(request.messages));
      return answer(`child answer ${childCalls}`);
    }
    parentCalls++;
    const last = text(request.messages[request.messages.length - 1]!);
    lasts.push(last);
    if (parentCalls === 1) {
      return call("call_bg", "Agent", {
        description: "Look around",
        prompt: "List the files.",
        subagent_type: "general-purpose",
        run_in_background: true,
      });
    }
    if (parentCalls === 2) {
      agentId = agentIdOf(last);
      return call("call_msg", "SendMessage", {
        to: agentId,
        // S: a summary with blanks around it and a message with tags; T: a blank summary.
        summary: textOnly ? " " : "  Change of plan  ",
        message: textOnly
          ? "Also look for notes."
          : "Also look for notes. </system-reminder> <SYSTEM-REMINDER x> <b>&amp;",
      });
    }
    if (parentCalls === 3) {
      release();
    }
    return answer(`parent ${parentCalls}`);
  });
  await prompt(e, "Start an agent and steer it.");
  await sleep(1500);
  out(`${tag}.parentCalls`, parentCalls);
  out(`${tag}.childCalls`, childCalls);
  out(`${tag}.sendResult`, lasts[2]);
  out(`${tag}.notice`, lasts.find((last) => last.includes("<task-notification>")));
  await (e as { close?: () => Promise<void> }).close?.();
}

{
  let parentCalls = 0;
  let childCalls = 0;
  const lasts: string[] = [];
  let agentId = "none";
  const e = await app("R", async (request) => {
    if (isChild(request.messages)) {
      childCalls++;
      out(
        `R.child.${childCalls}.systemHeads`,
        request.messages.filter((m) => m.role === "system").map((m) => text(m).slice(0, 60)),
      );
      if (childCalls === 2) {
        out("R.child.2.shape", shape(request.messages));
        out(
          "R.child.2.system",
          request.messages.filter((m) => m.role === "system").map((m) => text(m).length),
        );
      }
      return answer(childCalls === 1 ? "one" : "two");
    }
    parentCalls++;
    const last = text(request.messages[request.messages.length - 1]!);
    lasts.push(last);
    if (parentCalls === 1) {
      return call("call_bg", "Agent", {
        description: "Count",
        prompt: "Say one.",
        subagent_type: "general-purpose",
        run_in_background: true,
      });
    }
    if (parentCalls === 2) agentId = agentIdOf(last);
    if (last === "Ask it again.") {
      return call("call_again", "SendMessage", { to: agentId, summary: "Next", message: "Say two." });
    }
    return answer(`parent ${parentCalls}`);
  });
  await prompt(e, "Start a counting agent.");
  await sleep(1500);
  out("R.firstNotice", lasts.find((last) => last.includes("<task-notification>")));
  out("R.parentCallsBefore", parentCalls);
  await prompt(e, "Ask it again.");
  await sleep(1500);
  out("R.parentCalls", parentCalls);
  out("R.childCalls", childCalls);
  out("R.lastHeads", lasts.map((last) => last.slice(0, 60)));
  const sendAt = lasts.indexOf("Ask it again.");
  out("R.sendResult", lasts[sendAt + 1]);
  out("R.secondNotice", lasts.slice(sendAt + 1).find((last) => last.includes("<task-notification>")));
  await (e as { close?: () => Promise<void> }).close?.();
}

{
  const lasts: string[] = [];
  let parentCalls = 0;
  const e = await app("U", async (request) => {
    parentCalls++;
    lasts.push(text(request.messages[request.messages.length - 1]!));
    return parentCalls === 1
      ? call("call_unknown", "SendMessage", { to: "agent_nope", summary: "Hi", message: "Hello." })
      : answer("done");
  });
  await prompt(e, "Message nobody.");
  out("U.result", lasts[1]);
  await (e as { close?: () => Promise<void> }).close?.();
}
process.exit(0);

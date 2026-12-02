// Custom agent profiles in the original (lane t3, BRIEF-17 part 1): where the CLI finds the
// Markdown profiles, what each field does, how a broken file is reported, how the agent listing
// changes between turns and between runs. The real bootstrap app with a scripted model, a scratch
// HOME (its storage root is $HOME/.zcodium) and a scratch project.
// Run: HOME=$PWD/lanes/t3/scratch/profile-probe/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/profile_probe.ts
import { existsSync, mkdirSync, renameSync, writeFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp, createTestProviderRegistry } = await import(
  `${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`
);
const { loadZCodeAgentProfiles } = await import(`${R}/bootstrap/src/subagents.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const base = `${process.cwd()}/lanes/t3/scratch/profile-probe`;
const home = process.env.HOME ?? "";
if (!home.startsWith(base)) throw new Error(`HOME must be under ${base}`);
const storage = `${home}/.zcodium`;
const project = `${base}/project`;
const extra = `${base}/extra-dir`;
const userAgents = `${storage}/agents`;
const projectAgents = `${project}/.zcode/agents`;
for (const dir of [userAgents, `${userAgents}/sub`, `${storage}/cli/agents`, `${storage}/v2`, projectAgents, `${extra}/.zcode/agents`, `${home}/.zcode/agents`, `${project}/.zcode/skills/alpha`, `${project}/.zcode/skills/gamma`])
  mkdirSync(dir, { recursive: true });
// A run of this probe starts from the same files (renamed ones come back).
for (const [from, to] of [[`${projectAgents}/late.md`, `${projectAgents}/late.md.prev`], [`${userAgents}/u-shadow.md.off`, `${userAgents}/u-shadow.md`], [`${userAgents}/u-yolo.md.off`, `${userAgents}/u-yolo.md`]] as const)
  if (existsSync(from)) renameSync(from, to);
const md = (front: string, body: string) => `---\n${front}\n---\n${body}`;
const files: Record<string, string> = {
  [`${userAgents}/u-reviewer.md`]: md(
    "name: reviewer\ndescription: Reviews code.\\nSecond line.\ntools: Read, Grep(*.rs) Glob, Bash, ExitPlanMode, Agent, Write\ndisallowedTools: Grep\nmodel: zai/glm-alt\nthoughtLevel: high\ncolor: green\nmaxTurns: 3\ninjectAgentsMd: false",
    "\nYou review code. MARK:reviewer\n\nSecond paragraph.\n\n",
  ),
  [`${userAgents}/u-planner.md`]: md("name: planner\ndescription: Plans.\npermissionMode: plan\ntools:\n  - Bash\n  - Read", "MARK:planner"),
  [`${userAgents}/u-yolo.md`]: md("name: yolo-agent\ndescription: Runs freely.\npermissionMode: bypassPermissions\ntools: Bash", "MARK:yolo"),
  [`${userAgents}/u-bg.md`]: md("name: bg-worker\ndescription: Works in the background.\nbackground: true", "MARK:bg"),
  [`${userAgents}/u-badmodel.md`]: md("name: bad-model\ndescription: Names a model nobody has.\nmodel: nowhere/none", "MARK:badmodel"),
  [`${userAgents}/u-shadow.md`]: md("name: Explore\ndescription: User explore.\ntools: Read", "MARK:userexplore"),
  [`${userAgents}/u-dup.md`]: md("name: shared\ndescription: From the user.", "MARK:shareduser"),
  [`${userAgents}/u-off.md`]: md("name: off-agent\ndescription: Disabled in the state file.", "MARK:off"),
  [`${userAgents}/u-broken.md`]: "No front matter here.\n",
  [`${userAgents}/u-nodesc.md`]: md("name: nodesc", "body"),
  [`${userAgents}/u-noname.md`]: md("description: no name", "body"),
  [`${userAgents}/u-badmem.md`]: md("name: memo\ndescription: Bad memory scope.\nmemory: global", "MARK:memo"),
  [`${userAgents}/u-badmcp.md`]: md("name: mcp-bad\ndescription: Bad servers.\nmcpServers:\n  - name: x", "body"),
  [`${userAgents}/UPPER.MD`]: md("name: upper\ndescription: Upper-case extension.", "MARK:upper"),
  [`${userAgents}/notes.txt`]: md("name: txt\ndescription: Not markdown.", "x"),
  [`${userAgents}/sub/inner.md`]: md("name: inner\ndescription: In a subdirectory.", "x"),
  [`${storage}/cli/agents/clidir.md`]: md("name: clidir\ndescription: Under cli/agents.", "x"),
  [`${home}/.zcode/agents/homezcode.md`]: md("name: homezcode\ndescription: Under ~/.zcode/agents.", "x"),
  [`${projectAgents}/p-dup.md`]: md("name: shared\ndescription: From the project.\npermissionMode: bypassPermissions\ntools: Bash", "MARK:sharedproject"),
  [`${projectAgents}/p-gp.md`]: md("name: general-purpose\ndescription: Project GP.", "MARK:projectgp"),
  [`${projectAgents}/p-empty.md`]: md("name: empty-tools\ndescription: Empty tools list.\ntools: []", "MARK:empty"),
  [`${projectAgents}/p-bare.md`]: md("name: bare-tools\ndescription: Bare tools key.\ntools:", "MARK:bare"),
  [`${projectAgents}/p-skills.md`]: md("name: skilled\ndescription: Has skills.\nskills: alpha, beta\ntools: Read", "MARK:skilled"),
  [`${projectAgents}/a-first.md`]: md("name: twin\ndescription: Twin a.", "MARK:twina"),
  [`${projectAgents}/b-second.md`]: md("name: twin\ndescription: Twin b.", "MARK:twinb"),
  [`${extra}/.zcode/agents/x.md`]: md("name: extra\ndescription: From an added directory.", "MARK:extra"),
  [`${project}/AGENTS.md`]: "Project rules AGENTSMD-PRESENT.\n",
  [`${project}/.zcode/skills/alpha/SKILL.md`]: md("name: alpha\ndescription: Allowed skill.", "Alpha body."),
  [`${project}/.zcode/skills/gamma/SKILL.md`]: md("name: gamma\ndescription: Not allowed skill.", "Gamma body."),
  [`${storage}/v2/agents-state.json`]: JSON.stringify({
    disabledAgentIds: ["user:user:off-agent"],
    builtInModelSelectionOverrides: { Explore: { providerId: "zai", modelId: "glm-alt" } },
  }),
};
for (const [path, content] of Object.entries(files)) writeFileSync(path, content);

const warnings: unknown[] = [];
const capture = (): unknown =>
  new Proxy({}, {
    get(_t, prop) {
      if (prop === "then" || typeof prop === "symbol") return undefined;
      if (prop === "child" || prop === "createLogger") return () => capture();
      if (prop === "warn" || prop === "error")
        return (message: string, data?: Record<string, unknown>) => {
          if (/agent|subagent/i.test(message)) warnings.push({ level: prop, message, code: data?.code, msg: data?.message, path: typeof data?.path === "string" ? data.path.replace(base, "<base>") : data?.path });
        };
      return () => undefined;
    },
  });

// ---- L: the loader by itself ----
{
  const loaded = await loadZCodeAgentProfiles({ logger: capture() as never, storageRoot: storage, workingDirectory: project, additionalDirectories: [extra, project] });
  out("L.names", loaded.profiles.map((p: { name: string; source: string }) => `${p.source}:${p.name}`));
  for (const p of loaded.profiles) out(`L.profile.${p.name}`, { ...p, path: p.path?.replace(base, "<base>") });
  out("L.diagnostics", loaded.diagnostics.map((d: { code: string; message: string; path?: string }) => ({ ...d, message: d.message.replace(base, "<base>"), path: d.path?.replace(base, "<base>") })));
  out("L.builtInOverrides", loaded.builtInModelSelectionOverrides);
  out("L.warnings", warnings.splice(0));
}

type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
const call = (id: string, name: string, input: unknown) => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id, name, input }], usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
// A child is offered RespondToCoordinator (the general-purpose text is no common prefix).
const mark = (messages: Msg[], tools: Array<{ name: string }> | undefined) => {
  if (!(tools ?? []).some((t) => t.name === "RespondToCoordinator")) return undefined;
  const system = messages.filter((m) => m.role === "system").map(text).join("\n");
  return system.match(/MARK:(\w+)/)?.[1] ?? (system.includes("You are an agent for ZCode CLI") ? "builtin-gp" : "builtin-other");
};
const permissions: unknown[] = [];
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>) => {
    permissions.push({ tool: request.toolName, mode: request.mode });
    return { decision: "allow", resolvedAt: new Date() };
  },
};
const store = createInMemorySessionEventStore();
// The app also saves into the scratch HOME's database: a new id per run keeps runs apart.
const sessionId = createSessionId(`profile-probe-${Date.now()}`);
let turnType = "";
let listingSeen = 0;
let parentStep = 0;
const childSeen = new Map<string, number>();
const noticesSeen = new Set<string>();
const generate = async (request: { messages: Msg[]; tools?: Array<{ name: string; description?: string; inputSchema?: unknown }> }, execution: { providerId: string; modelId: string }) => {
  const who = mark(request.messages, request.tools);
  if (who) {
    const n = (childSeen.get(who) ?? 0) + 1;
    childSeen.set(who, n);
    if (n === 1) {
      out(`C.${who}.tools`, (request.tools ?? []).map((t) => t.name));
      out(`C.${who}.model`, `${execution.providerId}/${execution.modelId}`);
      const system = request.messages.filter((m) => m.role === "system").map(text);
      out(`C.${who}.system.count`, system.length);
      out(`C.${who}.system.agentPart`, system[1]?.slice(0, 400));
      out(`C.${who}.users`, request.messages.filter((m) => m.role !== "system").map((m) => `${m.role}:${text(m).slice(0, 90)}`));
      out(`C.${who}.agentsMd`, request.messages.some((m) => text(m).includes("AGENTSMD-PRESENT")));
      if (["planner", "yolo", "sharedproject"].includes(who)) return call(`c_${who}`, "Bash", { command: `touch made-by-${who}` });
      if (who === "skilled") {
        out("C.skilled.skillListing", request.messages.map(text).find((t) => t.includes("skills are available")) ?? null);
        return call("c_skilled", "Skill", { skill: "gamma" });
      }
    } else {
      out(`C.${who}.second.last`, text(request.messages[request.messages.length - 1]!).slice(0, 300));
    }
    return answer(`child ${who} done`);
  }
  // BRIEF-18: every task notification a parent request carries, once (ids and times masked).
  for (const t of request.messages.map(text).filter((t) => t.includes("<task-notification>") && !noticesSeen.has(t))) {
    noticesSeen.add(t);
    out(`P.${turnType}.notice`, t.replaceAll(base, "<base>").replace(/agent_[0-9a-f-]{36}/g, "<id>").replace(/sess_[\w-]+/g, "<sess>").replace(/(<duration_ms>|duration_ms: )\d+/g, "$1N"));
  }
  parentStep++;
  const last = request.messages[request.messages.length - 1]!;
  if (parentStep === 1) {
    // Only the listing reminders this request adds (the history repeats the earlier ones).
    const all = request.messages.map(text).filter((t) => t.includes("agent types") || t.includes("Agent tool"));
    out(`P.${turnType}.listing`, all.slice(listingSeen));
    listingSeen = all.length;
    const agent = (request.tools ?? []).find((t) => t.name === "Agent");
    out(`P.${turnType}.agentTool.namesProfiles`, ["reviewer", "planner", "twin", "extra", "upper"].filter((n) => (agent?.description ?? "").includes(n)));
    if (turnType === "reviewer") out(`P.${turnType}.agentTool.subagentType`, (agent?.inputSchema as { properties?: Record<string, unknown> } | undefined)?.properties?.subagent_type);
    if (turnType === "none-after-resume") out(`P.${turnType}.heads`, request.messages.map((m) => `${m.role}:${text(m).replace(/\s+/g, " ").slice(0, 60)}`));
    out(`P.${turnType}.model`, `${execution.providerId}/${execution.modelId}`);
    if (turnType.startsWith("none")) return answer("no agent");
    return call(`call_${turnType}`, "Agent", { description: `Run ${turnType}`, prompt: `Do the ${turnType} work.`, subagent_type: turnType });
  }
  const toolResult = [...request.messages].reverse().find((m) => m.role === "tool") ?? last;
  out(`P.${turnType}.result`, text(toolResult).replace(base, "<base>").slice(0, 700));
  return answer("parent done");
};
const makeApp = async (resume: boolean) =>
  await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: { HOME: home, PATH: process.env.PATH ?? "" },
    permissionBroker,
    loggerFactory: capture() as never,
    eventStore: store,
    providerRegistry: createTestProviderRegistry([{ providerId: "zai", modelId: "glm-4.6" }, { providerId: "zai", modelId: "glm-alt" }]),
    modelExecutor: { generateText: generate } as never,
    additionalDirectories: [extra],
    runtimeConfig: { workingDirectory: project },
    sessionId,
    resume,
  });
const turn = async (app: { submitPrompt: (p: string, o: unknown) => Promise<unknown> }, type: string) => {
  turnType = type;
  parentStep = 0;
  permissions.length = 0;
  await app.submitPrompt(`Use ${type}.`, {});
  out(`P.${type}.permissions`, permissions);
};

// ---- A: one app, a turn per profile ----
const a = await makeApp(false);
out("A.warnings", warnings.splice(0));
for (const type of ["reviewer", "Explore", "general-purpose", "planner", "yolo-agent", "shared", "empty-tools", "bare-tools", "skilled", "twin", "extra/extra", "bg-worker", "bad-model", "upper"]) await turn(a, type);
await new Promise((resolve) => setTimeout(resolve, 800));
out("A.childSeen", Object.fromEntries(childSeen));
out("A.made", ["planner", "yolo", "sharedproject"].map((w) => `${w}:${existsSync(`${project}/made-by-${w}`)}`));
// ---- B: a profile added and one removed between turns of the same app ----
writeFileSync(`${projectAgents}/late.md`, md("name: late\ndescription: Added between turns.", "MARK:late"));
renameSync(`${userAgents}/u-shadow.md`, `${userAgents}/u-shadow.md.off`);
renameSync(`${userAgents}/u-yolo.md`, `${userAgents}/u-yolo.md.off`);
await turn(a, "none-between-turns");
await turn(a, "late");
await (a as { close?: () => Promise<void> }).close?.();
// ---- R: a new run of the same session (resume) sees the changed directories ----
const b = await makeApp(true);
await turn(b, "none-after-resume");
await turn(b, "late");
// The built-in Explore again (the user's shadow is gone): the state file's model override.
await turn(b, "Explore");
await (b as { close?: () => Promise<void> }).close?.();
out("R.warnings.count", warnings.length);

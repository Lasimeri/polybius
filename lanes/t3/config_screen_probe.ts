// Lane t3, BRIEF-21 part 2: what the ORIGINAL does with the configuration keys the screen takes
// over in part 2. Scratch HOME and scratch projects only (refuses otherwise).
//   F (R-CFG-8): the real bootstrap app (createZCodeApp through the registry backed test helper)
//     with a scratch user file per case and a scripted model: the tools of the first request,
//     whether the skill listing is there, the checkpoints after a Write, what `/compact` does.
//   I (R-CFG-11): the original's context source adapter (createNodeContextSourceAdapter) on a
//     scratch HOME and project: the resolved user instructions and the rendered section.
//   L (R-CFG-10): the original's `/locale` handler (cli/src/command-center/handlers/locale.ts)
//     against the real app of a scratch HOME: every answer and the user file after it.
// Run: HOME=$PWD/lanes/t3/scratch/cfg-probe-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t3/config_screen_probe.ts [F] [I] [L]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t3/scratch/`;
const home = process.env.HOME ?? "";
if (!home.startsWith(scratch) || homedir() !== home) throw new Error("HOME must be under lanes/t3/scratch");
const stamp = `${Date.now()}`;
const root = `${scratch}cfg-probe/${stamp}`;
mkdirSync(root, { recursive: true });
const mask = (s: string) => s.split(root).join("<ROOT>").split(home).join("<HOME>");
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${mask(typeof value === "string" ? JSON.stringify(value) : JSON.stringify(value))}`);
const wanted = process.argv.slice(2);
const want = (s: string) => wanted.length === 0 || wanted.includes(s);

if (want("F")) {
  const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
  type Msg = { role: string; content: unknown };
  const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
  const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
  const cases: Array<[string, unknown]> = [
    ["default", {}],
    ["subagent-off", { features: { subagent: false } }],
    ["skill-off", { features: { skill: false } }],
    ["skills-disabled", { skills: { enabled: false } }],
    ["compact-rewind-off", { features: { compact: false, rewind: false } }],
  ];
  for (const [name, config] of cases) {
    const dir = `${root}/F-${name}`;
    const project = `${dir}/project`;
    mkdirSync(`${project}/.git`, { recursive: true });
    mkdirSync(`${project}/.zcode/skills/alpha`, { recursive: true });
    writeFileSync(`${project}/.zcode/skills/alpha/SKILL.md`, "---\nname: alpha\ndescription: The alpha skill.\n---\nAlpha body.\n");
    writeFileSync(`${dir}/config.json`, `${JSON.stringify(config)}\n`);
    let step = 0;
    let phase = "turn";
    const compactCalls: Array<{ tools: number; last: string }> = [];
    const generate = async (request: { messages: Msg[]; tools?: Array<{ name: string }> }) => {
      if (phase === "compact") {
        compactCalls.push({ tools: (request.tools ?? []).length, last: text(request.messages[request.messages.length - 1]!).slice(0, 80) });
        return { finishReason: "stop", text: "<summary>short</summary>", usage };
      }
      step++;
      if (step === 1) {
        out(`F.${name}.tools`, (request.tools ?? []).map((t) => t.name));
        out(`F.${name}.skillListing`, request.messages.some((m) => text(m).includes("alpha") && text(m).includes("The alpha skill.")));
        return { finishReason: "tool-calls", text: "", toolCalls: [{ id: "w1", name: "Write", input: { file_path: `${project}/made.txt`, content: "x\n" } }], usage };
      }
      return { finishReason: "stop", text: "done", usage };
    };
    const permissionBroker = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
    try {
      const app = (await createRegistryBackedTestApp({
        userConfigPath: `${dir}/config.json`,
        env: { HOME: home, PATH: process.env.PATH ?? "" },
        permissionBroker,
        modelExecutor: { generateText: generate } as never,
        runtimeConfig: { workingDirectory: project },
      })) as Record<string, (...args: unknown[]) => Promise<unknown>>;
      await app.submitPrompt!("Write the file.", {});
      out(`F.${name}.made`, existsSync(`${project}/made.txt`));
      const list = ((await app.listCheckpoints!({ limit: 10 })) ?? []) as unknown[];
      out(`F.${name}.checkpoints`, list.length);
      phase = "compact";
      try {
        const result = await app.submitPrompt!("/compact", {});
        out(`F.${name}.compact.result`, JSON.stringify(result ?? null).slice(0, 300));
      } catch (error) {
        out(`F.${name}.compact.error`, error instanceof Error ? error.message : String(error));
      }
      out(`F.${name}.compact.calls`, compactCalls);
      await app.close?.();
    } catch (error) {
      out(`F.${name}.error`, error instanceof Error ? `${error.message}` : String(error));
    }
  }
}

if (want("I")) {
  const { createNodeContextSourceAdapter } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/context/index.ts`);
  const { buildRequestUserContextSection } = await import(`${R}/core/src/context/sections/request-user-context.ts`);
  const envInfo = { cwd: "/w", platform: "linux", shell: "sh", osVersion: "t", nodeVersion: "v0" };
  type Case = { name: string; files: Record<string, string>; cwd: string; git: boolean };
  const big = `${"b".repeat(102_400)}TAIL`;
  const cases: Case[] = [
    { name: "both", files: { "home/.zcodium/AGENTS.md": "User default.\n", "project/AGENTS.md": "Project rules.\n" }, cwd: "project/sub", git: true },
    { name: "nearest", files: { "project/AGENTS.md": "Outer.\n", "project/sub/AGENTS.md": "Inner.\n" }, cwd: "project/sub/deeper", git: true },
    { name: "user-only", files: { "home/.zcodium/AGENTS.md": "  Only the user.  \n" }, cwd: "project", git: true },
    { name: "above-root", files: { "AGENTS.md": "Above the project root.\n" }, cwd: "project", git: true },
    { name: "blank", files: { "home/.zcodium/AGENTS.md": " \n\t\n", "project/AGENTS.md": "Kept.\n" }, cwd: "project", git: true },
    { name: "claude-md", files: { "home/.zcodium/CLAUDE.md": "No.\n", "project/CLAUDE.md": "No.\n" }, cwd: "project", git: true },
    { name: "truncated", files: { "project/AGENTS.md": big }, cwd: "project", git: true },
    { name: "dir-named-agents", files: { "project/AGENTS.md/x": "a directory\n" }, cwd: "project", git: true },
  ];
  for (const c of cases) {
    const dir = `${root}/I-${c.name}`;
    mkdirSync(`${dir}/home`, { recursive: true });
    if (c.git) mkdirSync(`${dir}/project/.git`, { recursive: true });
    for (const [rel, body] of Object.entries(c.files)) {
      const path = `${dir}/${rel}`;
      mkdirSync(path.slice(0, path.lastIndexOf("/")), { recursive: true });
      writeFileSync(path, body);
    }
    mkdirSync(`${dir}/${c.cwd}`, { recursive: true });
    const adapter = createNodeContextSourceAdapter({ env: { HOME: `${dir}/home` } });
    const snapshot = await adapter.resolveContextSources(
      { workingDirectory: `${dir}/${c.cwd}`, currentDate: "2026-12-02", envInfo, userInstructions: {}, projectContext: { type: "unknown" } },
      { signal: undefined },
    );
    const ui = snapshot.userInstructions;
    const brief = ui
      ? { filePath: ui.filePath.split(dir).join("<D>"), fileName: ui.fileName, bytesRead: ui.bytesRead, sizeBytes: ui.sizeBytes, truncated: ui.truncated, contentLength: ui.content.length, sources: (ui.sources ?? []).map((s: Record<string, unknown>) => ({ scope: s.scope, filePath: String(s.filePath).split(dir).join("<D>"), bytesRead: s.bytesRead, sizeBytes: s.sizeBytes, truncated: s.truncated })) }
      : null;
    out(`I.${c.name}.instructions`, brief);
    out(`I.${c.name}.diagnostics`, snapshot.diagnostics.map((d: Record<string, unknown>) => ({ ...d, path: String(d.path ?? "").split(dir).join("<D>") })));
    const section = buildRequestUserContextSection({ userInstructions: ui });
    const content = section ? String(section.content).split(dir).join("<D>") : null;
    out(`I.${c.name}.section`, content && content.length > 900 ? `${content.slice(0, 400)}...${content.slice(-200)}(${content.length})` : content);
  }
}

if (want("L")) {
  const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
  const { handleLocaleCommand } = await import(`${R}/cli/src/command-center/handlers/locale.ts`);
  const userFile = `${home}/.zcodium/cli/config.json`;
  const project = `${root}/L/project`;
  mkdirSync(`${project}/.git`, { recursive: true });
  mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
  const show = (label: string) => out(`${label}.file`, existsSync(userFile) ? readFileSync(userFile, "utf8") : null);
  for (const [name, start, env, detected] of [
    ["none", null, {}, null],
    ["zh", `{"ui":{"locale":"zh-CN"},"keep":1}\n`, {}, null],
    ["auto-lang-zh", `{"ui":{"locale":"auto"}}\n`, { LANG: "zh_CN.UTF-8" }, undefined],
  ] as Array<[string, string | null, Record<string, string>, string | null | undefined]>) {
    if (start === null) {
      if (existsSync(userFile)) writeFileSync(userFile, "{}\n");
    } else writeFileSync(userFile, start);
    const app = (await createRegistryBackedTestApp({
      env: { HOME: home, PATH: process.env.PATH ?? "", ...env },
      ...(detected === undefined ? {} : { uiDetectedLocale: detected }),
      runtimeConfig: { workingDirectory: project },
    })) as { getLocale: () => string; close?: () => Promise<void> };
    out(`L.${name}.getLocale`, app.getLocale());
    const deps = { getApp: async () => app, getMode: () => "build" };
    for (const args of ["", "status", "list", "xx-YY", " zh-CN ", "zh-CN", "auto", "fa-IR", "en-US"]) {
      const result = (await handleLocaleCommand(args.trim() === args ? args : args, deps as never)) as { response: string; locale: string };
      out(`L.${name}.${JSON.stringify(args)}`, { locale: result.locale, response: result.response });
    }
    show(`L.${name}`);
    await app.close?.();
  }
  writeFileSync(userFile, "{bad json\n");
  const app = (await createRegistryBackedTestApp({ env: { HOME: home, PATH: process.env.PATH ?? "" }, uiDetectedLocale: null, runtimeConfig: { workingDirectory: project } })) as { close?: () => Promise<void> };
  const result = (await handleLocaleCommand("fa-IR", { getApp: async () => app, getMode: () => "build" } as never)) as { response: string; locale: string };
  out("L.broken.fa-IR", { locale: result.locale, response: result.response });
  show("L.broken");
  await app.close?.();
}

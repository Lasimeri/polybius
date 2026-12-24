// Lane t23 run 7: the ORIGINAL's adapters/src/plugins/{hook-sources, ui-surfaces, mcp,
// plugin-components}.ts over small plugin trees. One JSON object per line:
//   { case, files, dirs, links, manifest, marketplace, hookSources, hookEvents, surfaces,
//     definitions, servers, components, componentsUnloaded, componentsBare }
// files: path below the plugin root -> text; dirs: empty directories; links: path -> target.
// Each result is [value, diagnostics]; `servers` is one result per entry of VARIABLES (first line
// of the record). SCRATCH stands for the directory that holds the plugin roots; the plugin root is
// SCRATCH/<case>. Lists that depend on the order of a directory are sorted by name.
// Run: ./x js lanes/t23/plugin_parts_probe.ts  (writes lanes/t23/plugin_parts_probe.out)
import { existsSync, mkdirSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
const { listPluginHookSources, listPluginHookEventNames } = await import(`${SRC}/hook-sources.ts`);
const { parsePluginUiSurfaces } = await import(`${SRC}/ui-surfaces.ts`);
const { loadPluginMcpServerDefinitions, resolvePluginMcpServers } = await import(`${SRC}/mcp.ts`);
const { enumeratePluginComponents } = await import(`${SRC}/plugin-components.ts`);
// The probe deletes nothing: raise RUN to record again.
const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugin-parts-${RUN}`;
if (existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
type Json = any;
const LOG: string[] = [];
const say = (value: unknown) => LOG.push(JSON.stringify(value).replaceAll(SCRATCH, "SCRATCH"));
const VARIABLES = [
  { options: {}, env: {} },
  { options: { key: "from-options", n: 5, flag: false, secret: "s3" }, env: { ZCODE_X: "zx", TOKEN: "tok", EMPTY: "" } },
];
say({ variables: VARIABLES, dataPath: "SCRATCH/data", workingDirectory: "SCRATCH/work" });
const json = (value: unknown) => JSON.stringify(value);
const skill = (name: string, description?: string) => `---\nname: ${name}\n${description ? `description: ${description}\n` : ""}---\nbody\n`;
const hook = { hooks: { Stop: [{ hooks: [{ type: "command", command: "x" }] }], PreToolUse: [], Unknown: [], Stop2: 1 } };

const cases: Record<string, { files?: Record<string, string>; dirs?: string[]; links?: Record<string, string>; manifest?: Json; marketplace?: string }> = {
  empty: {},
  "hooks-standard": { files: { "hooks/hooks.json": json(hook) } },
  "hooks-bad-json": { files: { "hooks/hooks.json": "{ nope" } },
  "hooks-no-wrapper": { files: { "hooks/hooks.json": json({ Stop: [] }), "a.json": "[]", "b.json": "null" }, manifest: { hooks: ["a.json", "b.json"] } },
  "hooks-manifest": {
    files: { "hooks/hooks.json": json(hook), "h/more.json": json({ hooks: { SessionStart: [], Stop: [] } }) },
    manifest: { hooks: ["../out.json", "/abs.json", "missing.json", "hooks/hooks.json", "./hooks/hooks.json", "h/more.json", "h/more.json", { UserPromptSubmit: [], Nope: 1 }, 7, null, ["x"]] },
  },
  "hooks-object": { manifest: { hooks: { PostToolUse: [], PostToolUseFailure: [], PermissionRequest: [] } } },
  "hooks-text": { files: { "x.json": json(hook) }, manifest: { hooks: "x.json" } },
  "hooks-null": { manifest: { hooks: null } },
  "hooks-nested-object": { manifest: { hooks: { hooks: { Stop: [] }, " x ": 1, "": 2 } } },
  "hooks-link": { files: { "real.json": json(hook) }, links: { "hooks/hooks.json": "../real.json" }, manifest: { hooks: ["real.json"] } },
  "hooks-dir": { dirs: ["hooks/hooks.json", "d"], manifest: { hooks: "d" } },

  "ui-text": { manifest: { ui: "x", mcpServers: { s: {} } } },
  "ui-null": { manifest: { ui: null } },
  "ui-empty": { manifest: { ui: {} } },
  "ui-not-list": { manifest: { ui: { surfaces: {} } } },
  "ui-surfaces": {
    manifest: {
      mcpServers: { s: { command: "x" }, t: { url: "http://h.test" } },
      ui: {
        surfaces: [
          { id: "one", title: " T ", server: " s ", resourceUri: " ui://a ", availability: "session", icon: " i.png ", widgetStateVisibility: "x" },
          { id: "one", title: "dup", server: "s", resourceUri: "ui://a", availability: "session" },
          1, null, [], {}, { id: "bad id" }, { id: "-x" }, { id: "x".repeat(129) },
          { id: "t1" }, { id: "t2", title: "  " }, { id: "t3", title: {} }, { id: "t4", title: { en: " ", de: 1 } },
          { id: "s1", title: "x" }, { id: "s2", title: "x", server: "nope" }, { id: "s3", title: "x", server: 4 },
          { id: "r1", title: "x", server: "s" }, { id: "r2", title: "x", server: "s", resourceUri: "http://x" }, { id: "r3", title: "x", server: "s", resourceUri: `ui://${"x".repeat(2044)}` }, { id: "r4", title: "x", server: "s", resourceUri: `ui://${"x".repeat(2043)}`, availability: "session" },
          { id: "a1", title: "x", server: "s", resourceUri: "ui://x" }, { id: "a2", title: "x", server: "s", resourceUri: "ui://x", availability: "always" },
          { id: "loc", title: { en: " Hello ", 2: "two", de: "Hallo", fr: 3, "": "none" }, server: "t", resourceUri: "ui://x", availability: "session", icon: "  " },
          { id: "long", title: "y".repeat(201), server: "s", resourceUri: "ui://x", availability: "session", icon: "z".repeat(2049) },
        ],
      },
    },
  },

  "mcp-file": { files: { ".mcp.json": json({ mcpServers: { a: { command: "run", args: ["-x", 1, "${ZCODE_PLUGIN_ROOT}/a"], cwd: "${CLAUDE_PROJECT_DIR}", env: { A: "${ZCODE_PLUGIN_DATA}", B: 2, ZCODE_PLUGIN_ID: "forged" } }, b: 3, c: null } }) } },
  "mcp-file-bare": { files: { ".mcp.json": json({ a: { url: "http://h.test/${name}", headers: { X: "${TOKEN}", Y: 1 }, alwaysLoad: true, enabled: false, timeoutMs: 1500 }, mcpServers: "x" }) } },
  "mcp-file-bad": { files: { ".mcp.json": "{" } },
  "mcp-file-list": { files: { ".mcp.json": "[1]" } },
  "mcp-file-dir": { dirs: [".mcp.json"] },
  "mcp-spec-text": { files: { "m.json": json({ mcpServers: { a: { command: "one" } } }), ".mcp.json": json({ a: { command: "zero" }, z: { command: "last" } }) }, manifest: { mcpServers: "m.json" } },
  "mcp-spec-escape": { manifest: { mcpServers: "../m.json" } },
  "mcp-spec-missing": { manifest: { mcpServers: "m.json" } },
  "mcp-spec-null": { manifest: { mcpServers: null } },
  "mcp-spec-number": { manifest: { mcpServers: 5 } },
  "mcp-spec-list": { files: { "m.json": json({ a: { command: "one" }, b: { command: "two" } }) }, manifest: { mcpServers: ["m.json", { b: { command: "three" }, 9: { command: "nine" } }, 4, ["m.json"], "/x"] } },
  "mcp-errors": {
    manifest: {
      userConfig: { key: { default: "dflt" }, secret: { sensitive: true, default: "sd" }, nodef: { title: "x" }, obj: { default: { a: 1 } } },
      mcpServers: {
        ws: { type: "ws" }, stdio: {}, "stdio-empty": { command: "" }, "type-stdio": { type: "stdio", command: 5 }, http: { type: "http" }, sse: { type: "sse", url: "" }, "bad-type": { type: 5, command: "x" },
        session: { command: "${CLAUDE_SESSION_ID}" }, session2: { command: "x", args: ["${ZCODE_SESSION_ID}"] }, session3: { command: "x", env: { A: "${CLAUDE_CODE_SESSION_ID}" } }, skilldir: { command: "x", cwd: "${ZCODE_SKILL_DIR}" }, skilldir2: { command: "${CLAUDE_SKILL_DIR}" },
        cfg: { command: "${user_config.key}", args: ["${user_config.n}", "${user_config.flag}"] }, "cfg-missing": { command: "${user_config.nodef}" }, "cfg-obj": { command: "${user_config.obj}" },
        "cfg-secret": { command: "${user_config.secret}" }, "cfg-secret-env": { command: "x", env: { S: "${user_config.secret}" } },        zenv: { command: "${ZCODE_X}" }, "zenv-missing": { command: "${ZCODE_NOT}" }, "env-arg": { command: "${TOKEN}" }, "env-env": { command: "x", env: { T: "a${TOKEN}b${EMPTY}c", U: "${not-a-name}", V: "$TOKEN ${}" } }, "env-missing": { command: "x", env: { T: "${MISSING}" } },
        header: { url: "http://h.test", headers: { Authorization: "Bearer ${TOKEN}", K: "${user_config.secret}" } }, sse2: { type: "sse", url: "http://h.test/s" },
        timeouts: { command: "x", timeoutMs: "5", enabled: "yes", alwaysLoad: 1 },
      },
    },
  },
  "mcp-oauth": {
    manifest: {
      userConfig: { secret: { sensitive: true, default: "sd" } },
      mcpServers: {
        cc: { url: "http://h.test", oauth: { type: "client_credentials", clientId: "id", clientSecret: "${user_config.secret}", clientName: "n", scope: "s", extra: 1 } },
        "cc-min": { url: "http://h.test", oauth: { type: "client_credentials", clientId: "id", clientSecret: "x", clientName: 5 } },
        "cc-noid": { url: "http://h.test", oauth: { type: "client_credentials", clientSecret: "x" } },
        "cc-nosecret": { url: "http://h.test", oauth: { type: "client_credentials", clientId: "id" } },
        "cc-secret-id": { url: "http://h.test", oauth: { type: "client_credentials", clientId: "${user_config.secret}", clientSecret: "x" } },
        ac: { type: "sse", url: "http://h.test", oauth: { type: "authorization_code" } },
        "ac-all": { url: "http://h.test", oauth: { type: "authorization_code", clientId: "id", clientSecret: "${user_config.secret}", clientName: "n", redirectPath: "/cb", scope: "s" } },
        other: { url: "http://h.test", oauth: { type: "implicit" } }, none: { url: "http://h.test", oauth: {} }, text: { url: "http://h.test", oauth: "x" },
      },
    },
  },
  "mcp-official": {
    marketplace: "zcode-plugins-official",
    manifest: {
      mcpServers: {
        ok: { url: "http://h.test", auth: { type: "zcode_official", provider: "jwt_token" }, official: { mcpKey: "forged" }, headers: { "X-A": "1" } },
        stdio: { command: "x", auth: { type: "zcode_official", provider: "jwt_token" }, official: 1 },
        sse: { type: "sse", url: "http://h.test", auth: { type: "zcode_official", provider: "jwt_token" } },
        "stdio-oauth": { command: "x", auth: { type: "zcode_official", provider: "jwt_token" }, oauth: null },
        "http-oauth": { url: "http://h.test", auth: { type: "zcode_official", provider: "jwt_token" }, oauth: { type: "authorization_code" } },
        reserved: { url: "http://h.test", auth: { type: "zcode_official", provider: "jwt_token" }, headers: { Authorization: "x", " MCP-Session-Id ": "y" } },
        alias: { url: "http://h.test", auth: { type: "zcode-official" } }, plain: { command: "x", official: { a: 1 } },
      },
    },
  },
  "mcp-names": { manifest: { mcpServers: { " spaced ": { command: "x" }, "": { command: "x" }, "  ": { command: "x" }, 5: { command: "x" } } } },

  "parts-markdown": {
    files: {
      "commands/b.md": skill("named", "the b"), "commands/a.md": "plain", "commands/c.txt": "x", "commands/sub/d.md": "x", "commands/dup.md": skill("a"), "agents/helper.md": skill("Helper", ">\n  folded\n  text"),
      "extra/e.md": "e", "extra/a.md": "again",
    },
    links: { "commands/link.md": "a.md" }, manifest: { commands: ["./extra", "../x", "/abs", 5, "commands", "missing"], agents: "agents" },
  },
  "parts-object": { files: { "commands/z.md": "z" }, manifest: { commands: { " one ": { source: "x", description: " d " }, two: { content: "c" }, z: 1, "": {}, " ": {}, three: { description: "  " } }, agents: { a: { description: 5 } } } },
  "parts-skills": {
    files: { "skills/x/SKILL.md": skill("ex", "the x"), "skills/y/SKILL.md": "no frontmatter", "more/m/SKILL.md": skill("ex"), "more/n/SKILL.md": skill("en"), "solo/SKILL.md": skill("solo") },
    links: { "skills/l": "../more/m" }, manifest: { skills: ["more", "solo", "./skills"] },
  },
  "parts-file-dirs": { files: { commands: "a file", "skills/x": "a file" } },
  "parts-inline-hooks": { manifest: { hooks: { hooks: { Stop: [], " Any ": [], "": [] } }, mcpServers: [{ a: {} }] } },
};

const sorted = (groups: Json) => groups.map((group: Json) => ({ ...group, items: [...group.items].sort((a: Json, b: Json) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0)) }));
for (const [name, spec] of Object.entries(cases)) {
  const root = join(SCRATCH, name);
  mkdirSync(root, { recursive: true });
  for (const [path, text] of Object.entries(spec.files ?? {})) { mkdirSync(dirname(join(root, path)), { recursive: true }); writeFileSync(join(root, path), text); }
  for (const path of spec.dirs ?? []) mkdirSync(join(root, path), { recursive: true });
  for (const [path, target] of Object.entries(spec.links ?? {})) { mkdirSync(dirname(join(root, path)), { recursive: true }); symlinkSync(target, join(root, path)); }
  const marketplace = spec.marketplace ?? "market";
  const manifest = { ...(spec.manifest ?? {}), name: "demo", version: "1.0.0" };
  const loaded = { id: `demo@${marketplace}`, manifest, manifestPath: join(root, "plugin.json"), marketplace, rootPath: root, source: "cache" };
  const result = (run: (diagnostics: Json[]) => unknown) => { const diagnostics: Json[] = []; const value = run(diagnostics); return [value, diagnostics]; };
  say({
    case: name, files: spec.files ?? {}, dirs: spec.dirs ?? [], links: spec.links ?? {}, manifest, marketplace,
    hookSources: result((diagnostics) => listPluginHookSources({ diagnostics, loaded })),
    hookEvents: result((diagnostics) => listPluginHookEventNames({ diagnostics, loaded })),
    surfaces: result((diagnostics) => parsePluginUiSurfaces({ diagnostics, loaded, declaredMcpServerNames: Object.keys(loadPluginMcpServerDefinitions({ diagnostics: [], loaded })) })),
    definitions: result((diagnostics) => loadPluginMcpServerDefinitions({ diagnostics, loaded })),
    servers: VARIABLES.map((variables) => result((diagnostics) => resolvePluginMcpServers({ ...variables, dataPath: join(SCRATCH, "data"), diagnostics, loaded, workingDirectory: join(SCRATCH, "work") } as Json))),
    components: result((diagnostics) => sorted(enumeratePluginComponents(root, manifest as Json, { diagnostics, loaded } as Json))),
    componentsUnloaded: result(() => sorted(enumeratePluginComponents(root, manifest as Json))),
    componentsBare: result(() => sorted(enumeratePluginComponents(root, null))),
  });
}
writeFileSync(`${process.cwd()}/lanes/t23/plugin_parts_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length - 1} cases`);

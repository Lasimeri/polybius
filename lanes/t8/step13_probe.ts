// Lane t8, fourth brief addendum: subagent/computer-use-policy.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const P = await import(`${R}/core/src/subagent/computer-use-policy.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const OFFICIAL = "plugin:computer-use:computer-use";
out("code", P.SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE);
out("message", P.SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE);

const tools = ["mcp__computer-use__click", "mcp__computer_use__click", "mcp__plugin_computer-use_computer-use__click",
  "  mcp__plugin_computer-use_computer-use__type  ", "mcp__computer-use__", "mcp__computer-use__other", "mcp__other__click",
  "mcp__my_cua__click", "mcp__my_cua__x"];
const selectors = ["mcp__computer-use__*", "mcp__computer_use__*", "mcp__plugin_computer-use_computer-use__*", "mcp__my_cua__*",
  "mcp__other__*", " mcp__computer-use__* ", "mcp__computer-use__x", "computer-use__*"];
const skills = ["computer-use:drive", "drive", " computer-use:drive ", "computer-use:other"];

const catalog = { plugins: [
  { pluginId: "other@x", name: "other", skillQualifiedNames: ["other:drive"], mcpServerNames: [], subagentNames: [], rootPath: "/p/other" },
  { pluginId: "computer-use@zcode-plugins-official", name: "computer-use", skillQualifiedNames: ["computer-use:drive", "computer-use:", "bare"], mcpServerNames: [], subagentNames: [], rootPath: "/p/cua" },
] };

const run = (label: string, names: Set<string>, descriptors: any[], cat: any) => {
  const policy = P.createOfficialCuaPolicy(names, descriptors, cat);
  out(`${label}_servers`, [...policy.serverNames]);
  out(`${label}_tools`, tools.map((n) => policy.isOfficialToolRequest(n)));
  out(`${label}_selectors`, selectors.map((n) => policy.isOfficialServerSelector(n)));
  out(`${label}_skillreq`, skills.map((n) => policy.isOfficialSkillRequest(n)));
  const meta = (over: any) => ({ name: "drive", description: "d", path: "/p/cua/skills/drive/SKILL.md", directory: "/p/cua/skills/drive", rootPath: "/p/cua/skills", scope: "user", source: "plugin", pluginName: "computer-use", safeToAutoLoad: false, frontmatterKeys: [], ...over });
  out(`${label}_skill`, [
    policy.isOfficialSkill(meta({})),
    policy.isOfficialSkill(meta({ qualifiedName: "computer-use:drive" })),
    policy.isOfficialSkill(meta({ qualifiedName: "computer-use:nope" })),
    policy.isOfficialSkill(meta({ name: "bare" })),
    policy.isOfficialSkill(meta({ name: "computer-use:" })),
    policy.isOfficialSkill(meta({ source: "user" })),
    policy.isOfficialSkill(meta({ pluginName: "other" })),
    policy.isOfficialSkill(meta({ rootPath: "/p/other" })),
    policy.isOfficialSkill(meta({ rootPath: "/p/cua" })),
    policy.isOfficialSkill(meta({ rootPath: "/p/cua/../cua/x" })),
    policy.isOfficialSkill(meta({ rootPath: "/p/cuax" })),
    policy.isOfficialSkill(meta({ rootPath: "/p/cua/..x" })),
  ]);
};
run("empty", new Set(), [], undefined);
run("nodesc", new Set([OFFICIAL, "my cua"]), [], catalog);
run("desc", new Set([OFFICIAL, "my cua"]), [
  { serverName: OFFICIAL, toolName: "click" }, { serverName: "my cua", toolName: "x" }, { serverName: "other", toolName: "click" },
], catalog);
run("third", new Set(["my cua"]), [], undefined);

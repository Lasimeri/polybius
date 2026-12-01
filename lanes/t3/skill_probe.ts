// Block B of lane t3: what the original Skill tool and its adapter answer over the fixture in
// lanes/t3/scratch/skills-fixture (a scratch home and project; never the user's skill
// directories): the roots, the discovered skills and diagnostics, the loads, the handler's text,
// the listing the context gets, and the definition against the golden request. Paths are
// printed relative to the fixture as <root>.
// Pinned in crates/zc-adapters/src/skills/*.rs, crates/zc-core/src/tool/handlers/skill.rs and the
// polybius tests (which build the same fixture beside the test executable).
// Run: ./x js lanes/t3/skill_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const G = "/path/to/polybius-dev/ref/golden/req-001.json";
const ROOT = "/path/to/polybius-dev/Rust-Port/lanes/t3/scratch/skills-fixture";
const { createNodeSkillAdapter } = await import(`${P}/adapters/src/skills/index.ts`);
const { resolveDefaultSkillRoots } = await import(`${P}/adapters/src/skills/roots.ts`);
const { skillToolEntry } = await import(`${P}/core/src/tool/handlers/skill.ts`);
const { buildSkillsSection } = await import(`${P}/core/src/context/sections/skills.ts`);
const fs = await import("node:fs");
const rel = (value: unknown) => JSON.parse(JSON.stringify(value ?? null).split(ROOT).join("<root>"));
const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(rel(value)));

const golden = JSON.parse(fs.readFileSync(G, "utf8")).body.tools.find((tool: { function: { name: string } }) => tool.function.name === "Skill").function;
out("def Skill", { description: skillToolEntry.metadata.description === golden.description, parameters: JSON.stringify(skillToolEntry.inputSchema) === JSON.stringify(golden.parameters) });
const { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes } = skillToolEntry.metadata;
out("meta", { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes, permission: skillToolEntry.permission, cancellation: skillToolEntry.cancellation });

const options = { homeDirectory: `${ROOT}/home` };
const roots = await resolveDefaultSkillRoots(`${ROOT}/project`, options);
out("roots", roots.filter((root: { path: string }) => root.path.startsWith(ROOT)));
const adapter = createNodeSkillAdapter(options);
const outcome = await adapter.discoverSkills({ workingDirectory: `${ROOT}/project` });
out("discover skills", outcome.skills);
out("discover diagnostics", outcome.diagnostics);
out("discover total", outcome.totalDiscovered);
const attempt = async (f: () => Promise<unknown>) => { try { return { ok: await f() }; } catch (error) { return { error: (error as Error).message, type: (error as { type?: string }).type }; } };
out("load alpha", await attempt(() => adapter.loadSkill({ name: "alpha", workingDirectory: `${ROOT}/project` })));
out("load beta 20 bytes", await attempt(() => adapter.loadSkill({ name: "beta", workingDirectory: `${ROOT}/project`, maxBytes: 20 })));
out("load missing", await attempt(() => adapter.loadSkill({ name: "missing", workingDirectory: `${ROOT}/project` })));
const ctx = (extra: Record<string, unknown> = {}) => ({ toolCallId: "call_1", sessionId: "s", traceId: "t", workspaceRoot: `${ROOT}/project`, workingDirectory: `${ROOT}/project`, abortSignal: new AbortController().signal, ...extra });
for (const skill of ["alpha", "gamma", "rooty", "nofront", "missing"]) {
  out(`handler ${skill}`, await attempt(() => skillToolEntry.handler({ skill }, ctx({ skillPort: adapter }))));
}
out("handler no port", await attempt(() => skillToolEntry.handler({ skill: "alpha" }, ctx())));
out("handler args", await attempt(() => skillToolEntry.handler({ skill: "gamma", args: "--fast" }, ctx({ skillPort: adapter }))));
out("listing", buildSkillsSection({ outcome })?.content);
// The screen test's smaller fixture: only the home's alpha and the project's gamma.
const two = [`${ROOT}/home/.zcodium/skills/alpha/SKILL.md`, `${ROOT}/project/.zcode/skills/gamma/SKILL.md`];
out("listing alpha gamma", buildSkillsSection({ outcome: { ...outcome, skills: outcome.skills.filter((skill: { path: string }) => two.includes(skill.path)) } })?.content);
const disabled = createNodeSkillAdapter({ ...options, disabledPaths: [`${ROOT}/home/.agents/skills/beta/SKILL.md`] });
const disabledOutcome = await disabled.discoverSkills({ workingDirectory: `${ROOT}/project` });
out("discover disabled beta", [disabledOutcome.totalDiscovered, disabledOutcome.skills.map((skill: { name: string }) => skill.name)]);
const empty = createNodeSkillAdapter({ homeDirectory: `${ROOT}/nowhere` });
out("discover empty", await empty.discoverSkills({ workingDirectory: `${ROOT}/nowhere` }));

// A plugin root (plugin/.zcode-plugin/plugin.json names " plug "): once with an empty plugin
// id, once with a namespace and a plugin id (the namespace's name is spread last and wins).
const pluginRoot = { path: `${ROOT}/plugin/skills`, scope: "project", source: "plugin", priority: 10 };
const plainRoots = [{ ...pluginRoot, pluginId: "" }];
const namespacedRoots = [{ ...pluginRoot, namespace: "ns", pluginId: "pid" }];
const plain = await adapter.discoverSkills({ workingDirectory: `${ROOT}/project`, roots: plainRoots });
out("plugin plain", plain);
out("plugin namespaced", await adapter.discoverSkills({ workingDirectory: `${ROOT}/project`, roots: namespacedRoots }));
const loadName = async (name: string, roots: unknown) => { const r = await attempt(() => adapter.loadSkill({ name, workingDirectory: `${ROOT}/project`, roots })); return "ok" in r ? (r.ok as { metadata: { name: string } }).metadata.name : r; };
out("plugin loads", [await loadName("plug:delta", plainRoots), await loadName("delta", plainRoots), await loadName("ns/delta", namespacedRoots), await loadName("plug:delta", namespacedRoots)]);
out("plugin listing", buildSkillsSection({ outcome: plain })?.content);

// The permission service's decision for a Skill call in every mode (`+plan`: plan mode on top).
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const service = new PermissionService();
for (const [m, pe] of [["build", undefined], ["build", true], ["plan", undefined], ["guarded", undefined], ["guarded", true], ["yolo", undefined], ["edit", undefined]] as const) {
  const toolInput = { skill: "alpha" };
  const decision = service.checkPermission({ toolName: "Skill", input: toolInput, riskLevel: skillToolEntry.metadata.riskLevel, mode: m, planEnabled: pe, workingDirectory: "/w" }, resolveRuntimePermissionCapability(skillToolEntry, toolInput, { mode: m }), null);
  out(`decide ${m}${pe ? "+plan" : ""} Skill`, [decision.decision, decision.ruleId, decision.reason, decision.approvalMode ?? null]);
}

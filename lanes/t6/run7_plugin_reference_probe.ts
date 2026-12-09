// Run 7 probe of lane t6 (plugin-reference/*): prints the values the Rust tests pin.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";

const refs = await import(`${ROOT}/plugin-reference/references.ts`);
const rem = await import(`${ROOT}/plugin-reference/reminder.ts`);
const cat = await import(`${ROOT}/plugin-reference/catalog.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

for (const id of ["a@b", "@b", "a@", "a@b@c", "a b@c", "-a@b", "a.b_c-d@m.k", "a%20@b", ""]) {
  out(`valid ${JSON.stringify(id)}`, refs.isValidPluginStableId(id));
}
out("valid long", refs.isValidPluginStableId(`${"a".repeat(200)}@${"b".repeat(56)}`));
out("valid toolong", refs.isValidPluginStableId(`${"a".repeat(200)}@${"b".repeat(57)}`));

out(
  "extract mixed",
  refs.extractPluginReferences(
    "see [x](plugin://a@m) and [y](<plugin://b@m>) [dup](plugin://a@m) [bad](Plugin://c@m) " +
      "[bad2](plugin://c@m?x=1) [web](https://e.com) [esc \\] lbl](plugin://d@m) plugin://e@m",
  ),
);
out(
  "extract over limit",
  refs.extractPluginReferences(
    Array.from({ length: 11 }, (_, i) => `[p](plugin://p${i}@m)`).join(" "),
  ),
);

const entry = (id: string, extra: Record<string, unknown> = {}) => {
  const [name, marketplace] = id.split("@");
  return {
    pluginId: id,
    name,
    marketplace,
    enabled: true,
    conflictingPluginIds: [],
    skillQualifiedNames: [],
    mcpServerNames: [],
    subagentNames: [],
    rootPath: `/plugins/${name}`,
    ...extra,
  };
};
const catalog = {
  plugins: [
    entry("alpha@m", { mcpServerNames: ["plugin:alpha:s1", "plugin:alpha:s2", "plugin:alpha:s3"], subagentNames: ["alpha:helper"] }),
    entry("off@m", { enabled: false }),
    entry("dup@m", { conflictingPluginIds: ["dup@n"] }),
    entry("empty@m"),
    entry("weird@m"),
  ],
};
const liveSkills = [
  { qualifiedName: "alpha:zeta", pluginName: "alpha", rootPath: "/plugins/alpha/skills", source: "plugin" },
  { qualifiedName: "alpha:beta", pluginName: "alpha", rootPath: "/plugins/alpha", source: "plugin" },
  { qualifiedName: "alpha:other", pluginName: "alpha", rootPath: "/plugins/alphabet", source: "plugin" },
  { qualifiedName: "alpha:user", pluginName: "alpha", rootPath: "/plugins/alpha", source: "user" },
  { qualifiedName: "weird:bad name", pluginName: "weird", rootPath: "/plugins/weird\\x", source: "plugin" },
  { qualifiedName: "weird:ok", pluginName: "weird", rootPath: "/plugins/weird\\x", source: "plugin" },
];
const liveMcpServers = [
  { serverName: "plugin:alpha:s1", connected: true, providerVisibleToolCount: 2 },
  { serverName: "plugin:alpha:s2", connected: false, providerVisibleToolCount: 2 },
  { serverName: "plugin:alpha:s3", connected: true, providerVisibleToolCount: 0 },
  { serverName: "plugin:other:s", connected: true, providerVisibleToolCount: 1 },
];
const liveSubagents = [
  { name: "alpha:helper", path: "/plugins/alpha/agents/helper.md" },
  { name: "alpha:helper", path: "/elsewhere/helper.md" },
];
const r1 = rem.buildPluginReferenceReminderBody({
  references: ["alpha@m", "bad id", "nope@m", "off@m", "dup@m", "empty@m", "weird@m"],
  catalog,
  liveSkills,
  liveMcpServers,
  liveSubagents,
});
out("reminder body", r1.body);
out("reminder diag", r1.diagnostics);
out("reminder no catalog", rem.buildPluginReferenceReminderBody({ references: ["a@m"], catalog: undefined, liveSkills: [], liveMcpServers: [] }));

// Skill budget: 40 skills over two plugins (32 limit); second plugin keeps its subagent only.
const many = (p: string, n: number) =>
  Array.from({ length: n }, (_, i) => ({ qualifiedName: `${p}:s${String(i).padStart(2, "0")}`, pluginName: p, rootPath: `/plugins/${p}`, source: "plugin" }));
const r2 = rem.buildPluginReferenceReminderBody({
  references: ["p1@m", "p2@m", "p3@m"],
  catalog: { plugins: [entry("p1@m"), entry("p2@m", { subagentNames: ["p2:a"] }), entry("p3@m")] },
  liveSkills: [...many("p1", 30), ...many("p2", 5), ...many("p3", 2)],
  liveMcpServers: [],
  liveSubagents: [{ name: "p2:a", path: "/plugins/p2/a.md" }],
});
out("budget diag", r2.diagnostics);
out("budget body bytes", Buffer.byteLength(r2.body ?? "", "utf8"));

// Byte limit: 8 plugins with long skill names.
const longName = (p: string, i: number) => `${p}:${"x".repeat(100)}${i}`;
const bigCatalog = { plugins: Array.from({ length: 8 }, (_, i) => entry(`b${i}@m`)) };
const bigSkills = Array.from({ length: 8 }, (_, i) =>
  Array.from({ length: 4 }, (_, j) => ({ qualifiedName: longName(`b${i}`, j), pluginName: `b${i}`, rootPath: `/plugins/b${i}`, source: "plugin" })),
).flat();
const r3 = rem.buildPluginReferenceReminderBody({
  references: bigCatalog.plugins.map((p) => p.pluginId),
  catalog: bigCatalog,
  liveSkills: bigSkills,
  liveMcpServers: [],
});
out("bytes diag", r3.diagnostics);
out("bytes body bytes", Buffer.byteLength(r3.body ?? "", "utf8"));

const meta = (id: string, enabled: boolean, extra: Record<string, unknown> = {}) => {
  const [name, marketplace] = id.split("@");
  return {
    id,
    name,
    marketplace,
    enabled,
    rootPath: `/plugins/${id}`,
    mcpServerNames: [],
    components: [],
    ...extra,
  };
};
out(
  "catalog",
  cat.buildPluginReferenceCatalog([
    meta("k@m1", true, {
      mcpServerNames: ["plugin:k:z", "plugin:k:a"],
      components: [
        { kind: "skill", items: [{ name: " b " }, { name: "a" }, { name: "  " }, { name: "a" }] },
        { kind: "agent", items: [{ name: "w" }] },
        { kind: "command", items: [{ name: "c" }] },
      ],
      uiSurfaces: [],
    }),
    meta("k@m2", true),
    meta("k@m0", true),
    meta("k@m3", false),
    meta("solo@m", true, { uiSurfaces: [{ id: "s" }] }),
  ]),
);

// Lane t8: memory/dream.ts (pure parts).
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const D = await import(`${R}/core/src/memory/dream.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const fnv = (text: string) => {
  let h = 0x811c9dc5;
  for (const b of new TextEncoder().encode(text)) { h ^= b; h = Math.imul(h, 0x01000193) >>> 0; }
  return h;
};
const day = 86_400_000;
out("timing", [
  { lastConsolidatedAtMs: 0, lastScanAtMs: 0, nowMs: day },
  { lastConsolidatedAtMs: 1, lastScanAtMs: 0, nowMs: day },
  { lastConsolidatedAtMs: 0, lastScanAtMs: day - 600_000, nowMs: day },
  { lastConsolidatedAtMs: 0, lastScanAtMs: day - 600_001, nowMs: day },
].map((i) => D.evaluateAutoDreamTiming(i)));
for (const ids of [[], ["s-1", "s-2"]]) {
  const p = D.buildMemoryDreamPrompt({ memoryRoot: "/m/root", sessionIds: ids, transcriptRoot: "/t/io" });
  out(`prompt${ids.length}`, { fnv: fnv(p), len: p.length, tail: p.slice(-60) });
}
const ws = "/t8-absent/ws";
const root = `${ws}/mem`;
const paths = new Set<string>();
const calls: Array<[string, unknown]> = [
  ["Write", { file_path: `${root}/a.md` }],
  ["Edit", { file_path: "mem/b.md" }],
  ["Write", { file_path: `${root}/c.txt` }],
  ["Write", { file_path: `${ws}/d.md` }],
  ["Read", { file_path: `${root}/e.md` }],
  ["Bash", { command: `rm -f ${root}/f.md -- ${root}/g.md && rm ${root}/h.txt; ls ${root}/i.md` }],
  ["Bash", { command: `rm -r ${root}/j.md` }],
  ["Bash", {}],
];
for (const [name, input] of calls) D.collectDreamTouchedPaths(paths, { rootDir: root, toolCall: { id: "c", input, name }, workingDirectory: ws, workspaceRoot: ws });
out("touched", [...paths].sort());
out("parseInt", [" 42\n", "12abc", "-7", "+9", "abc", "", "3.9"].map((s) => { const v = Number.parseInt(s.trim(), 10); return Number.isFinite(v) ? v : null; }));

// Probe (lane t14, run 5): runs the ORIGINAL reduceOrdering on edge lists and prints
// label TAB JSON(input) TAB JSON(indexes of the kept edges). Writes nothing.
// Run: ./x js lanes/t14/reduce_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { reduceOrdering } = await import(`${R}/dynamic-workflow/src/analysis/causality-reduce.ts`);
type E = { from: string; to: string; kind: string; carryOf?: string };
const e = (from: string, to: string, kind: string, carryOf?: string): E =>
  carryOf === undefined ? { from, to, kind } : { from, to, kind, carryOf };
const graphs: Record<string, E[]> = {
  // causality edges of ANALYZE_PROBE_GRAPHS[0] and [1]
  recorded_phases: [e("ask#1", "ask#2", "data"), e("ask#2", "hole#ee171321", "data")],
  recorded_fanout: [e("world-read#1", "ask#1", "data")],
  recorded_phase_edges: [e("phase#1", "phase#2", "data")],
  // seq implied by a data chain: dropped
  implied_seq: [e("a", "b", "data"), e("b", "c", "data"), e("a", "c", "seq")],
  // typed: scan -> judge (data) survives the incidental seq chain; the seq shortcut goes
  planner_reviewer: [
    e("scan", "plan", "seq"),
    e("plan", "review", "seq"),
    e("review", "judge", "seq"),
    e("scan", "judge", "data"),
    e("scan", "review", "seq"),
  ],
  // control implies data; fifo chain implies fifo
  hard_and_fifo: [
    e("p", "r", "data"),
    e("p", "q", "control"),
    e("q", "r", "data"),
    e("x", "y", "fifo"),
    e("y", "z", "fifo"),
    e("x", "z", "fifo"),
    e("x", "w", "seq"),
    e("w", "z", "seq"),
  ],
  // residual cycle: the decision runs against the surviving set
  cycle: [e("a", "b", "seq"), e("b", "a", "seq"), e("a", "c", "seq"), e("b", "c", "seq"), e("c", "a", "seq")],
  // carries: forward chain plus several back edges, one carry with absent carryOf
  carries: [
    e("s1", "s2", "seq"),
    e("s2", "s3", "seq"),
    e("s3", "s1", "carry", "seq"),
    e("s3", "s2", "carry", "seq"),
    e("s2", "s1", "carry", "seq"),
    e("s3", "s3", "carry"),
    e("s1", "s1", "carry", "seq"),
  ],
  // the shape fold_phase_edges feeds it (seq forward, carry with carryOf seq)
  fold_shape: [
    e("A", "B", "seq"),
    e("B", "C", "seq"),
    e("A", "C", "seq"),
    e("C", "A", "carry", "seq"),
    e("C", "B", "carry", "seq"),
  ],
};
const { foldPhaseEdges } = await import(`${R}/core/src/tool/handlers/create-workflow-graph-fold.ts`);
const r = (from: string, to: string, back: boolean) => ({ from, to, back });
const folds: Record<string, { from: string; to: string; back: boolean }[]> = {
  fold_implied: [r("a", "b", false), r("b", "c", false), r("a", "c", false), r("c", "a", true), r("c", "b", true)],
  fold_component: [r("a", "b", false), r("b", "a", false), r("b", "c", false), r("a", "c", false), r("c", "d", false), r("a", "d", false)],
};
for (const [label, raw] of Object.entries(folds)) {
  console.log(`${label}\t${JSON.stringify(raw)}\t${JSON.stringify(foldPhaseEdges(raw))}`);
}
for (const [label, edges] of Object.entries(graphs)) {
  const kept = reduceOrdering(edges);
  console.log(`${label}\t${JSON.stringify(edges)}\t${JSON.stringify(kept.map((k: E) => edges.indexOf(k)))}`);
}

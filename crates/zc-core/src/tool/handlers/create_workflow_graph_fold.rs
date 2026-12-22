//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/create-workflow-graph-fold.ts` (136 lines).
//!
//! Phase edge folding and reduction: the only place the display graph's phase layer drops edges.
//! Split out of the graph-bounds file: folding is self-contained graph theory (ordered-pair
//! folding, strongly connected components, the analyzer's reduction run on the condensation).

use std::collections::{HashMap, HashSet};

/// An edge before folding: its kind already collapsed into "is it a back edge".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEdge {
    pub from: String,
    pub to: String,
    pub back: bool,
}

/// `ReducibleEdge` of the analyzer (`kind` is `"seq"` or `"carry"` here; `carry_of` is
/// `Some("seq")` on a carry).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReducibleEdge {
    from: String,
    to: String,
    kind: &'static str,
    carry_of: Option<&'static str>,
}

impl zc_dwf::index::ReducibleEdge for ReducibleEdge {
    fn from(&self) -> &str {
        &self.from
    }
    fn to(&self) -> &str {
        &self.to
    }
    fn kind(&self) -> zc_dwf::index::OrderKind {
        zc_dwf::index::OrderKind::parse(self.kind).unwrap_or(zc_dwf::index::OrderKind::Seq)
    }
    fn carry_of(&self) -> Option<zc_dwf::index::OrderKind> {
        self.carry_of.and_then(zc_dwf::index::OrderKind::parse)
    }
}

/// Phase edge folding (hand-off edges arrive reduced by the analyzer and are not touched here):
///
/// 1. One ordered pair folds into one edge (first-seen order); `back` holds iff EVERY folded
///    edge is a back edge; self-loops are dropped.
///
/// 2. The reduction runs on the CONDENSATION, not on the raw graph: edges inside one strongly
///    connected component of the forward edges stay unconditionally; edges between components,
///    deduplicated by (component pair, kind), go through the analyzer's greedy reduction
///    (forward edges as `seq`, back edges as `carry` with `carryOf: "seq"`), then expand back to
///    the raw edges of the surviving component pairs. Output keeps input order.
pub fn fold_phase_edges(raw: &[RawEdge]) -> Vec<RawEdge> {
    let folded = fold_pairs(raw);
    let component_of = components_of(&folded);
    let component = |id: &str| -> String {
        component_of
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    };
    let key_of = |from: &str, to: &str, back: bool| -> String { format!("{from} {to} {back}") };

    let mut order: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, ReducibleEdge> = HashMap::new();
    for edge in &folded {
        let from = component(&edge.from);
        let to = component(&edge.to);
        if from == to {
            continue;
        }
        let key = key_of(&from, &to, edge.back);
        if by_key.contains_key(&key) {
            continue;
        }
        order.push(key.clone());
        by_key.insert(
            key,
            if edge.back {
                ReducibleEdge {
                    carry_of: Some("seq"),
                    from,
                    kind: "carry",
                    to,
                }
            } else {
                ReducibleEdge {
                    carry_of: None,
                    from,
                    kind: "seq",
                    to,
                }
            },
        );
    }
    let condensed: Vec<ReducibleEdge> = order
        .iter()
        .filter_map(|key| by_key.get(key).cloned())
        .collect();
    // `reduceOrdering` of dynamic-workflow analysis/causality-reduce.ts, ported into zc-dwf
    // under ruling R-T14-2.
    let condensed = zc_dwf::index::reduce_ordering(&condensed);
    let kept: HashSet<String> = condensed
        .iter()
        .map(|edge| key_of(&edge.from, &edge.to, edge.kind == "carry"))
        .collect();
    folded
        .into_iter()
        .filter(|edge| {
            let from = component(&edge.from);
            let to = component(&edge.to);
            from == to || kept.contains(&key_of(&from, &to, edge.back))
        })
        .collect()
}

/// One ordered pair folds into one edge, first-seen order; `back` is the conjunction of the
/// folded members; self-loops are dropped.
fn fold_pairs(raw: &[RawEdge]) -> Vec<RawEdge> {
    let mut order: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, RawEdge> = HashMap::new();
    for edge in raw {
        if edge.from == edge.to {
            continue;
        }
        let key = format!("{} {}", edge.from, edge.to);
        match by_key.get_mut(&key) {
            None => {
                order.push(key.clone());
                by_key.insert(key, edge.clone());
            }
            Some(seen) => seen.back = seen.back && edge.back,
        }
    }
    order
        .iter()
        .filter_map(|key| by_key.get(key).cloned())
        .collect()
}

/// Every node to the representative of its strongly connected component (the component's
/// first-seen node). Forward edges only. Mutual reachability instead of Tarjan: the phase graph
/// is bounded at 32 nodes.
fn components_of(folded: &[RawEdge]) -> HashMap<String, String> {
    let mut nodes: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut next: HashMap<String, Vec<String>> = HashMap::new();
    for edge in folded {
        for id in [&edge.from, &edge.to] {
            if seen.contains(id) {
                continue;
            }
            seen.insert(id.clone());
            nodes.push(id.clone());
        }
        if edge.back {
            continue;
        }
        next.entry(edge.from.clone())
            .or_default()
            .push(edge.to.clone());
    }

    let mut reach: HashMap<String, HashSet<String>> = HashMap::new();
    for start in &nodes {
        let mut reached: HashSet<String> = HashSet::new();
        let mut stack: Vec<String> = next.get(start).cloned().unwrap_or_default();
        while let Some(node) = stack.pop() {
            if reached.contains(&node) {
                continue;
            }
            reached.insert(node.clone());
            stack.extend(next.get(&node).cloned().unwrap_or_default());
        }
        reach.insert(start.clone(), reached);
    }

    let mut component_of: HashMap<String, String> = HashMap::new();
    for node in &nodes {
        if component_of.contains_key(node) {
            continue;
        }
        component_of.insert(node.clone(), node.clone());
        // The original iterates a Set in insertion order; the result does not depend on the
        // order (membership only), so a HashSet iteration is equivalent.
        if let Some(reached) = reach.get(node) {
            for other in reached {
                if component_of.contains_key(other) {
                    continue;
                }
                if reach.get(other).is_some_and(|back| back.contains(node)) {
                    component_of.insert(other.clone(), node.clone());
                }
            }
        }
    }
    component_of
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(from: &str, to: &str, back: bool) -> RawEdge {
        RawEdge {
            from: from.to_owned(),
            to: to.to_owned(),
            back,
        }
    }

    #[test]
    fn pairs_fold_first_seen_and_self_loops_drop() {
        let out = fold_phase_edges(&[
            edge("a", "b", true),
            edge("a", "a", false),
            edge("b", "c", false),
            edge("a", "b", false),
        ]);
        assert_eq!(out, vec![edge("a", "b", false), edge("b", "c", false)]);
    }

    /// Expected outputs printed by `lanes/t14/reduce_probe.ts` (fold_implied, fold_component,
    /// 2026-12-21), which runs the original `foldPhaseEdges`.
    #[test]
    fn implied_edges_are_reduced_as_the_original_does() {
        let out = fold_phase_edges(&[
            edge("a", "b", false),
            edge("b", "c", false),
            edge("a", "c", false),
            edge("c", "a", true),
            edge("c", "b", true),
        ]);
        assert_eq!(
            out,
            vec![
                edge("a", "b", false),
                edge("b", "c", false),
                edge("c", "a", true)
            ]
        );
        let out = fold_phase_edges(&[
            edge("a", "b", false),
            edge("b", "a", false),
            edge("b", "c", false),
            edge("a", "c", false),
            edge("c", "d", false),
            edge("a", "d", false),
        ]);
        assert_eq!(
            out,
            vec![
                edge("a", "b", false),
                edge("b", "a", false),
                edge("b", "c", false),
                edge("a", "c", false),
                edge("c", "d", false)
            ]
        );
    }

    #[test]
    fn a_cycle_is_one_component_and_keeps_its_edges() {
        let out = fold_phase_edges(&[edge("a", "b", false), edge("b", "a", false)]);
        assert_eq!(out, vec![edge("a", "b", false), edge("b", "a", false)]);
    }
}

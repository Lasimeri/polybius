//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-eviction.ts`: making room when
//! the tables are full: who may give way, when an instance takes a seat, and how what was
//! evicted stays countable.
//!
//! Lives outside the main reducer file for the same reason as workflow-runs-caps.ts /
//! -concurrency.ts / -phases.ts / -started.ts (the max-lines gate of the main file), under the
//! same discipline: pure functions, no clock, no I/O. The additions and subtractions of the cell
//! table are in the sibling workflow-runs-unlisted.ts.
//!
//! Why make room. The old semantics of hitting the bound was **rejecting new entries**, while
//! the read side draws "which subagents are running right now"; so once a wide fan-out run went
//! past 1024, not a single newly started subagent could get in, and the run card and station
//! roster stayed forever on the earliest batch, **already finished**, wiping out exactly the
//! reason this feature exists. Making room turns that around: terminal entries give way.
//!
//! Making room alone is not enough, and the incident of 2026-09-20 (5 x 2000 subagents,
//! concurrency 13) tells the other half: a phase sends **all** its actor-created and **all** its
//! node-queued in the first few seconds, the first 1024 fill both tables while still queued, not
//! one entry is terminal, so the remaining 976 are all rejected with their work; the scheduler
//! then dispatches FIFO, and from the 1025th on every subagent **actually running** is off the
//! table. A subagent becomes important at the moment it is **given work**, not when it is
//! queued, so `node-dispatched` is also a chance to take a seat (the activation below).
//!
//! Priority inside the table, from high to low, by what the subagent is doing **right now**:
//! **running** (a node is dispatched / executing / waiting / repairing / nudged) > **idle** (none
//! running, some still queued: it waits for a slot) > **finished** (all settled). Three
//! invariants constrain who may give way, each with a visible consequence:
//!   1. a running entry never gives way: the running ones are exactly what must stay;
//!   2. an actor never outlives its last **listed** node: the actor status is derived from its
//!      nodes (workflow-runs-actor-status.ts), and an actor without nodes derives to waiting,
//!      a pending badge on the read side that never moves. So entries leave as a whole group
//!      (the actor plus all its nodes), and a finished actor that cannot bring its own node
//!      along does not go on the table at all (the orphan rule);
//!   3. an entry that gave way **stays countable**: besides the two run-level counters
//!      (workflow-runs-caps.ts), one cell per **birth phase** is recorded
//!      (workflow-runs-unlisted.ts), because the read side draws per station.
//!
//! Differences from the TypeScript: runs are taken and returned by value (an unchanged run comes
//! back as it went in); the default-valued `limits` parameter is `Option<WorkflowRunEntryLimits>`
//! (`None` = [`WORKFLOW_RUNS_LIMITS`]); `InstanceRef` is public because the public `seat`
//! parameter (`WorkflowNodeSeat`) holds it.

use std::collections::{HashMap, HashSet};

use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunActor, WorkflowRunNode, WorkflowRunNodeOutcome,
    WorkflowRunNodePhase, WorkflowRunState,
};
use super::workflow_runs_unlisted::{
    WorkflowRunUnlistedDelta, add_to_unlisted_bucket, with_unlisted_buckets,
};

/// The three entry bounds the reduction uses. The package default is
/// [`WORKFLOW_RUNS_LIMITS`]; it is a separate type so tests can inject small bounds: 1024 needs
/// over three thousand events to hit, and the rules here do not depend on the **size** of the
/// bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunEntryLimits {
    /// The bound on actors.
    pub max_actors: usize,
    /// The bound on nodes.
    pub max_nodes: usize,
    /// The bound on phases (the cell table has one cell more).
    pub max_phases: usize,
}

impl Default for WorkflowRunEntryLimits {
    fn default() -> Self {
        WorkflowRunEntryLimits {
            max_actors: WORKFLOW_RUNS_LIMITS.max_actors,
            max_nodes: WORKFLOW_RUNS_LIMITS.max_nodes,
            max_phases: WORKFLOW_RUNS_LIMITS.max_phases,
        }
    }
}

/// An instance reference: site id x ordinal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceRef {
    /// The site id.
    pub site_id: String,
    /// The ordinal at that site.
    pub ordinal: u64,
}

/// A victim candidate: the two keys of the in-class ordering plus its index in the table.
#[derive(Debug, Clone)]
struct Candidate {
    index: usize,
    phase_name: Option<String>,
    failed: bool,
}

/// A **non-live group**: an actor plus all its listed nodes (indices), and its class.
#[derive(Debug, Clone)]
struct Group {
    candidate: Candidate,
    node_indexes: Vec<usize>,
    /// All its nodes are settled: this subagent's work is done.
    finished: bool,
    /// None running but some still queued: this subagent waits for a slot, its work has not
    /// started.
    idle: bool,
    /// Not a single listed node: never asked yet, or its settlement was a cache hit of an old
    /// journal without an actor.
    zero_node: bool,
}

impl AsRef<Candidate> for Candidate {
    fn as_ref(&self) -> &Candidate {
        self
    }
}

impl AsRef<Candidate> for Group {
    fn as_ref(&self) -> &Candidate {
        &self.candidate
    }
}

/// The delta of a departing subagent on its cell (`phase_name` is its **birth** phase).
struct EvictedAgent {
    phase_name: Option<String>,
    delta: WorkflowRunUnlistedDelta,
}

/// The seating result of one node event.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowNodeSeating {
    /// The run after making room (some entries may have been evicted) with the actor in place.
    pub run: WorkflowRunState,
    /// May this instance enter the node table (false = reject as before, and the caller counts
    /// it as rejected).
    pub admit_new: bool,
    /// This time an **off-table** instance was put back on the node table (the caller then
    /// lowers nodesUnlisted by 1).
    pub activated: bool,
}

/// The `seat` parameter of [`seat_workflow_node`].
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowNodeSeat {
    /// The engine event type.
    pub event_type: String,
    /// The node instance.
    pub ref_: InstanceRef,
    /// The actor the node belongs to.
    pub actor_ref: Option<InstanceRef>,
    /// Only on a `node-dispatched` with birth facts: the actor entry minted from those facts.
    pub actor: Option<WorkflowRunActor>,
    /// This event is the instance's birth event (`node-queued`, or a cache-hit
    /// `node-settled`).
    pub born: bool,
    /// The event raised the run's water mark.
    pub advances_water_mark: bool,
}

fn same_instance(site_id: &str, ordinal: u64, right: &InstanceRef) -> bool {
    site_id == right.site_id && ordinal == right.ordinal
}

fn actor_is(actor: &WorkflowRunActor, right: &InstanceRef) -> bool {
    same_instance(&actor.site_id, actor.ordinal, right)
}

fn node_is(node: &WorkflowRunNode, right: &InstanceRef) -> bool {
    same_instance(&node.site_id, node.ordinal, right)
}

fn is_failed(node: &WorkflowRunNode) -> bool {
    matches!(
        node.outcome,
        Some(WorkflowRunNodeOutcome::Failed | WorkflowRunNodeOutcome::Cancelled)
    )
}

/// May this event put a **new key** into the table, and likewise, may it add a step to
/// `nodesUsed`.
///
/// **Only a run that overflowed (`truncated`) tightens**, and `live` is that tightened
/// condition (a birth event that raised the water mark, or the activation below). Below the
/// bound everything passes, word for word as before room-making existed.
///
/// Why tighten: room-making is the first thing that makes a table **shorter**, so a freed seat
/// could take back an instance long counted in `nodesUnlisted` (a replayed event, or an
/// intermediate phase arriving after its `queued` was rejected), and that instance would be
/// both listed and counted, a total that lies.
///
/// Why not every run: the reduction **still applies** events below the water mark (it only
/// refuses to pull the water mark back), and the CLI's cold materialization feeds the journal
/// replay and online events into the same reduction. If an online event started a run first,
/// its whole journal prefix is below the water mark, and tightening indiscriminately would leave
/// that run's card empty. Both holes presuppose "a rejection or eviction happened before", which
/// is `truncated`, so gating on it leaves every path below the bound untouched.
pub fn admits_new_entry(run: &WorkflowRunState, live: bool) -> bool {
    run.truncated != Some(true) || live
}

/// Makes room for a **live newcomer** when the actor table is full: evicts one finished group.
/// When the table is not full, the newcomer is already listed, or no finished group exists, the
/// run comes back unchanged (the caller then upserts as before, and hitting the bound still
/// rejects).
///
/// A birth can only push out **finished** groups: why should one still-queued newcomer push
/// out another still-queued one? Neither has started, and either on the table is the same
/// record without information. Idle groups give way only to an activation (real work started).
pub fn with_room_for_actor(
    run: WorkflowRunState,
    ref_: &InstanceRef,
    limits: Option<WorkflowRunEntryLimits>,
) -> WorkflowRunState {
    let limits = limits.unwrap_or_default();
    if run.actors.len() < limits.max_actors {
        return run;
    }
    if run.actors.iter().any(|actor| actor_is(actor, ref_)) {
        return run;
    }
    let finished: Vec<Group> = listed_groups(&run)
        .into_iter()
        .filter(|group| group.finished)
        .collect();
    match pick_victim(&finished) {
        Some(victim) => evict_group(run, &victim, &limits),
        None => run,
    }
}

/// Seating of one node event: the single entry point of room-making, the B2 rejection, and the
/// dispatch with birth facts (activation).
///
/// The main reducer file therefore only hands the event over as is and need not judge "should
/// this take a seat" itself: that test has three branches, each with a reason that only exists
/// after an overflow.
pub fn seat_workflow_node(
    run: WorkflowRunState,
    seat: &WorkflowNodeSeat,
    limits: Option<WorkflowRunEntryLimits>,
) -> WorkflowNodeSeating {
    let limits = limits.unwrap_or_default();
    let by_birth = admits_new_entry(&run, seat.born && seat.advances_water_mark);
    if !seat.advances_water_mark {
        return WorkflowNodeSeating {
            run,
            admit_new: by_birth,
            activated: false,
        };
    }
    // A replayed event neither makes room nor takes a seat: both branches below presuppose
    // "raised the water mark".
    if seat.event_type == "node-dispatched"
        && run.truncated == Some(true)
        && let Some(actor) = &seat.actor
    {
        return activate_instance(run, &seat.ref_, actor, &limits);
    }
    // B2: in an overflowed run, a **birth** whose owner cannot be recognised should not even
    // take a seat: it cannot draw a badge (the pill filters by run.actors), and later dispatched
    // work needs exactly that seat. Both births count: `node-queued`, and the cached settlement
    // that re-sends the birth facts. Letting the latter in would also **jam**: a node naming an
    // actor is not a loose node, and groups are built from listed actors, so it is no class of
    // victim at all and can never be evicted. Loose nodes (world-read) are not affected.
    if seat.born
        && run.truncated == Some(true)
        && let Some(actor_ref) = &seat.actor_ref
        && !run.actors.iter().any(|actor| actor_is(actor, actor_ref))
    {
        return WorkflowNodeSeating {
            run,
            admit_new: false,
            activated: false,
        };
    }
    // A cache hit that is born settled never makes room (it never ran, there is no in-progress
    // state to show); room is only made for live newcomers.
    if seat.event_type != "node-queued" {
        return WorkflowNodeSeating {
            run,
            admit_new: by_birth,
            activated: false,
        };
    }
    WorkflowNodeSeating {
        run: with_room_for_node(run, &seat.ref_, seat.actor_ref.as_ref(), &limits),
        admit_new: by_birth,
        activated: false,
    }
}

/// Makes room for a **live newcomer** when the node table is full: first evicts a settled loose
/// node (a world-read belongs to nobody's group, evicting it only loses one row), otherwise a
/// finished group. Likewise comes back unchanged when no room can be made.
///
/// `owner` is the actor the new node belongs to. **Its own group is never a victim**: a subagent
/// asked a fourth time that hits the full table has its first three asks looking "finished", and
/// evicting them would remove this subagent, **being given work right now**, from the actor
/// table; the new node would stay in the table pointing at an actor not on it, without a single
/// badge. A group that just got work is by definition not finished.
fn with_room_for_node(
    run: WorkflowRunState,
    ref_: &InstanceRef,
    owner: Option<&InstanceRef>,
    limits: &WorkflowRunEntryLimits,
) -> WorkflowRunState {
    if run.nodes.len() < limits.max_nodes {
        return run;
    }
    if run.nodes.iter().any(|node| node_is(node, ref_)) {
        return run;
    }
    if let Some(loose) = pick_victim(&loose_settled_nodes(&run)) {
        return evict_single_node(run, &loose, limits);
    }
    let finished: Vec<Group> = spare_groups(&run, owner)
        .into_iter()
        .filter(|group| group.finished)
        .collect();
    match pick_victim(&finished) {
        Some(victim) => evict_group(run, &victim, limits),
        None => run,
    }
}

/// **Seated on dispatch.** A `node-dispatched` carrying birth facts (at the moment of dispatch
/// the engine re-sends the same facts this instance's `node-queued` and its subagent's
/// `actor-created` carried) puts the off-table instance back on the node table, and its subagent
/// back on the actor table when needed.
///
/// Room is made "actor seat first, node seat second", each step judged on its own: evicting a
/// **group** for the actor seat frees at least one node row too, while evicting a **zero-node**
/// actor frees none, so the second step looks at the table length again. If no room can be
/// made the whole event is rejected (any eviction of the earlier step is void, the run comes
/// back unchanged), and the node is **not** put in alone: a node pointing at an off-table actor
/// is exactly what this rule exists to eliminate.
fn activate_instance(
    run: WorkflowRunState,
    ref_: &InstanceRef,
    actor: &WorkflowRunActor,
    limits: &WorkflowRunEntryLimits,
) -> WorkflowNodeSeating {
    let actor_ref = InstanceRef {
        site_id: actor.site_id.clone(),
        ordinal: actor.ordinal,
    };
    let node_listed = run.nodes.iter().any(|node| node_is(node, ref_));
    let actor_listed = run.actors.iter().any(|listed| actor_is(listed, &actor_ref));
    if node_listed && actor_listed {
        return WorkflowNodeSeating {
            run,
            admit_new: true,
            activated: false,
        };
    }
    let rejected = |run: WorkflowRunState| WorkflowNodeSeating {
        run,
        admit_new: false,
        activated: false,
    };
    let mut next = run.clone();
    if !actor_listed && next.actors.len() >= limits.max_actors {
        let Some(victim) = pick_group_victim(&next, None, true) else {
            return rejected(run);
        };
        next = evict_group(next, &victim, limits);
    }
    if !node_listed && next.nodes.len() >= limits.max_nodes {
        // Order: the oldest settled node under its own name > a settled loose node > someone
        // else's group. Its own history goes first because that only loses one row and the actor
        // stays on the table (the badge does not move): a subagent hands over its own row before
        // taking someone else's. Without this, a subagent asked k times would be kept off the
        // table by **its own** finished work: those rows are no evictable group (its own group is
        // never a victim) and still hold seats.
        if let Some(own) = own_settled_nodes(&next, &actor_ref).into_iter().next() {
            next = evict_single_node(next, &own, limits);
        } else if let Some(loose) = pick_victim(&loose_settled_nodes(&next)) {
            next = evict_single_node(next, &loose, limits);
        } else {
            // A zero-node actor cannot help here (it frees an actor seat, not a node seat), so it
            // may not be the victim.
            let Some(victim) = pick_group_victim(&next, Some(&actor_ref), false) else {
                return rejected(run);
            };
            next = evict_group(next, &victim, limits);
        }
    }
    if !actor_listed {
        // A subagent back on the table is subtracted from its cell (workflow-runs-unlisted.ts):
        // it is no longer one of the off-table ones.
        let buckets = add_to_unlisted_bucket(
            next.unlisted_by_phase.as_deref(),
            actor.phase_name.as_deref(),
            &WorkflowRunUnlistedDelta {
                actors: Some(-1),
                ..WorkflowRunUnlistedDelta::default()
            },
            limits.max_phases,
        );
        next.actors.push(actor.clone());
        next = with_unlisted_buckets(next, buckets);
    }
    WorkflowNodeSeating {
        run: next,
        admit_new: true,
        activated: !node_listed,
    }
}

/// A **rejected** `actor-created`: there is no run-level actor counter, its only trace is its
/// own cell. That cell then goes up and down: it says "subagents not on the table right now",
/// not a historical total.
pub fn absorb_refused_actor(
    run: WorkflowRunState,
    phase_name: Option<&str>,
    limits: Option<WorkflowRunEntryLimits>,
) -> WorkflowRunState {
    let limits = limits.unwrap_or_default();
    let buckets = add_to_unlisted_bucket(
        run.unlisted_by_phase.as_deref(),
        phase_name,
        &WorkflowRunUnlistedDelta {
            actors: Some(1),
            ..WorkflowRunUnlistedDelta::default()
        },
        limits.max_phases,
    );
    with_unlisted_buckets(run, buckets)
}

/// A node **born settled** was rejected from the table (a cache-hit `node-settled`, which is its
/// own birth event): it is recorded in the cell of its birth phase, and by the orphan rule its
/// actor, which then has not a single listed node, is removed with it.
///
/// When the actor is not on the table anyway, **only** the node's cell is recorded: that
/// subagent was long counted as `actors` on **its own** birth phase, and the node's phase stamp
/// need not be the same one; besides, a subagent with two cache hits would be recorded twice as
/// "finished". An attribution that cannot be made exactly is better not made: it is still an
/// unlisted subagent, and the read side counts it as pending until it is back on the table. The
/// two run-level counters are not added here: that is the job of `countUnlistedInstance`, and
/// adding in two places would double them.
pub fn absorb_refused_settled_node(
    run: WorkflowRunState,
    node: &WorkflowRunNode,
    limits: Option<WorkflowRunEntryLimits>,
) -> WorkflowRunState {
    let limits = limits.unwrap_or_default();
    let mut buckets = add_to_unlisted_bucket(
        run.unlisted_by_phase.as_deref(),
        node.phase_name.as_deref(),
        &WorkflowRunUnlistedDelta {
            settled: Some(1),
            ..WorkflowRunUnlistedDelta::default()
        },
        limits.max_phases,
    );
    let owner = match (&node.actor_site_id, node.actor_ordinal) {
        (Some(site_id), Some(ordinal)) => Some(InstanceRef {
            site_id: site_id.clone(),
            ordinal,
        }),
        _ => None,
    };
    let index = owner
        .as_ref()
        .and_then(|owner| run.actors.iter().position(|actor| actor_is(actor, owner)));
    let orphan = index.filter(|&index| !owns_listed_node(&run, &run.actors[index]));
    let Some(index) = orphan else {
        return with_unlisted_buckets(run, buckets);
    };
    // An orphan is attributable and happens only once: this actor is on the table, and its
    // birth phase is the one it carries itself.
    buckets = add_to_unlisted_bucket(
        buckets.as_deref(),
        run.actors[index].phase_name.as_deref(),
        &WorkflowRunUnlistedDelta {
            actors: Some(1),
            actors_settled: Some(1),
            actors_failed: Some(i64::from(is_failed(node))),
            settled: None,
        },
        limits.max_phases,
    );
    let mut next = run;
    next.actors.remove(index);
    with_unlisted_buckets(next, buckets)
}

/// The two tables of a new life (`workflowRunTablesForNewLife`).
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowRunTables {
    /// The actor table.
    pub actors: Vec<WorkflowRunActor>,
    /// The node table.
    pub nodes: Vec<WorkflowRunNode>,
}

/// The two tables of a new life. **An overflowed run restarts from empty tables**: the restart
/// re-sends the whole script prefix, and only empty tables let every instance be either listed
/// or counted in this life, exactly once. Keeping a table that lost entries counts both ways: an
/// evicted instance of the prefix first went into `nodesUnlisted`, then lands back in the table
/// on the re-send.
///
/// A run that never overflowed keeps its tables (not even the reference changes): the history of
/// an ordinary resume must not be wiped.
pub fn workflow_run_tables_for_new_life(run: &WorkflowRunState) -> WorkflowRunTables {
    if run.truncated != Some(true) {
        return WorkflowRunTables {
            actors: run.actors.clone(),
            nodes: run.nodes.clone(),
        };
    }
    WorkflowRunTables {
        actors: Vec::new(),
        nodes: Vec::new(),
    }
}

/// The group victim of an activation: a finished group > an idle group > a zero-node actor. The
/// `owner` group is always excluded.
///
/// `allow_zero_node` is true only on the **actor seat** branch: a departing zero-node actor
/// frees just one actor seat and not a single node row, and using it for a node seat would make
/// the caller think room was made while the node still cannot get in.
fn pick_group_victim(
    run: &WorkflowRunState,
    owner: Option<&InstanceRef>,
    allow_zero_node: bool,
) -> Option<Group> {
    let groups = spare_groups(run, owner);
    let finished: Vec<Group> = groups
        .iter()
        .filter(|group| group.finished)
        .cloned()
        .collect();
    if let Some(victim) = pick_victim(&finished) {
        return Some(victim);
    }
    // The idle group **last** in the table: under FIFO the last one created is dispatched last,
    // its seat is needed least urgently.
    if let Some(idle) = groups.iter().rev().find(|group| group.idle) {
        return Some(idle.clone());
    }
    // A zero-node actor likewise takes the last one, and is the last class: it has no node, no
    // score and no history in the table, evicting it loses nothing a reader can see, and it comes
    // back with its facts the next time it is given work. Without this class a wide fan-out after
    // a resume would jam: empty tables restart, the prefix re-creates 2000 actors whose first
    // asks have not come back (and the cached settlements of old journals carry no actor), so a
    // table full of zero-node actors can evict nobody, and every later dispatch is rejected.
    if allow_zero_node {
        return groups.iter().rev().find(|group| group.zero_node).cloned();
    }
    None
}

fn spare_groups(run: &WorkflowRunState, owner: Option<&InstanceRef>) -> Vec<Group> {
    let groups = listed_groups(run);
    let Some(owner) = owner else {
        return groups;
    };
    groups
        .into_iter()
        .filter(|group| !actor_is(&run.actors[group.candidate.index], owner))
        .collect()
}

/// The in-class ordering: unfailed ones leave first (a failure is the only settled fact a reader
/// still wants to find), then the phase with the most candidates (the bound is spent where
/// entries crowd), finally the first in the table. Pure, so a cold replay evicts the same set.
fn pick_victim<T: AsRef<Candidate> + Clone>(candidates: &[T]) -> Option<T> {
    if candidates.is_empty() {
        return None;
    }
    let unfailed: Vec<&T> = candidates
        .iter()
        .filter(|candidate| !candidate.as_ref().failed)
        .collect();
    let pool: Vec<&T> = if unfailed.is_empty() {
        candidates.iter().collect()
    } else {
        unfailed
    };
    // A phase name can never be the empty string (min(1) of the schema), so `None` as the key of
    // the "no phase" cell cannot collide.
    let mut crowd: HashMap<Option<&str>, usize> = HashMap::new();
    for candidate in &pool {
        *crowd
            .entry(candidate.as_ref().phase_name.as_deref())
            .or_insert(0) += 1;
    }
    let size_of = |candidate: &T| {
        crowd
            .get(&candidate.as_ref().phase_name.as_deref())
            .copied()
            .unwrap_or(0)
    };
    let mut best = pool[0];
    let mut best_crowd = size_of(best);
    for candidate in &pool {
        let size = size_of(candidate);
        // Switch only when **strictly** more crowded, so a tie keeps the first in the table.
        if size > best_crowd {
            best = candidate;
            best_crowd = size;
        }
    }
    Some(best.clone())
}

#[derive(Default)]
struct OwnedBucket {
    node_indexes: Vec<usize>,
    live: bool,
    queued: bool,
    failed: bool,
}

/// All **non-live** groups in the table, in actor table order. A group requires an actor; an
/// actor that has no work yet is no candidate for anybody unless it is a zero-node group (its
/// `node-queued` may be on the way).
///
/// Two classes, by what the subagent is doing **right now**: not a single queued node = its work
/// is done (finished); a queued node = it waits for a slot (idle), and a few settled asks under
/// its name do not change that. A subagent asked three times that finished the first while the
/// second is still queued is exactly the latter: classing it by "all nodes queued" would make it
/// a group neither live nor evictable, and a table full of such groups would keep truly running
/// newcomers out, exactly the symptom these rules exist to eliminate (each run of the generated
/// engine-shaped event stream used to miss 2 to 4 running subagents).
fn listed_groups(run: &WorkflowRunState) -> Vec<Group> {
    let mut owned: HashMap<(&str, u64), OwnedBucket> = HashMap::new();
    for (index, node) in run.nodes.iter().enumerate() {
        let (Some(site_id), Some(ordinal)) = (node.actor_site_id.as_deref(), node.actor_ordinal)
        else {
            continue;
        };
        let bucket = owned.entry((site_id, ordinal)).or_default();
        bucket.node_indexes.push(index);
        if node.phase == WorkflowRunNodePhase::Queued {
            bucket.queued = true;
        } else if node.phase != WorkflowRunNodePhase::Settled {
            bucket.live = true;
        }
        if is_failed(node) {
            bucket.failed = true;
        }
    }
    let mut groups: Vec<Group> = Vec::new();
    for (index, actor) in run.actors.iter().enumerate() {
        let bucket = owned.get(&(actor.site_id.as_str(), actor.ordinal));
        if bucket.is_some_and(|bucket| bucket.live) {
            continue;
        }
        groups.push(Group {
            candidate: Candidate {
                index,
                phase_name: actor.phase_name.clone(),
                failed: bucket.is_some_and(|bucket| bucket.failed),
            },
            node_indexes: bucket
                .map(|bucket| bucket.node_indexes.clone())
                .unwrap_or_default(),
            finished: bucket.is_some_and(|bucket| !bucket.queued),
            idle: bucket.is_some_and(|bucket| bucket.queued),
            // Not a single listed node: only the actor seat branch of an activation uses it as a
            // victim (see pick_group_victim); both birth paths only accept `finished`, so this
            // class changes nothing below the bound.
            zero_node: bucket.is_none(),
        });
    }
    groups
}

/// Loose nodes: listed nodes without an actor (world-read, or a cache hit of an old journal).
/// Only settled ones are candidates.
fn loose_settled_nodes(run: &WorkflowRunState) -> Vec<Candidate> {
    run.nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.actor_site_id.is_none() && node.phase == WorkflowRunNodePhase::Settled
        })
        .map(|(index, node)| Candidate {
            index,
            phase_name: node.phase_name.clone(),
            failed: is_failed(node),
        })
        .collect()
}

/// The settled nodes under the newcomer's **own** name, in table order (first = the oldest ask).
///
/// Does not go through [`pick_victim`]: the choice in this class is not "which should leave
/// most" but "which history is oldest", and the oldest is exactly the one a reader is least
/// likely to look back for. The whole group is still never a victim: rows are dropped here, not
/// people.
fn own_settled_nodes(run: &WorkflowRunState, owner: &InstanceRef) -> Vec<Candidate> {
    run.nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.actor_site_id.as_deref() == Some(owner.site_id.as_str())
                && node.actor_ordinal == Some(owner.ordinal)
                && node.phase == WorkflowRunNodePhase::Settled
        })
        .map(|(index, node)| Candidate {
            index,
            phase_name: node.phase_name.clone(),
            failed: is_failed(node),
        })
        .collect()
}

fn owns_listed_node(run: &WorkflowRunState, actor: &WorkflowRunActor) -> bool {
    run.nodes.iter().any(|node| {
        node.actor_site_id.as_deref() == Some(actor.site_id.as_str())
            && node.actor_ordinal == Some(actor.ordinal)
    })
}

/// A whole group leaves: the actor and all its nodes vanish from both tables in the **same**
/// reduction, and the other entries keep their order.
fn evict_group(
    run: WorkflowRunState,
    group: &Group,
    limits: &WorkflowRunEntryLimits,
) -> WorkflowRunState {
    let actor_index = group.candidate.index;
    let dropped: HashSet<usize> = group.node_indexes.iter().copied().collect();
    let evicted: Vec<WorkflowRunNode> = group
        .node_indexes
        .iter()
        .map(|&index| run.nodes[index].clone())
        .collect();
    // A finished group leaves carrying "this subagent has finished"; an idle group only gives
    // way, its work has not started and it comes back to the table the moment it is given work
    // (activation), so no actorsSettled is recorded.
    let agent = EvictedAgent {
        phase_name: run.actors[actor_index].phase_name.clone(),
        delta: WorkflowRunUnlistedDelta {
            actors: Some(1),
            actors_settled: group.finished.then_some(1),
            actors_failed: group.finished.then_some(i64::from(group.candidate.failed)),
            settled: None,
        },
    };
    let mut next = with_unlisted_evictions(run, &evicted, Some(agent), limits);
    next.actors.remove(actor_index);
    next.nodes = std::mem::take(&mut next.nodes)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, node)| node)
        .collect();
    next.truncated = Some(true);
    next
}

/// A single node row leaves: a settled loose node, or the oldest settled node under the
/// newcomer's own name.
///
/// Both use the same bookkeeping because neither affects the account of **people**: no actor
/// leaves, so only the three node entries (the two run-level counters plus `settled` on the cell
/// of this node's birth phase).
fn evict_single_node(
    run: WorkflowRunState,
    candidate: &Candidate,
    limits: &WorkflowRunEntryLimits,
) -> WorkflowRunState {
    let node = run.nodes[candidate.index].clone();
    let mut next = with_unlisted_evictions(run, std::slice::from_ref(&node), None, limits);
    next.nodes.remove(candidate.index);
    next.truncated = Some(true);
    next
}

/// Records evicted entries in the two run-level counters and in the cells of their birth phases.
///
/// `nodesUnlisted` grows by **all** evicted nodes, `nodesUnlistedSettled` only by the **settled**
/// ones among them: an idle group leaves with still-queued nodes, which have not settled, and
/// counting them would inflate the completion.
fn with_unlisted_evictions(
    run: WorkflowRunState,
    nodes: &[WorkflowRunNode],
    agent: Option<EvictedAgent>,
    limits: &WorkflowRunEntryLimits,
) -> WorkflowRunState {
    let mut buckets = run.unlisted_by_phase.clone();
    if let Some(agent) = agent {
        buckets = add_to_unlisted_bucket(
            buckets.as_deref(),
            agent.phase_name.as_deref(),
            &agent.delta,
            limits.max_phases,
        );
    }
    let mut settled_count: u64 = 0;
    for node in nodes {
        if node.phase != WorkflowRunNodePhase::Settled {
            continue;
        }
        settled_count += 1;
        buckets = add_to_unlisted_bucket(
            buckets.as_deref(),
            node.phase_name.as_deref(),
            &WorkflowRunUnlistedDelta {
                settled: Some(1),
                ..WorkflowRunUnlistedDelta::default()
            },
            limits.max_phases,
        );
    }
    let settled_total = run.usage.nodes_unlisted_settled.unwrap_or(0) + settled_count;
    let mut next = run;
    next.usage.nodes_unlisted = Some(next.usage.nodes_unlisted.unwrap_or(0) + nodes.len() as u64);
    // At zero the whole key is absent (the same rule as workflow-runs-caps.ts).
    if settled_total > 0 {
        next.usage.nodes_unlisted_settled = Some(settled_total);
    }
    with_unlisted_buckets(next, buckets)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{
        WorkflowRunActorStatus, WorkflowRunUnlistedPhase,
    };

    const SMALL: WorkflowRunEntryLimits = WorkflowRunEntryLimits {
        max_actors: 2,
        max_nodes: 2,
        max_phases: 4,
    };

    fn base_run() -> WorkflowRunState {
        serde_json::from_value(json!({
            "runId": "r1",
            "status": "running",
            "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [],
            "nodes": [],
            "lastEventSequence": 0
        }))
        .expect("the base run deserializes")
    }

    fn actor(site: &str, ordinal: u64, phase: Option<&str>) -> WorkflowRunActor {
        WorkflowRunActor {
            site_id: site.to_string(),
            ordinal,
            name: None,
            session_id: None,
            status: WorkflowRunActorStatus::Waiting,
            phase_name: phase.map(str::to_string),
            model: None,
        }
    }

    fn node(
        site: &str,
        ordinal: u64,
        owner: Option<(&str, u64)>,
        phase: WorkflowRunNodePhase,
        outcome: Option<WorkflowRunNodeOutcome>,
    ) -> WorkflowRunNode {
        WorkflowRunNode {
            site_id: site.to_string(),
            ordinal,
            kind: None,
            phase,
            outcome,
            cached: None,
            actor_site_id: owner.map(|(s, _)| s.to_string()),
            actor_ordinal: owner.map(|(_, o)| o),
            phase_name: Some("P".to_string()),
            instructions_head: None,
            turn: None,
            tool_calls: None,
            last_tool: None,
        }
    }

    fn reference(site: &str, ordinal: u64) -> InstanceRef {
        InstanceRef {
            site_id: site.to_string(),
            ordinal,
        }
    }

    fn seat(
        event_type: &str,
        node_ref: InstanceRef,
        actor: Option<WorkflowRunActor>,
        born: bool,
    ) -> WorkflowNodeSeat {
        WorkflowNodeSeat {
            event_type: event_type.to_string(),
            actor_ref: actor.as_ref().map(|a| reference(&a.site_id, a.ordinal)),
            ref_: node_ref,
            actor,
            born,
            advances_water_mark: true,
        }
    }

    #[test]
    fn admission_tightens_only_after_an_overflow() {
        let mut run = base_run();
        assert!(admits_new_entry(&run, false));
        run.truncated = Some(true);
        assert!(!admits_new_entry(&run, false));
        assert!(admits_new_entry(&run, true));
    }

    #[test]
    fn a_full_actor_table_evicts_a_finished_group() {
        let mut run = base_run();
        run.actors = vec![actor("a", 0, Some("P")), actor("a", 1, Some("P"))];
        run.nodes = vec![
            node(
                "n",
                0,
                Some(("a", 0)),
                WorkflowRunNodePhase::Settled,
                Some(WorkflowRunNodeOutcome::Ok),
            ),
            node(
                "n",
                1,
                Some(("a", 1)),
                WorkflowRunNodePhase::Executing,
                None,
            ),
        ];
        let next = with_room_for_actor(run, &reference("a", 2), Some(SMALL));
        assert_eq!(next.actors.len(), 1);
        assert_eq!(next.actors[0].ordinal, 1);
        assert_eq!(next.nodes.len(), 1);
        assert_eq!(next.truncated, Some(true));
        assert_eq!(next.usage.nodes_unlisted, Some(1));
        assert_eq!(next.usage.nodes_unlisted_settled, Some(1));
        assert_eq!(
            next.unlisted_by_phase,
            Some(vec![WorkflowRunUnlistedPhase {
                phase_name: Some("P".to_string()),
                actors: 1,
                actors_settled: Some(1),
                actors_failed: None,
                settled: 1,
            }])
        );
    }

    #[test]
    fn running_groups_never_give_way() {
        let mut run = base_run();
        run.actors = vec![actor("a", 0, None), actor("a", 1, None)];
        run.nodes = vec![
            node(
                "n",
                0,
                Some(("a", 0)),
                WorkflowRunNodePhase::Executing,
                None,
            ),
            node("n", 1, Some(("a", 1)), WorkflowRunNodePhase::Queued, None),
        ];
        let before = run.clone();
        assert_eq!(
            with_room_for_actor(run, &reference("a", 2), Some(SMALL)),
            before
        );
    }

    #[test]
    fn queued_newcomers_evict_loose_settled_nodes_first() {
        let mut run = base_run();
        run.actors = vec![actor("a", 0, None)];
        run.nodes = vec![
            node("n", 0, Some(("a", 0)), WorkflowRunNodePhase::Settled, None),
            node("w", 0, None, WorkflowRunNodePhase::Settled, None),
        ];
        let seated = seat_workflow_node(
            run,
            &seat(
                "node-queued",
                reference("n", 9),
                Some(actor("a", 1, None)),
                true,
            ),
            Some(SMALL),
        );
        assert!(seated.admit_new);
        assert!(!seated.activated);
        assert_eq!(seated.run.nodes.len(), 1);
        assert_eq!(seated.run.nodes[0].site_id, "n");
        assert_eq!(seated.run.usage.nodes_unlisted, Some(1));
    }

    #[test]
    fn b2_rejects_births_of_unknown_owners_after_an_overflow() {
        let mut run = base_run();
        run.truncated = Some(true);
        let seated = seat_workflow_node(
            run,
            &seat(
                "node-queued",
                reference("n", 0),
                Some(actor("a", 5, None)),
                true,
            ),
            Some(SMALL),
        );
        assert!(!seated.admit_new);
    }

    #[test]
    fn activation_seats_the_instance_and_its_actor() {
        let mut run = base_run();
        run.truncated = Some(true);
        run.actors = vec![actor("a", 0, Some("P")), actor("a", 1, Some("P"))];
        run.nodes = vec![
            node("n", 0, Some(("a", 0)), WorkflowRunNodePhase::Settled, None),
            node("n", 1, Some(("a", 1)), WorkflowRunNodePhase::Queued, None),
        ];
        run.unlisted_by_phase = Some(vec![WorkflowRunUnlistedPhase {
            phase_name: Some("P".to_string()),
            actors: 3,
            actors_settled: None,
            actors_failed: None,
            settled: 0,
        }]);
        let newcomer = actor("a", 7, Some("P"));
        let mut dispatched = seat("node-dispatched", reference("n", 7), Some(newcomer), false);
        dispatched.actor_ref = Some(reference("a", 7));
        let seated = seat_workflow_node(run, &dispatched, Some(SMALL));
        assert!(seated.admit_new);
        assert!(seated.activated);
        let ordinals: Vec<u64> = seated.run.actors.iter().map(|a| a.ordinal).collect();
        assert_eq!(ordinals, [1, 7]);
        assert_eq!(seated.run.nodes.len(), 1);
        // +1 for the evicted finished group, -1 for the actor that came back.
        assert_eq!(
            seated.run.unlisted_by_phase.as_ref().map(|b| b[0].actors),
            Some(3)
        );
    }

    #[test]
    fn a_refused_settled_node_removes_its_orphan_actor() {
        let mut run = base_run();
        run.actors = vec![actor("a", 0, Some("Q"))];
        let refused = node(
            "n",
            0,
            Some(("a", 0)),
            WorkflowRunNodePhase::Settled,
            Some(WorkflowRunNodeOutcome::Failed),
        );
        let next = absorb_refused_settled_node(run, &refused, None);
        assert!(next.actors.is_empty());
        let cells = next.unlisted_by_phase.unwrap_or_default();
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].settled, 1);
        assert_eq!(cells[1].phase_name.as_deref(), Some("Q"));
        assert_eq!(cells[1].actors_failed, Some(1));
    }

    #[test]
    fn refused_actors_count_on_their_cell() {
        let next = absorb_refused_actor(base_run(), None, None);
        assert_eq!(
            serde_json::to_value(next.unlisted_by_phase).ok(),
            Some(json!([{"actors": 1, "settled": 0}]))
        );
    }

    #[test]
    fn new_lives_restart_overflowed_tables_only() {
        let mut run = base_run();
        run.actors = vec![actor("a", 0, None)];
        assert_eq!(workflow_run_tables_for_new_life(&run).actors.len(), 1);
        run.truncated = Some(true);
        assert!(workflow_run_tables_for_new_life(&run).actors.is_empty());
    }
}

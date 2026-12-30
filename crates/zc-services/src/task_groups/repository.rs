//! THIS FILE WRITES AND DELETES ROWS OF A USER'S BASE: the user's groups of tasks, who is in them,
//! the order of the view, and how each task was admitted. Port of
//! `packages/services/src/task-groups/repository.ts` (336 lines).
//!
//! WHAT IT WRITES, every value bound: `task_groups` (an upsert by id, the insert of a default group,
//! a delete by id), `task_group_members` (an insert, an update of the order, a delete by key and
//! task, a delete by group), `task_group_view_node_orders` (an upsert and an insert, a delete of a
//! task's row, a delete of a group's row), `task_group_admissions` (an upsert of `user_organized`,
//! an insert, an update of `system_kind`, an update of `creation_id`). It opens nothing, names no
//! place, touches no file and logs nothing.
//!
//! THE CALLER GUARDS THE CONNECTION: the repository borrows it and the clock, and holds no lock and
//! no thread. TWO PROCESSES ARE ORDERED BY `BEGIN IMMEDIATE`, with the busy limit of the connection.
//!
//! WHERE THE CALLER ALREADY HOLDS A TRANSACTION, THIS FILE NEITHER COMMITS NOR ROLLS BACK: a call
//! that fails can leave a part of its rows, and THE CALLER MUST ROLL BACK THEN. Otherwise a failed
//! call leaves every row as it was.
//!
//! NO BOUND: every read takes all rows of three tables, a writing call reads them again, and a new
//! group or a move numbers its whole list anew, as in the original.
//!
//! RECORDED DEVIATIONS, each with the original's side in a row:
//! - The clock is asked ONCE for a writing call, BEFORE its transaction, so no code that was handed
//!   in runs under the write lock; all stamps of one call are equal. The original asks it for each
//!   stamp (`save-clock-moves`, `admit-clock-moves`).
//! - WHERE THE ROLLBACK FAILS TOO, THE FIRST ERROR IS ANSWERED and that of the rollback is dropped;
//!   the original answers the rollback's (`rollback-fails-too`). THE TRANSACTION CAN THEN STILL BE
//!   OPEN ON THE CALLER'S CONNECTION, there as here.
//! - A stored colour that [`TaskGroupColor`] cannot hold is answered as gray. The base keeps its
//!   text, also through a `save` without a colour (`read-colour-unknown`).
//! - An entry of the order that is neither a task nor a group is left out of the answer of `read`;
//!   it keeps its place in the base and is numbered with the others (`read-node-type-unknown`).
//! - A column of the wrong kind is an error of the port's own that names the table and the column,
//!   never the value; a call judges only the columns it needs (`read-fraction`,
//!   `read-fraction-of-order`, `read-blob-title`, `read-null-id`).
//! - Whole numbers beyond 2 to the power of 53 are read; node refuses them (`read-beyond-2-53`).
//! - `ungroup` of a group whose id is the empty text: the original fails in its engine's parser of
//!   JSON, the port answers `task-group.invalid-group` (`ungroup-empty-id-stands`).
//!
//! KEPT: an empty id is no id, so `save` makes a new group and `move_` means the root. The tasks of
//! the feature behind `off_peak_task_id` go into a default group of their own: plain grouping by an
//! id, no logic of that feature.
//!
//! READ, NOT PROBED: `host_id` of a task is never stored, so two hosts whose tasks share a workspace
//! key and an id are one task here.
//!
//! No Debug: [`TaskGroupRepository`] and the private types, for they hold titles and paths. The
//! file's own errors are codes; none holds an id, a title or a path. An error of the base is handed
//! on with its words.
//!
//! Proven by the 76 rows of lanes/t26/task_groups_repository_probe.out (node:sqlite of node 26.15.0
//! over bases in memory; 24.14.0, which the original pins, is not measured).

use std::collections::HashSet;

use serde_json::json;
use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection, row_value};
use zc_shared::task_realtime_core::resolve_workspace_key;
use zc_shared::zcode_task_types::{CRON_DEFAULT_GROUP_ID, OFF_PEAK_DEFAULT_GROUP_ID};

use super::contract::{
    GroupNode, GroupNodeSide, GroupTaskFact, GroupTaskRef, MoveGroupNode, SaveTaskGroupInput,
    TaskGroup, TaskGroupColor, TaskGroupMember, TaskGroupOrder, TaskGroupOrderKind,
    TaskGroupPlacement, TaskGroupStructure,
};

const GROUP: &str = "group";
const TASK: &str = "task";

/// The key of a task in the order of the view: the JSON text of its workspace's key and its id.
pub fn group_task_key(task: &GroupTaskRef) -> String {
    key_text(&workspace_key(task), &task.task_id)
}

fn workspace_key(task: &GroupTaskRef) -> String {
    resolve_workspace_key(&task.workspace_path, task.workspace_identity.as_deref())
}

fn key_text(workspace_key: &str, task_id: &str) -> String {
    zc_json::stringify::to_string(&json!([workspace_key, task_id]))
}

/// The workspace's key and the id in the key of a task. The id of a group is no such text.
fn parts_of_key(key: &str) -> Result<(String, String), SharedError> {
    serde_json::from_str(key).map_err(|_| code("task-group.invalid-group"))
}

/// An entry of an order. Its type is the text of the base, which can be one that the port does not
/// know.
#[derive(Clone, PartialEq, Eq)]
struct OrderedNode {
    type_: String,
    key: String,
}

impl OrderedNode {
    fn new(type_: &str, key: impl Into<String>) -> Self {
        Self {
            type_: type_.to_owned(),
            key: key.into(),
        }
    }

    fn of(node: &GroupNode) -> Self {
        match node {
            GroupNode::Group { group_id } => Self::new(GROUP, group_id.as_str()),
            GroupNode::Task { task } => Self::new(TASK, group_task_key(task)),
        }
    }
}

/// The rows of the three tables, in the order of the original's queries.
struct Rows {
    groups: Vec<SqlRow>,
    members: Vec<SqlRow>,
    order: Vec<SqlRow>,
}

fn code(text: &str) -> SharedError {
    SharedError::message(text)
}

/// The text that a row holds under `name`; `column` names it in the error.
fn text(row: &SqlRow, name: &str, column: &str) -> Result<String, SharedError> {
    match row_value(row, name) {
        Some(SqlValue::Text(text)) => Ok(text.clone()),
        _ => Err(SharedError::message(format!("{column} is not a text"))),
    }
}

fn whole(row: &SqlRow, name: &str, column: &str) -> Result<i64, SharedError> {
    row_value(row, name)
        .and_then(SqlValue::as_integer)
        .ok_or_else(|| SharedError::message(format!("{column} is not a whole number")))
}

fn color_name(color: TaskGroupColor) -> &'static str {
    match color {
        TaskGroupColor::Gray => "gray",
        TaskGroupColor::Red => "red",
        TaskGroupColor::Orange => "orange",
        TaskGroupColor::Yellow => "yellow",
        TaskGroupColor::Green => "green",
        TaskGroupColor::Blue => "blue",
        TaskGroupColor::Purple => "purple",
    }
}

/// The colour of a stored text; gray for one that the port does not know.
fn color_of(name: &str) -> TaskGroupColor {
    match name {
        "red" => TaskGroupColor::Red,
        "orange" => TaskGroupColor::Orange,
        "yellow" => TaskGroupColor::Yellow,
        "green" => TaskGroupColor::Green,
        "blue" => TaskGroupColor::Blue,
        "purple" => TaskGroupColor::Purple,
        _ => TaskGroupColor::Gray,
    }
}

/// A group, and its colour as the base holds it.
fn group_of(row: &SqlRow) -> Result<(TaskGroup, String), SharedError> {
    let color = text(row, "color", "task_groups.color")?;
    let group = TaskGroup {
        id: text(row, "id", "task_groups.group_id")?,
        title: text(row, "title", "task_groups.title")?,
        color: color_of(&color),
        created_at: whole(row, "createdAt", "task_groups.created_at")?,
        updated_at: whole(row, "updatedAt", "task_groups.updated_at")?,
    };
    Ok((group, color))
}

/// The group that an id names. The empty text names none.
fn named(id: Option<&str>) -> Option<&str> {
    id.filter(|id| !id.is_empty())
}

/// `String.prototype.trim`.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|sign: char| (sign.is_whitespace() && sign != '\u{85}') || sign == '\u{feff}')
}

/// The groups of one base, over a connection that the caller guards.
pub struct TaskGroupRepository<'a> {
    db: &'a dyn SqliteConnection,
    now: &'a dyn Fn() -> i64,
}

impl<'a> TaskGroupRepository<'a> {
    pub fn new(db: &'a dyn SqliteConnection, now: &'a dyn Fn() -> i64) -> Self {
        Self { db, now }
    }

    /// Runs `run` in a transaction that `begin` opens, or in the caller's, which stays the caller's.
    fn transaction<T>(
        &self,
        begin: &str,
        run: impl FnOnce() -> Result<T, SharedError>,
    ) -> Result<T, SharedError> {
        if self.db.is_transaction() {
            return run();
        }
        self.db.exec(begin)?;
        let result = run().and_then(|answer| self.db.exec("COMMIT").map(|()| answer));
        if result.is_err() && self.db.is_transaction() {
            // The first error says why the call failed; that of the rollback is dropped.
            self.db.exec("ROLLBACK").ok();
        }
        result
    }

    /// Everything that is kept, as one moment of the base shows it.
    pub fn read(&self) -> Result<TaskGroupStructure, SharedError> {
        self.transaction("BEGIN", || {
            let rows = self.rows()?;
            let mut structure = TaskGroupStructure {
                groups: Vec::new(),
                members: Vec::new(),
                order: Vec::new(),
            };
            for row in &rows.groups {
                structure.groups.push(group_of(row)?.0);
            }
            for row in &rows.members {
                structure.members.push(TaskGroupMember {
                    group_id: text(row, "groupId", "task_group_members.group_id")?,
                    workspace_key: text(row, "workspaceKey", "task_group_members.workspace_key")?,
                    task_id: text(row, "taskId", "task_group_members.task_id")?,
                    sort_order: whole(row, "sortOrder", "task_group_members.sort_order")?,
                });
            }
            for row in &rows.order {
                let type_ = match text(row, "type", "task_group_view_node_orders.node_type")? {
                    known if known == GROUP => TaskGroupOrderKind::Group,
                    known if known == TASK => TaskGroupOrderKind::Task,
                    _ => continue,
                };
                structure.order.push(TaskGroupOrder {
                    type_,
                    key: text(row, "key", "task_group_view_node_orders.node_key")?,
                    sort_order: whole(row, "sortOrder", "task_group_view_node_orders.sort_order")?,
                });
            }
            Ok(structure)
        })
    }

    fn rows(&self) -> Result<Rows, SharedError> {
        Ok(Rows {
            groups: self.db.all(
                "SELECT group_id AS id,title,coalesce(color,'gray') AS color,\
                 created_at AS createdAt,updated_at AS updatedAt \
                 FROM task_groups ORDER BY created_at,group_id",
                &[],
            )?,
            members: self.db.all(
                "SELECT group_id AS groupId,workspace_key AS workspaceKey,task_id AS taskId,\
                 coalesce(sort_order,-added_at) AS sortOrder \
                 FROM task_group_members ORDER BY sortOrder,workspace_key,task_id",
                &[],
            )?,
            order: self.db.all(
                "SELECT node_type AS type,node_key AS key,sort_order AS sortOrder \
                 FROM task_group_view_node_orders ORDER BY sort_order,node_type,node_key",
                &[],
            )?,
        })
    }

    fn has_group(&self, id: &str) -> Result<bool, SharedError> {
        let sql = "SELECT 1 FROM task_groups WHERE group_id=?";
        Ok(self.db.get(sql, &[id.into()])?.is_some())
    }

    /// The group of a task.
    fn parent(&self, task: &GroupTaskRef) -> Result<Option<String>, SharedError> {
        self.db
            .get(
                "SELECT group_id FROM task_group_members WHERE workspace_key=? AND task_id=?",
                &[workspace_key(task).into(), task.task_id.as_str().into()],
            )?
            .map(|row| text(&row, "group_id", "task_group_members.group_id"))
            .transpose()
    }

    /// What stands in a group, or in the root: there the entries of the order that are neither a
    /// member of a group nor a group that is gone, and behind them the groups without an entry.
    fn children(&self, group: Option<&str>) -> Result<Vec<OrderedNode>, SharedError> {
        let rows = self.rows()?;
        let mut members = HashSet::new();
        let mut inside = Vec::new();
        for row in &rows.members {
            let key = key_text(
                &text(row, "workspaceKey", "task_group_members.workspace_key")?,
                &text(row, "taskId", "task_group_members.task_id")?,
            );
            if group.is_some_and(|id| row_value(row, "groupId") == Some(&id.into())) {
                inside.push(OrderedNode::new(TASK, key.as_str()));
            }
            members.insert(key);
        }
        if group.is_some() {
            return Ok(inside);
        }
        let mut groups = Vec::new();
        for row in &rows.groups {
            groups.push(text(row, "id", "task_groups.group_id")?);
        }
        let mut nodes = Vec::new();
        let mut ordered = HashSet::new();
        for row in &rows.order {
            let node = OrderedNode {
                type_: text(row, "type", "task_group_view_node_orders.node_type")?,
                key: text(row, "key", "task_group_view_node_orders.node_key")?,
            };
            if node.type_ == GROUP {
                if !groups.contains(&node.key) {
                    continue;
                }
                ordered.insert(node.key.clone());
            } else if members.contains(&node.key) {
                continue;
            }
            nodes.push(node);
        }
        nodes.extend(
            groups
                .into_iter()
                .filter(|id| !ordered.contains(id))
                .map(|id| OrderedNode::new(GROUP, id)),
        );
        Ok(nodes)
    }

    /// Numbers the entries of a group, or of the root, from 0.
    fn write_order(
        &self,
        nodes: &[OrderedNode],
        group: Option<&str>,
        now: i64,
    ) -> Result<(), SharedError> {
        for (position, node) in (0_i64..).zip(nodes) {
            if let Some(group) = group {
                let (workspace_key, task_id) = parts_of_key(&node.key)?;
                self.db.run(
                    "UPDATE task_group_members SET sort_order=?,updated_at=? \
                     WHERE group_id=? AND workspace_key=? AND task_id=?",
                    &[
                        position.into(),
                        now.into(),
                        group.into(),
                        workspace_key.into(),
                        task_id.into(),
                    ],
                )?;
            } else {
                self.db.run(
                    "INSERT INTO task_group_view_node_orders\
                     (node_type,node_key,sort_order,created_at,updated_at) VALUES(?,?,?,?,?) \
                     ON CONFLICT(node_type,node_key) DO UPDATE SET \
                     sort_order=excluded.sort_order,updated_at=excluded.updated_at",
                    &[
                        node.type_.as_str().into(),
                        node.key.as_str().into(),
                        position.into(),
                        now.into(),
                        now.into(),
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// Puts a group that was just written in front of the root.
    fn lead_with_group(&self, id: &str, now: i64) -> Result<(), SharedError> {
        let mut nodes = vec![OrderedNode::new(GROUP, id)];
        nodes.extend(
            self.children(None)?
                .into_iter()
                .filter(|node| node.key != id),
        );
        self.write_order(&nodes, None, now)
    }

    /// Changes the group with the id of `input`, or makes one.
    pub fn save(&self, input: &SaveTaskGroupInput) -> Result<TaskGroup, SharedError> {
        let now = (self.now)();
        self.transaction("BEGIN IMMEDIATE", || {
            let previous = match named(input.id.as_deref()) {
                None => None,
                Some(id) => {
                    let rows = self.rows()?;
                    let row = rows
                        .groups
                        .iter()
                        .find(|row| row_value(row, "id") == Some(&id.into()))
                        .ok_or_else(|| code("task-group.not-found"))?;
                    Some(group_of(row)?)
                }
            };
            let is_new = previous.is_none();
            let (mut group, mut color) = previous.unwrap_or_else(|| {
                let group = TaskGroup {
                    id: zc_libs::ids::uuid_v4(),
                    title: "New group".to_owned(),
                    color: TaskGroupColor::Gray,
                    created_at: now,
                    updated_at: now,
                };
                (group, color_name(TaskGroupColor::Gray).to_owned())
            });
            if let Some(title) = &input.title {
                group.title = js_trim(title).to_owned();
            }
            if let Some(wanted) = input.color {
                group.color = wanted;
                color = color_name(wanted).to_owned();
            }
            group.updated_at = now;
            if group.title.is_empty() {
                return Err(code("task-group.title-required"));
            }
            self.db.run(
                "INSERT INTO task_groups(group_id,title,color,created_at,updated_at) \
                 VALUES(?,?,?,?,?) ON CONFLICT(group_id) DO UPDATE SET \
                 title=excluded.title,color=excluded.color,updated_at=excluded.updated_at",
                &[
                    group.id.as_str().into(),
                    group.title.as_str().into(),
                    color.into(),
                    group.created_at.into(),
                    group.updated_at.into(),
                ],
            )?;
            if is_new {
                self.lead_with_group(&group.id, now)?;
            }
            Ok(group)
        })
    }

    /// Takes a group away; its tasks stand in its place in the root.
    pub fn ungroup(&self, id: &str) -> Result<(), SharedError> {
        let now = (self.now)();
        self.transaction("BEGIN IMMEDIATE", || {
            if !self.has_group(id)? {
                return Ok(());
            }
            let members = self.children(named(Some(id)))?;
            let gone = OrderedNode::new(GROUP, id);
            let mut root = Vec::new();
            for node in self.children(None)? {
                if node == gone {
                    root.extend(members.iter().cloned());
                } else {
                    root.push(node);
                }
            }
            for member in &members {
                let (workspace_key, task_id) = parts_of_key(&member.key)?;
                self.mark_organized(&workspace_key, &task_id)?;
            }
            for sql in [
                "DELETE FROM task_group_members WHERE group_id=?",
                "DELETE FROM task_groups WHERE group_id=?",
                "DELETE FROM task_group_view_node_orders WHERE node_type='group' AND node_key=?",
            ] {
                self.db.run(sql, &[id.into()])?;
            }
            self.write_order(&root, None, now)
        })
    }

    /// The user has sorted this task: no default group takes it any more.
    fn mark_organized(&self, workspace_key: &str, task_id: &str) -> Result<(), SharedError> {
        self.db.run(
            "INSERT INTO task_group_admissions(workspace_key,task_id,user_organized) \
             VALUES(?,?,1) ON CONFLICT(workspace_key,task_id) DO UPDATE SET user_organized=1",
            &[workspace_key.into(), task_id.into()],
        )
    }

    /// Puts a group or a task beside its anchor, or in front where it has none.
    pub fn move_(&self, input: &MoveGroupNode) -> Result<(), SharedError> {
        let now = (self.now)();
        self.transaction("BEGIN IMMEDIATE", || self.move_inside(input, true, now))
    }

    fn move_inside(
        &self,
        input: &MoveGroupNode,
        manual: bool,
        now: i64,
    ) -> Result<(), SharedError> {
        let node = OrderedNode::of(&input.node);
        let target = named(input.group_id.as_deref());
        let parent = match &input.node {
            GroupNode::Task { task } => self.parent(task)?,
            GroupNode::Group { .. } => None,
        };
        if parent != input.source_group_id {
            return Err(code("task-group.stale-source"));
        }
        if let GroupNode::Group { group_id } = &input.node
            && (target.is_some() || !self.has_group(group_id)?)
        {
            return Err(code("task-group.invalid-group"));
        }
        if let Some(id) = target
            && !self.has_group(id)?
        {
            return Err(code("task-group.not-found"));
        }
        let mut destination = self.children(target)?;
        destination.retain(|candidate| *candidate != node);
        let index = match &input.anchor {
            None => 0,
            Some(anchor) => {
                let beside = OrderedNode::of(&anchor.node);
                let at = destination
                    .iter()
                    .position(|candidate| *candidate == beside)
                    .ok_or_else(|| code("task-group.stale-anchor"))?;
                at + usize::from(anchor.side == GroupNodeSide::After)
            }
        };
        destination.insert(index, node);
        if let GroupNode::Task { task } = &input.node {
            let workspace_key = workspace_key(task);
            if manual {
                self.mark_organized(&workspace_key, &task.task_id)?;
            }
            self.remove_member(&workspace_key, &task.task_id)?;
            if let Some(id) = target {
                let identity = task
                    .workspace_identity
                    .as_deref()
                    .map_or(SqlValue::Null, SqlValue::from);
                self.db.run(
                    "INSERT INTO task_group_members(group_id,workspace_key,workspace_path,\
                     workspace_identity,task_id,sort_order,added_at,created_at,updated_at) \
                     VALUES(?,?,?,?,?,0,?,?,?)",
                    &[
                        id.into(),
                        workspace_key.into(),
                        task.workspace_path.as_str().into(),
                        identity,
                        task.task_id.as_str().into(),
                        now.into(),
                        now.into(),
                        now.into(),
                    ],
                )?;
            }
        }
        self.write_order(&destination, target, now)
    }

    fn remove_member(&self, workspace_key: &str, task_id: &str) -> Result<(), SharedError> {
        self.db.run(
            "DELETE FROM task_group_members WHERE workspace_key=? AND task_id=?",
            &[workspace_key.into(), task_id.into()],
        )
    }

    /// Registers tasks, the oldest first, so that the newest stands in front. A task that is
    /// registered keeps its place, whatever happens to it later.
    pub fn admit(
        &self,
        tasks: &[GroupTaskFact],
        placement: Option<&TaskGroupPlacement>,
    ) -> Result<(), SharedError> {
        let now = (self.now)();
        self.transaction("BEGIN IMMEDIATE", || {
            let mut sorted: Vec<&GroupTaskFact> = tasks.iter().collect();
            sorted.sort_by_key(|fact| fact.created_at.unwrap_or(0));
            for fact in sorted {
                self.admit_one(fact, placement, now)?;
            }
            Ok(())
        })
    }

    fn admit_one(
        &self,
        fact: &GroupTaskFact,
        placement: Option<&TaskGroupPlacement>,
        now: i64,
    ) -> Result<(), SharedError> {
        let task = &fact.task;
        let workspace_key = workspace_key(task);
        let key = group_task_key(task);
        let ids =
            || -> [SqlValue; 2] { [workspace_key.as_str().into(), task.task_id.as_str().into()] };
        if fact.deleted == Some(true) {
            self.remove_member(&workspace_key, &task.task_id)?;
            self.db.run(
                "DELETE FROM task_group_view_node_orders WHERE node_type='task' AND node_key=?",
                &[key.into()],
            )?;
            // The deletion can come late. The mark stays, so that an older fact of the task without
            // it brings the task into no group again.
            return self.mark_organized(&workspace_key, &task.task_id);
        }
        let admission = self.db.get(
            "SELECT * FROM task_group_admissions WHERE workspace_key=? AND task_id=?",
            &ids(),
        )?;
        let (has_kind, has_creation, organized) = match &admission {
            Some(row) => {
                let stands =
                    |name: &str| row_value(row, name).is_some_and(|value| *value != SqlValue::Null);
                let organized = whole(
                    row,
                    "user_organized",
                    "task_group_admissions.user_organized",
                )?;
                (stands("system_kind"), stands("creation_id"), organized != 0)
            }
            None => (
                false,
                false,
                self.register(task, &workspace_key, &key, now)?,
            ),
        };
        let kind = if named(fact.cron_automation_id.as_deref()).is_some() {
            Some(("cron", CRON_DEFAULT_GROUP_ID, TaskGroupColor::Blue))
        } else if named(fact.off_peak_task_id.as_deref()).is_some() {
            Some((
                "off-peak",
                OFF_PEAK_DEFAULT_GROUP_ID,
                TaskGroupColor::Purple,
            ))
        } else {
            None
        };
        if let Some((kind, id, color)) = kind
            && !has_kind
        {
            let [workspace, task_id] = ids();
            self.db.run(
                "UPDATE task_group_admissions SET system_kind=? WHERE workspace_key=? AND task_id=?",
                &[kind.into(), workspace, task_id],
            )?;
            // Only the first time that its kind is known brings a task into a default group: what
            // the user has sorted since is not undone.
            if !organized
                && fact.archived != Some(true)
                && named(self.parent(task)?.as_deref()).is_none()
            {
                if !self.has_group(id)? {
                    self.db.run(
                        "INSERT INTO task_groups VALUES(?,?,?,?,?)",
                        &[
                            id.into(),
                            kind.into(),
                            color_name(color).into(),
                            now.into(),
                            now.into(),
                        ],
                    )?;
                    self.lead_with_group(id, now)?;
                }
                let input = MoveGroupNode {
                    node: GroupNode::Task { task: task.clone() },
                    source_group_id: None,
                    group_id: Some(id.to_owned()),
                    anchor: None,
                };
                self.move_inside(&input, false, now)?;
            }
        }
        if let Some(placement) = placement
            && !has_creation
            && group_task_key(&placement.task) == key
        {
            if !organized {
                let group_id = match named(placement.group_id.as_deref()) {
                    Some(id) if self.has_group(id)? => Some(id.to_owned()),
                    _ => None,
                };
                let input = MoveGroupNode {
                    node: GroupNode::Task { task: task.clone() },
                    source_group_id: self.parent(task)?,
                    group_id,
                    anchor: None,
                };
                self.move_inside(&input, true, now)?;
            }
            let [workspace, task_id] = ids();
            self.db.run(
                "UPDATE task_group_admissions SET creation_id=? WHERE workspace_key=? AND task_id=?",
                &[placement.creation_id.as_str().into(), workspace, task_id],
            )?;
        }
        Ok(())
    }

    /// Registers a task that has no admission yet, and answers whether the user has sorted it: a
    /// task that an older version placed counts so. Any other gets one place in front of the root,
    /// and no other row is numbered anew for it.
    fn register(
        &self,
        task: &GroupTaskRef,
        workspace_key: &str,
        key: &str,
        now: i64,
    ) -> Result<bool, SharedError> {
        let placed = self.parent(task)?.is_some()
            || self
                .db
                .get(
                    "SELECT 1 FROM task_group_view_node_orders WHERE node_type='task' AND node_key=?",
                    &[key.into()],
                )?
                .is_some();
        self.db.run(
            "INSERT INTO task_group_admissions(workspace_key,task_id,user_organized) VALUES(?,?,?)",
            &[
                workspace_key.into(),
                task.task_id.as_str().into(),
                i64::from(placed).into(),
            ],
        )?;
        if !placed {
            // The number goes back as the base answers it, a fraction too.
            let first = self
                .db
                .get(
                    "SELECT coalesce(min(sort_order),0)-1 AS n FROM task_group_view_node_orders",
                    &[],
                )?
                .and_then(|row| row_value(&row, "n").cloned())
                .ok_or_else(|| {
                    code("task_group_view_node_orders.sort_order is not a whole number")
                })?;
            self.db.run(
                "INSERT INTO task_group_view_node_orders\
                 (node_type,node_key,sort_order,created_at,updated_at) VALUES('task',?,?,?,?)",
                &[key.into(), first, now.into(), now.into()],
            )?;
        }
        Ok(placed)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use rusqlite::types::{Value as Bound, ValueRef};
    use serde_json::{Map, Value, json};
    use zc_shared::errors::SharedError;
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection};

    use super::{TaskGroupRepository, group_task_key};
    use crate::session::tasks_database::schema_v1::TASK_INDEX_SCHEMA;
    use crate::task_groups::contract::{
        GroupNode, GroupNodeAnchor, GroupNodeSide, GroupTaskFact, GroupTaskRef, MoveGroupNode,
        SaveTaskGroupInput, TaskGroup, TaskGroupColor, TaskGroupOrderKind, TaskGroupPlacement,
        TaskGroupStructure,
    };
    use crate::task_groups::migration_v6::TASK_GROUP_ADMISSIONS_SQL;

    const RECORD: &str = include_str!("../../../../lanes/t26/task_groups_repository_probe.out");
    const DUMPS: [(&str, &str); 4] = [
        ("task_groups", "created_at,title,group_id"),
        (
            "task_group_members",
            "group_id,sort_order,task_id,workspace_key",
        ),
        (
            "task_group_view_node_orders",
            "sort_order,node_type,node_key",
        ),
        ("task_group_admissions", "workspace_key,task_id"),
    ];
    const COLOURS: [(&str, TaskGroupColor); 7] = [
        ("gray", TaskGroupColor::Gray),
        ("red", TaskGroupColor::Red),
        ("orange", TaskGroupColor::Orange),
        ("yellow", TaskGroupColor::Yellow),
        ("green", TaskGroupColor::Green),
        ("blue", TaskGroupColor::Blue),
        ("purple", TaskGroupColor::Purple),
    ];

    fn failure(error: rusqlite::Error) -> SharedError {
        SharedError::message(error.to_string())
    }

    /// A base in memory. A statement that begins with a text of `fails`, or the call whose number,
    /// counted from 1, is `fails_at`, fails instead of running.
    struct Door {
        base: rusqlite::Connection,
        fails: Vec<String>,
        fails_at: Cell<usize>,
        calls: Cell<usize>,
    }

    impl Door {
        fn step(&self, sql: &str) -> Result<(), SharedError> {
            self.calls.set(self.calls.get() + 1);
            if self.calls.get() == self.fails_at.get() {
                return Err(SharedError::message("planted by number"));
            }
            match self.fails.iter().find(|text| sql.starts_with(*text)) {
                Some(text) => Err(SharedError::message(format!("planted: {text}"))),
                None => Ok(()),
            }
        }
    }

    impl SqliteConnection for Door {
        fn exec(&self, sql: &str) -> Result<(), SharedError> {
            self.step(sql)?;
            self.base.execute_batch(sql).map_err(failure)
        }

        fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            self.step(sql)?;
            select(&self.base, sql, params)
        }

        fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError> {
            self.step(sql)?;
            self.base
                .execute(sql, rusqlite::params_from_iter(bound(params)))
                .map(|_| ())
                .map_err(failure)
        }

        fn is_transaction(&self) -> bool {
            !self.base.is_autocommit()
        }

        fn open(&self, _: &str, _: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
            Err(SharedError::message("no base is opened here"))
        }
    }

    fn bound(values: &[SqlValue]) -> Vec<Bound> {
        values
            .iter()
            .map(|value| match value {
                SqlValue::Null => Bound::Null,
                SqlValue::Integer(value) => Bound::Integer(*value),
                SqlValue::Real(value) => Bound::Real(*value),
                SqlValue::Text(value) => Bound::Text(value.clone()),
                SqlValue::Blob(value) => Bound::Blob(value.clone()),
            })
            .collect()
    }

    fn select(
        base: &rusqlite::Connection,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<SqlRow>, SharedError> {
        let mut statement = base.prepare(sql).map_err(failure)?;
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let mut found = statement
            .query(rusqlite::params_from_iter(bound(params)))
            .map_err(failure)?;
        let mut answer = Vec::new();
        while let Some(row) = found.next().map_err(failure)? {
            let mut columns = Vec::new();
            for (index, name) in names.iter().enumerate() {
                let value = match row.get_ref(index).map_err(failure)? {
                    ValueRef::Null => SqlValue::Null,
                    ValueRef::Integer(value) => SqlValue::Integer(value),
                    ValueRef::Real(value) => SqlValue::Real(value),
                    ValueRef::Text(bytes) => {
                        SqlValue::Text(String::from_utf8_lossy(bytes).into_owned())
                    }
                    ValueRef::Blob(bytes) => SqlValue::Blob(bytes.to_vec()),
                };
                columns.push((name.clone(), value));
            }
            answer.push(columns);
        }
        Ok(answer)
    }

    /// Every column of every row of the four tables, in the form of the record.
    fn dump(door: &Door) -> Value {
        let mut tables = Map::new();
        for (table, by) in DUMPS {
            let rows = select(
                &door.base,
                &format!("SELECT * FROM {table} ORDER BY {by}"),
                &[],
            )
            .expect("a table of the test is read");
            let rows: Vec<Value> = rows
                .into_iter()
                .map(|row| {
                    let columns: Map<String, Value> = row
                        .into_iter()
                        .map(|(name, value)| (name, json_of(&value)))
                        .collect();
                    Value::Object(columns)
                })
                .collect();
            tables.insert(table.to_owned(), Value::Array(rows));
        }
        Value::Object(tables)
    }

    fn json_of(value: &SqlValue) -> Value {
        match value {
            SqlValue::Null => Value::Null,
            SqlValue::Integer(value) if value.unsigned_abs() < (1 << 53) => json!(value),
            SqlValue::Integer(value) => json!({ "integer": value.to_string() }),
            SqlValue::Real(value) => json!({ "real": value }),
            SqlValue::Text(value) => json!(value),
            SqlValue::Blob(value) => json!({ "blob": value }),
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn list(value: &Value) -> &Vec<Value> {
        value.as_array().expect("a list of the record")
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("a text of the record").to_owned()
    }

    fn maybe(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    fn task_of(value: &Value) -> GroupTaskRef {
        GroupTaskRef {
            host_id: text(&value["hostId"]),
            workspace_path: text(&value["workspacePath"]),
            workspace_identity: maybe(&value["workspaceIdentity"]),
            task_id: text(&value["taskId"]),
        }
    }

    fn node_of(value: &Value) -> GroupNode {
        if value["type"] == "group" {
            GroupNode::Group {
                group_id: text(&value["groupId"]),
            }
        } else {
            GroupNode::Task {
                task: task_of(&value["task"]),
            }
        }
    }

    fn fact_of(value: &Value) -> GroupTaskFact {
        GroupTaskFact {
            task: task_of(value),
            cron_automation_id: maybe(&value["cronAutomationId"]),
            off_peak_task_id: maybe(&value["offPeakTaskId"]),
            created_at: value["createdAt"].as_i64(),
            archived: value["archived"].as_bool(),
            deleted: value["deleted"].as_bool(),
        }
    }

    fn colour_name(colour: TaskGroupColor) -> &'static str {
        COLOURS
            .iter()
            .find(|(_, one)| *one == colour)
            .expect("every colour has a name")
            .0
    }

    fn group_json(group: &TaskGroup) -> Value {
        json!({
            "id": group.id,
            "title": group.title,
            "color": colour_name(group.color),
            "createdAt": group.created_at,
            "updatedAt": group.updated_at,
        })
    }

    fn structure_json(structure: &TaskGroupStructure) -> Value {
        let members: Vec<Value> = structure
            .members
            .iter()
            .map(|member| {
                json!({
                    "groupId": member.group_id,
                    "workspaceKey": member.workspace_key,
                    "taskId": member.task_id,
                    "sortOrder": member.sort_order,
                })
            })
            .collect();
        let order: Vec<Value> = structure
            .order
            .iter()
            .map(|entry| {
                let kind = match entry.type_ {
                    TaskGroupOrderKind::Group => "group",
                    TaskGroupOrderKind::Task => "task",
                };
                json!({ "type": kind, "key": entry.key, "sortOrder": entry.sort_order })
            })
            .collect();
        json!({
            "groups": structure.groups.iter().map(group_json).collect::<Vec<_>>(),
            "members": members,
            "order": order,
        })
    }

    /// Runs a call of the record.
    fn play(repository: &TaskGroupRepository<'_>, call: &Value) -> Result<Value, SharedError> {
        let input = &call["input"];
        match text(&call["fn"]).as_str() {
            "read" => repository.read().map(|answer| structure_json(&answer)),
            "save" => {
                let color = maybe(&input["color"]).map(|name| {
                    COLOURS
                        .iter()
                        .find(|(one, _)| *one == name)
                        .expect("a colour of the record")
                        .1
                });
                let input = SaveTaskGroupInput {
                    id: maybe(&input["id"]),
                    title: maybe(&input["title"]),
                    color,
                };
                repository.save(&input).map(|group| group_json(&group))
            }
            "ungroup" => repository.ungroup(&text(&call["id"])).map(|()| Value::Null),
            "move" => {
                let anchor = input.get("anchor").map(|anchor| GroupNodeAnchor {
                    node: node_of(&anchor["node"]),
                    side: if anchor["side"] == "after" {
                        GroupNodeSide::After
                    } else {
                        GroupNodeSide::Before
                    },
                });
                let input = MoveGroupNode {
                    node: node_of(&input["node"]),
                    source_group_id: maybe(&input["sourceGroupId"]),
                    group_id: maybe(&input["groupId"]),
                    anchor,
                };
                repository.move_(&input).map(|()| Value::Null)
            }
            "admit" => {
                let tasks: Vec<GroupTaskFact> = list(&call["tasks"]).iter().map(fact_of).collect();
                let placement = call.get("placement").map(|placement| TaskGroupPlacement {
                    task: task_of(&placement["task"]),
                    group_id: maybe(&placement["groupId"]),
                    creation_id: text(&placement["creationId"]),
                });
                repository
                    .admit(&tasks, placement.as_ref())
                    .map(|()| Value::Null)
            }
            _ => panic!("a call of the record that the test does not know"),
        }
    }

    fn door_of(case: &Value) -> Door {
        let base = rusqlite::Connection::open_in_memory().expect("a base in memory opens");
        base.execute_batch(TASK_INDEX_SCHEMA).expect("the tables");
        base.execute_batch(TASK_GROUP_ADMISSIONS_SQL)
            .expect("the table of admissions");
        for sql in list(&case["seed"]) {
            base.execute_batch(&text(sql)).expect("a row of the seed");
        }
        if case["begin"] == true {
            base.execute_batch("BEGIN").expect("the caller begins");
        }
        Door {
            base,
            fails: list(&case["fails"]).iter().map(text).collect(),
            fails_at: Cell::new(0),
            calls: Cell::new(0),
        }
    }

    /// The random ids as the record writes them. A call makes one at most, so their order is that of
    /// the calls.
    fn mask(value: &mut Value, ids: &mut Vec<String>) {
        match value {
            Value::String(text) => {
                let bytes = text.as_bytes();
                if bytes.len() == 36
                    && [8, 13, 18, 23].iter().all(|at| bytes[*at] == b'-')
                    && bytes[14] == b'4'
                {
                    let at = ids.iter().position(|id| id == text).unwrap_or_else(|| {
                        ids.push(text.clone());
                        ids.len() - 1
                    });
                    *text = format!("@ID{}@", at + 1);
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| mask(item, ids)),
            Value::Object(members) => members.values_mut().for_each(|item| mask(item, ids)),
            _ => {}
        }
    }

    /// Where the clock of a row moves, the stamps of a call become the first one.
    fn still(value: &mut Value, now: i64) {
        match value {
            Value::Number(number) => {
                if number
                    .as_i64()
                    .is_some_and(|at| (now..now + 100).contains(&at))
                {
                    *value = json!(now);
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| still(item, now)),
            Value::Object(members) => members.values_mut().for_each(|item| still(item, now)),
            _ => {}
        }
    }

    /// What the port answers where it differs from the original, by the rulings in the header: the
    /// answer or the error's text.
    fn own_side(name: &str, index: usize, original: &Value) -> Option<Result<Value, &'static str>> {
        match (name, index) {
            ("ungroup-empty-id-stands", 0) => Some(Err("task-group.invalid-group")),
            ("rollback-fails-too", 0) => {
                Some(Err("planted: INSERT INTO task_group_view_node_orders"))
            }
            ("read-beyond-2-53", 0) => Some(Ok(json!({
                "groups": [{
                    "id": "g1",
                    "title": "One",
                    "color": "blue",
                    "createdAt": 9_007_199_254_740_993_i64,
                    "updatedAt": 90_071_992_547_409_931_i64,
                }],
                "members": [],
                "order": [],
            }))),
            ("read-colour-unknown", 0) => {
                let mut answer = original.clone();
                answer["groups"][0]["color"] = json!("gray");
                Some(Ok(answer))
            }
            ("read-colour-unknown", 1) => {
                let mut answer = original.clone();
                answer["color"] = json!("gray");
                Some(Ok(answer))
            }
            ("read-node-type-unknown", 0) => {
                let mut answer = original.clone();
                answer["order"]
                    .as_array_mut()
                    .expect("the order of the answer")
                    .retain(|entry| entry["type"] != "folder");
                Some(Ok(answer))
            }
            ("read-fraction", 0) => {
                Some(Err("task_group_members.sort_order is not a whole number"))
            }
            ("read-fraction-of-order", 0) => Some(Err(
                "task_group_view_node_orders.sort_order is not a whole number",
            )),
            ("read-blob-title", 0) => Some(Err("task_groups.title is not a text")),
            ("read-null-id", 0) => Some(Err("task_groups.group_id is not a text")),
            _ => None,
        }
    }

    #[test]
    fn every_key_is_that_of_the_original() {
        let rows = rows("key");
        assert_eq!(rows.len(), 6);
        for (at, row) in rows.iter().enumerate() {
            assert!(
                row["key"] == group_task_key(&task_of(&row["task"])).as_str(),
                "key {at}"
            );
        }
    }

    #[test]
    fn every_case_goes_as_its_row() {
        let cases = rows("case");
        assert_eq!(cases.len(), 69);
        let (mut wrong, mut own) = (Vec::new(), 0);
        for case in &cases {
            let name = text(&case["name"]);
            let door = door_of(case);
            let mut ids = Vec::new();
            let mut last = dump(&door);
            if last != case["before"] {
                wrong.push(format!("{name}: before"));
            }
            for (index, call) in list(&case["calls"]).iter().enumerate() {
                let now = call["now"].as_i64().expect("the clock of a call");
                let step = call["step"].as_i64().expect("the step of a clock");
                let asked = Cell::new(0_i64);
                let under_the_lock = Cell::new(false);
                let clock = || {
                    under_the_lock.set(under_the_lock.get() || door.is_transaction());
                    asked.set(asked.get() + 1);
                    now + step * (asked.get() - 1)
                };
                let answer = play(&TaskGroupRepository::new(&door, &clock), call);
                let mut part = |good: bool, what: &str| {
                    if !good {
                        wrong.push(format!("{name}/{index}: {what}"));
                    }
                };
                part(
                    asked.get() == i64::from(call["fn"] != "read"),
                    "the clock is asked once",
                );
                part(
                    case["begin"] == true || !under_the_lock.get(),
                    "the clock is asked before the transaction",
                );
                let expected = own_side(&name, index, &call["answer"]);
                own += usize::from(expected.is_some());
                let expected = expected.unwrap_or_else(|| match call.get("answer") {
                    Some(answer) => Ok(answer.clone()),
                    None => Err(call["error"]["message"].as_str().expect("an error's text")),
                });
                match (answer, expected) {
                    (Ok(mut answer), Ok(mut expected)) => {
                        mask(&mut answer, &mut ids);
                        if step != 0 {
                            still(&mut expected, now);
                        }
                        part(answer == expected, "answer");
                    }
                    (Err(error), Err(expected)) => part(error.to_string() == expected, "error"),
                    _ => part(false, "an answer against an error"),
                }
                part(call["open"] == door.is_transaction(), "open");
                let mut after = dump(&door);
                mask(&mut after, &mut ids);
                let mut expected = match &call["after"] {
                    Value::Null => last,
                    after => after.clone(),
                };
                if step != 0 {
                    still(&mut expected, now);
                }
                part(after == expected, "after");
                last = after;
            }
        }
        assert_eq!(own, 10, "the calls in which the port differs");
        assert!(wrong.is_empty(), "{} parts: {wrong:?}", wrong.len());
    }

    #[test]
    fn a_call_that_fails_at_any_step_leaves_every_row_as_it_was() {
        let (mut wrong, mut planted) = (Vec::new(), 0);
        for case in rows("case")
            .iter()
            .filter(|case| case["begin"] == false && list(&case["fails"]).is_empty())
        {
            let calls = list(&case["calls"]);
            let (tested, first) = calls.split_last().expect("a case has a call");
            let name = text(&case["name"]);
            // The rollback of a call that fails by itself would be a step too: such a call is judged
            // by the test of the rows alone.
            if tested.get("error").is_some()
                || matches!(
                    own_side(&name, first.len(), &tested["answer"]),
                    Some(Err(_))
                )
            {
                continue;
            }
            for number in 1.. {
                let door = door_of(case);
                let clock = || 1000;
                let repository = TaskGroupRepository::new(&door, &clock);
                for call in first {
                    // An answer or an error: both are judged by the test of the rows.
                    play(&repository, call).ok();
                }
                let before = dump(&door);
                door.calls.set(0);
                door.fails_at.set(number);
                let answer = play(&repository, tested);
                if door.calls.get() < number {
                    break;
                }
                planted += 1;
                let named = answer.is_err_and(|error| error.to_string() == "planted by number");
                if !named || door.is_transaction() || dump(&door) != before {
                    wrong.push(format!("{name}: step {number}"));
                }
            }
        }
        assert!(planted > 500, "{planted} steps");
        assert!(wrong.is_empty(), "{} steps: {wrong:?}", wrong.len());
    }
}

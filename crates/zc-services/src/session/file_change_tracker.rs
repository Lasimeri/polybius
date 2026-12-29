//! Port of `packages/services/src/session/fileChangeTracker.ts` (241 lines).
//!
//! What the agent wrote into files, turn by turn, with the content before and after. A file that is
//! written several times in one turn keeps its first "before" and its last "after". From it come the
//! contents that a rewind to a turn restores, and what a whole session did to its files. It opens no
//! file. Nothing in the original calls this file but its test.
//!
//! WHAT STOOD IN A FILE BEFORE A WRITE HAS THREE CASES, [`OriginalContent`]: a text, no file (null:
//! a rewind deletes the file), and ABSENT, where the saved snapshot has no such member. The original
//! hands undefined on there in every answer and leaves the member out when it saves. A CALLER MUST
//! NOT TAKE ABSENT FOR "THE FILE DID NOT EXIST".
//!
//! Members of a saved snapshot that this file does not know are kept and saved again, as the
//! original's spread does. One is real: `contentRefs` (zcode-task-types-core.ts, line 1087) says that
//! the texts of the snapshot were cut, so A CALLER THAT WRITES A FILE LOOKS FOR IT IN
//! [`FileSnapshot::extra`] FIRST. Unknown members of a turn are dropped, by the original too.
//!
//! RECORDED DEVIATIONS:
//! - `record` on a tracker without a turn whose cursor was restored is an error; the original throws
//!   a TypeError there, for it reads a member of undefined.
//! - The answers borrow and [`SessionFileChangeTracker::serialize`] answers a copy; the original's
//!   are its live objects, which a later `record` changes.
//! - A saved turn index or count of writes that is no whole number is refused when it is parsed.
//! - `restore_current_turn_index` takes a whole number. The original takes any: it ignores NaN and
//!   the infinities, cuts a fraction off, and never moves the cursor back. At the greatest i64 a new
//!   turn gets the same index again, as the original's does at 1e300.
//!
//! The original's `SerializedFileSnapshot` has the shape of its `FileSnapshot`; here they are one.
//!
//! No Debug: [`OriginalContent`], [`FileSnapshot`], [`SerializedTurnFileChanges`], [`ChangedFile`]
//! and [`SessionFileChangeTracker`] hold the content of a user's files. WHO PARSES A SAVED TURN DOES
//! NOT SHOW SERDE'S OWN ERROR: it can quote that content.
//!
//! Proven by lanes/t26/file_change_tracker_probe.out (node 26.15.0; 24.14.0, which the original
//! pins, is not measured).

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::Error as _};
use serde_json::{Map, Value};
use zc_shared::zcode_task_types_core::ZCodeTurnFileState;

/// What stood in a file before it was written.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum OriginalContent<T = String> {
    /// The saved snapshot does not say it. It is NOT known that the file did not exist.
    #[default]
    Absent,
    /// There was no file.
    NoFile,
    Text(T),
}

impl<T> OriginalContent<T> {
    fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

impl OriginalContent {
    pub fn as_deref(&self) -> OriginalContent<&str> {
        match self {
            Self::Absent => OriginalContent::Absent,
            Self::NoFile => OriginalContent::NoFile,
            Self::Text(text) => OriginalContent::Text(text),
        }
    }
}

impl Serialize for OriginalContent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Absent => Err(S::Error::custom(
                "an absent content is left out, not written",
            )),
            Self::NoFile => serializer.serialize_none(),
            Self::Text(text) => serializer.serialize_str(text),
        }
    }
}

impl<'de> Deserialize<'de> for OriginalContent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Option::<String>::deserialize(deserializer)?;
        Ok(text.map_or(Self::NoFile, Self::Text))
    }
}

/// What one turn did to one file, its first and its last write joined.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSnapshot {
    pub path: String,
    /// Before the first write of the turn.
    #[serde(default, skip_serializing_if = "OriginalContent::is_absent")]
    pub before_content: OriginalContent,
    /// After the last write of the turn.
    pub after_content: String,
    /// How often the file was written in the turn.
    pub write_count: u64,
    /// The saved members that this file does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The file changes of one turn as they are saved.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedTurnFileChanges {
    pub turn_index: i64,
    pub snapshots: Vec<FileSnapshot>,
    /// Applied where absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_state: Option<ZCodeTurnFileState>,
}

/// What a session did to one file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ChangedFile<'a> {
    pub original_content: OriginalContent<&'a str>,
    pub final_content: &'a str,
}

/// A write has no turn to stand in: the cursor was restored, and no turn has begun since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordWithoutTurnError;

impl fmt::Display for RecordWithoutTurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("A file change cannot be recorded before a turn has begun")
    }
}

impl std::error::Error for RecordWithoutTurnError {}

/// Values by path, in the order in which the paths first came, as in the original's `Map`.
struct ByPath<'a, V> {
    places: HashMap<&'a str, usize>,
    entries: Vec<(&'a str, V)>,
}

impl<'a, V> ByPath<'a, V> {
    fn new() -> Self {
        Self {
            places: HashMap::new(),
            entries: Vec::new(),
        }
    }

    fn get_mut(&mut self, path: &str) -> Option<&mut V> {
        let place = *self.places.get(path)?;
        self.entries.get_mut(place).map(|(_, value)| value)
    }

    /// A path that is there keeps its place.
    fn set(&mut self, path: &'a str, value: V) {
        if let Some(there) = self.get_mut(path) {
            *there = value;
            return;
        }
        self.places.insert(path, self.entries.len());
        self.entries.push((path, value));
    }
}

/// The file changes of one turn: one snapshot for each path.
struct TurnFileChanges {
    turn_index: i64,
    snapshots: Vec<FileSnapshot>,
    /// Whether the changes stand in the workspace now.
    file_state: ZCodeTurnFileState,
}

/// The file changes of a session.
pub struct SessionFileChangeTracker {
    turns: Vec<TurnFileChanges>,
    /// Below 0 before the first turn.
    current_turn_index: i64,
}

impl Default for SessionFileChangeTracker {
    fn default() -> Self {
        Self {
            turns: Vec::new(),
            current_turn_index: -1,
        }
    }
}

impl SessionFileChangeTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begins the next turn and answers its index.
    pub fn new_turn(&mut self) -> i64 {
        self.current_turn_index = self.current_turn_index.saturating_add(1);
        self.turns.push(TurnFileChanges {
            turn_index: self.current_turn_index,
            snapshots: Vec::new(),
            file_state: ZCodeTurnFileState::Applied,
        });
        self.current_turn_index
    }

    /// Notes one write into a file, after it was done, in the last turn; begins the first turn
    /// where none has begun. The caller reads `before_content` before it writes; `None` is a new
    /// file.
    pub fn record(
        &mut self,
        path: &str,
        before_content: Option<&str>,
        after_content: &str,
    ) -> Result<(), RecordWithoutTurnError> {
        if self.current_turn_index < 0 {
            self.new_turn();
        }
        let turn = self.turns.last_mut().ok_or(RecordWithoutTurnError)?;
        let same = |snapshot: &&mut FileSnapshot| snapshot.path == path;
        if let Some(snapshot) = turn.snapshots.iter_mut().find(same) {
            snapshot.after_content = after_content.to_string();
            snapshot.write_count = snapshot.write_count.saturating_add(1);
            return Ok(());
        }
        turn.snapshots.push(FileSnapshot {
            path: path.to_string(),
            before_content: before_content.map_or(OriginalContent::NoFile, |text| {
                OriginalContent::Text(text.to_string())
            }),
            after_content: after_content.to_string(),
            write_count: 1,
            extra: Map::new(),
        });
        Ok(())
    }

    fn turn(&self, turn_index: i64) -> Option<&TurnFileChanges> {
        self.turns.iter().find(|turn| turn.turn_index == turn_index)
    }

    /// The file changes of one turn; none where there is no such turn.
    pub fn get_changes_for_turn(&self, turn_index: i64) -> Vec<&FileSnapshot> {
        let turn = self.turn(turn_index);
        turn.map_or_else(Vec::new, |turn| turn.snapshots.iter().collect())
    }

    /// Applied where there is no such turn.
    pub fn get_file_state_for_turn(&self, turn_index: i64) -> ZCodeTurnFileState {
        self.turn(turn_index)
            .map_or(ZCodeTurnFileState::Applied, |turn| turn.file_state)
    }

    /// Does nothing where there is no such turn.
    pub fn set_file_state_for_turn(&mut self, turn_index: i64, file_state: ZCodeTurnFileState) {
        let same = |turn: &&mut TurnFileChanges| turn.turn_index == turn_index;
        if let Some(turn) = self.turns.iter_mut().find(same) {
            turn.file_state = file_state;
        }
    }

    /// All file changes after one turn, without its own, in the order of the turns.
    pub fn get_changes_after_turn(&self, turn_index: i64) -> Vec<&FileSnapshot> {
        self.turns
            .iter()
            .filter(|turn| turn.turn_index > turn_index)
            .flat_map(|turn| &turn.snapshots)
            .collect()
    }

    /// What each file that was written after a turn must hold again for a rewind to that turn: what
    /// it held after its last write up to that turn, else what stood in it before its first write
    /// behind it. Where that is [`OriginalContent::NoFile`], the file is to be deleted; where it is
    /// [`OriginalContent::Absent`], nobody knows.
    pub fn get_rewind_operations(&self, to_turn_index: i64) -> Vec<(&str, OriginalContent<&str>)> {
        let mut operations = ByPath::new();
        // From the newest turn back, so that the oldest "before" is the one that stays.
        for turn in self.turns.iter().rev() {
            if turn.turn_index <= to_turn_index {
                break;
            }
            for snapshot in &turn.snapshots {
                operations.set(&snapshot.path, snapshot.before_content.as_deref());
            }
        }
        for turn in &self.turns {
            if turn.turn_index > to_turn_index {
                break;
            }
            for snapshot in &turn.snapshots {
                if let Some(content) = operations.get_mut(&snapshot.path) {
                    *content = OriginalContent::Text(&snapshot.after_content);
                }
            }
        }
        operations.entries
    }

    /// Every file that the session has written, with its first "before" and its last "after".
    pub fn get_all_changed_files(&self) -> Vec<(&str, ChangedFile<'_>)> {
        let mut files: ByPath<'_, ChangedFile<'_>> = ByPath::new();
        for snapshot in self.turns.iter().flat_map(|turn| &turn.snapshots) {
            if let Some(file) = files.get_mut(&snapshot.path) {
                file.final_content = &snapshot.after_content;
                continue;
            }
            let file = ChangedFile {
                original_content: snapshot.before_content.as_deref(),
                final_content: &snapshot.after_content,
            };
            files.set(&snapshot.path, file);
        }
        files.entries
    }

    /// The index of the current turn; below 0 before the first.
    pub fn get_current_turn_index(&self) -> i64 {
        self.current_turn_index
    }

    /// Moves the cursor on for an old task that has messages but no file changes, for instance an
    /// imported one: else its next prompt would count from 0 again and stand in one turn with the
    /// imported history, and a fork or a retry would find the wrong bounds. Never moves it back.
    pub fn restore_current_turn_index(&mut self, turn_index: i64) {
        self.current_turn_index = self.current_turn_index.max(turn_index);
    }

    /// How many turns are held here.
    pub fn get_turn_count(&self) -> usize {
        self.turns.len()
    }

    /// A copy of all turns in the form that is saved.
    pub fn serialize(&self) -> Vec<SerializedTurnFileChanges> {
        let saved = |turn: &TurnFileChanges| SerializedTurnFileChanges {
            turn_index: turn.turn_index,
            snapshots: turn.snapshots.clone(),
            file_state: Some(turn.file_state),
        };
        self.turns.iter().map(saved).collect()
    }

    /// The tracker of saved turns; the cursor stands at the last of them. Of two snapshots of one
    /// path in a turn the later one counts, at the place of the first.
    pub fn deserialize(data: Vec<SerializedTurnFileChanges>) -> Self {
        let mut tracker = Self::new();
        for saved in data {
            let mut places: HashMap<String, usize> = HashMap::new();
            let mut snapshots: Vec<FileSnapshot> = Vec::new();
            for snapshot in saved.snapshots {
                if let Some(place) = places.get(&snapshot.path) {
                    snapshots[*place] = snapshot;
                } else {
                    places.insert(snapshot.path.clone(), snapshots.len());
                    snapshots.push(snapshot);
                }
            }
            tracker.current_turn_index = saved.turn_index;
            tracker.turns.push(TurnFileChanges {
                turn_index: saved.turn_index,
                snapshots,
                file_state: saved.file_state.unwrap_or(ZCodeTurnFileState::Applied),
            });
        }
        tracker
    }

    /// Drops every turn after this one; the cursor stands at the last that is left.
    pub fn truncate_after_turn(&mut self, turn_index: i64) {
        self.turns.retain(|turn| turn.turn_index <= turn_index);
        self.current_turn_index = self.turns.last().map_or(-1, |turn| turn.turn_index);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/file_change_tracker_probe.out");
    const UNDEFINED: &str = "@UNDEFINED@";

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn row(kind: &str, case: &str) -> Value {
        let found = rows(kind).into_iter().find(|row| row["case"] == case);
        found.expect("the case is recorded")
    }

    fn tracker(data: &Value) -> SessionFileChangeTracker {
        if data.is_null() {
            return SessionFileChangeTracker::new();
        }
        let Ok(data) = serde_json::from_value(data.clone()) else {
            panic!("a recorded turn is parsed");
        };
        SessionFileChangeTracker::deserialize(data)
    }

    fn content(content: OriginalContent<&str>) -> Value {
        match content {
            OriginalContent::Absent => json!(UNDEFINED),
            OriginalContent::NoFile => Value::Null,
            OriginalContent::Text(text) => json!(text),
        }
    }

    /// Runs one step and answers what the probe wrote down for it.
    fn run(tracker: &mut SessionFileChangeTracker, step: &Value) -> Result<Value, String> {
        let turn = step["turn"].as_i64().unwrap_or_default();
        let text = |name: &str| step[name].as_str();
        Ok(match text("op").unwrap_or_default() {
            "turn" => json!(tracker.new_turn()),
            "record" => {
                let (path, after) = (text("path"), text("after"));
                tracker
                    .record(
                        path.unwrap_or_default(),
                        text("before"),
                        after.unwrap_or_default(),
                    )
                    .map_err(|error| error.to_string())?;
                json!(UNDEFINED)
            }
            "changes" => json!(tracker.get_changes_for_turn(turn)),
            "after" => json!(tracker.get_changes_after_turn(turn)),
            "state" => json!(tracker.get_file_state_for_turn(turn)),
            "set" => {
                let state = serde_json::from_value(step["state"].clone()).expect("a state");
                tracker.set_file_state_for_turn(turn, state);
                json!(UNDEFINED)
            }
            "rewind" => tracker
                .get_rewind_operations(turn)
                .into_iter()
                .map(|(path, to)| json!([path, content(to)]))
                .collect(),
            "all" => tracker
                .get_all_changed_files()
                .into_iter()
                .map(|(path, file)| {
                    json!([path, {
                        "originalContent": content(file.original_content),
                        "finalContent": file.final_content,
                    }])
                })
                .collect(),
            "current" => json!(tracker.get_current_turn_index()),
            "restore" => {
                tracker.restore_current_turn_index(turn);
                json!(UNDEFINED)
            }
            "count" => json!(tracker.get_turn_count()),
            "serialize" => json!(tracker.serialize()),
            "truncate" => {
                tracker.truncate_after_turn(turn);
                json!(UNDEFINED)
            }
            _ => panic!("a step of a known kind"),
        })
    }

    #[test]
    fn the_scripts_answer_as_the_original() {
        let scripts = rows("script");
        assert_eq!(scripts.len(), 32);
        // The case and its first step that answers otherwise, never the answer.
        let mut wrong = Vec::new();
        for row in &scripts {
            let mut tracker = tracker(&row["data"]);
            let steps = row["steps"].as_array().expect("the steps");
            let differs =
                |step: &&Value| run(&mut tracker, step).ok().as_ref() != step.get("answer");
            if let Some(step) = steps.iter().find(differs) {
                wrong.push(format!("{}: {}", row["case"], step["op"]));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn a_write_behind_a_cursor_alone_is_an_error_and_changes_nothing() {
        let cases = [
            "a-write-behind-a-cursor-alone",
            "a-write-behind-a-cursor-over-empty-data",
        ];
        for case in cases {
            let row = row("difference", case);
            let threw = row["steps"][1]["threw"].as_str().unwrap_or_default();
            assert!(threw.starts_with("TypeError: "), "{case}: the row stands");
            let mut tracker = tracker(&row["data"]);
            for step in row["steps"].as_array().expect("the steps") {
                let expected = match step.get("answer") {
                    Some(answer) => Ok(answer.clone()),
                    None => Err(RecordWithoutTurnError.to_string()),
                };
                let name = &step["op"];
                assert!(run(&mut tracker, step) == expected, "{case}: {name}");
            }
        }
    }

    #[test]
    fn what_was_serialized_does_not_change_with_a_later_write() {
        let row = row("difference", "live-answers");
        assert_eq!(row["changedLater"], json!([2, 3, 4]), "the row stands");
        let mut tracker = tracker(&row["data"]);
        let steps = row["steps"].as_array().expect("the steps");
        for step in &steps[..5] {
            let answer = run(&mut tracker, step).ok();
            assert!(answer.as_ref() == step.get("answer"), "{}", step["op"]);
        }
        let saved = tracker.serialize();
        for step in &steps[5..] {
            let answer = run(&mut tracker, step).ok();
            assert!(
                answer.as_ref() == step.get("answer"),
                "{} later",
                step["op"]
            );
        }
        assert!(json!(saved) == steps[4]["answer"], "the copy stands");
    }

    #[test]
    fn a_number_that_is_not_whole_is_refused() {
        let row = row("difference", "saved-turn-not-whole");
        assert_eq!(row["data"][0]["turnIndex"], 1.5, "the row stands");
        let parsed =
            |data: Value| serde_json::from_value::<SerializedTurnFileChanges>(data).is_ok();
        let mut data = row["data"][0].clone();
        assert!(!parsed(data.clone()), "a turn index of one and a half");
        data["turnIndex"] = json!(1);
        assert!(parsed(data.clone()), "a whole turn index");
        data["snapshots"][0]["writeCount"] = json!(1.5);
        assert!(!parsed(data), "a count of one and a half");
    }

    #[test]
    fn the_cursor_ends_at_the_greatest_index() {
        assert_eq!(rows("unplayable").len(), 2);
        let mut tracker = SessionFileChangeTracker::new();
        tracker.restore_current_turn_index(i64::MAX);
        assert_eq!(tracker.new_turn(), i64::MAX);
        assert_eq!(tracker.new_turn(), i64::MAX);
        assert_eq!(tracker.get_turn_count(), 2);
    }
}

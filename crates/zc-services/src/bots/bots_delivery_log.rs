//! Port of `packages/services/src/bots/botsDeliveryLog.ts` (118 lines).
//!
//! The sequence of downstream deliveries of each binding and a limited window to replay from (see
//! .agents/specs/bots-astrbot-bridge.md of the original).
//!
//! The seq rises over the whole binding and the stream id is a label that groups: one cursor is
//! enough to fill in several turns after a reconnect. The bridge works as "web-remote-replayable":
//! inside the window the missing deltas are sent again, beyond it the caller sends a snapshot.
//!
//! [`BotsDeliveryRecord`], [`BotsDeliveryReplay`], [`BotsDeliveryInput`] and the log itself have no
//! Debug, because they hold the text of a conversation.
//!
//! Proven by the 17 rows (87 steps) of lanes/t26/delivery_log_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use zc_shared::bots::bridge::{
    BOTS_BRIDGE_PROTOCOL_VERSION, BotsBridgeDeliveryFrame, BotsBridgeDeliveryKind,
    BotsBridgeDeliveryPayload, BotsBridgeResumeCursor,
};

/// How many of the latest deliveries each binding keeps; a reconnect from further back needs a
/// snapshot.
pub const BOTS_DELIVERY_WINDOW: usize = 200;

/// One delivery that is kept.
#[derive(Clone, PartialEq)]
pub struct BotsDeliveryRecord {
    /// Its number within the binding.
    pub seq: u64,
    /// The frame as it was sent.
    pub frame: BotsBridgeDeliveryFrame,
    /// Whether the other side has confirmed it.
    pub acknowledged: bool,
}

/// What a client that reconnects is sent.
#[derive(Clone, PartialEq)]
pub struct BotsDeliveryReplay {
    /// The frames behind its cursor.
    pub frames: Vec<BotsBridgeDeliveryFrame>,
    /// Whether the cursor lies before the window, so that only a snapshot helps.
    pub needs_snapshot: bool,
}

/// A delivery to append.
#[derive(Clone, PartialEq)]
pub struct BotsDeliveryInput {
    /// The binding.
    pub binding_id: String,
    /// The stream.
    pub stream_id: String,
    /// The seq that the binding was given last (the service reads it from the binding).
    pub current_cursor: u64,
    /// What is delivered.
    pub payload: BotsBridgeDeliveryPayload,
}

/// The delivery that an id named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcknowledgedDelivery {
    /// The binding it belongs to.
    pub binding_id: String,
    /// Its number within the binding.
    pub seq: u64,
}

/// Where a log takes its ids and its time from, and how much it keeps.
pub struct BotsDeliveryLogOptions {
    /// Makes the id of a frame.
    pub id_factory: Box<dyn Fn() -> String + Send + Sync>,
    /// The time in milliseconds.
    pub clock: Box<dyn Fn() -> i64 + Send + Sync>,
    /// The window; [`BOTS_DELIVERY_WINDOW`] when there is none.
    pub window: Option<usize>,
}

/// The deliveries of every binding.
pub struct BotsDeliveryLog {
    /// In the order in which the bindings came.
    logs: Vec<(String, Vec<BotsDeliveryRecord>)>,
    options: BotsDeliveryLogOptions,
}

impl BotsDeliveryLog {
    /// An empty log.
    pub fn new(options: BotsDeliveryLogOptions) -> Self {
        BotsDeliveryLog {
            logs: Vec::new(),
            options,
        }
    }

    /// Appends a delivery and answers its frame.
    pub fn append(&mut self, input: BotsDeliveryInput) -> BotsBridgeDeliveryFrame {
        let window = self.options.window.unwrap_or(BOTS_DELIVERY_WINDOW);
        let seq = input.current_cursor.saturating_add(1);
        let frame = BotsBridgeDeliveryFrame {
            v: BOTS_BRIDGE_PROTOCOL_VERSION,
            id: (self.options.id_factory)(),
            kind: BotsBridgeDeliveryKind::Value,
            binding_id: input.binding_id.clone(),
            stream_id: input.stream_id,
            seq,
            created_at: (self.options.clock)(),
            payload: input.payload,
        };
        let known = self.logs.iter().position(|(id, _)| *id == input.binding_id);
        let at = known.unwrap_or_else(|| {
            self.logs.push((input.binding_id, Vec::new()));
            self.logs.len() - 1
        });
        let records = &mut self.logs[at].1;
        records.push(BotsDeliveryRecord {
            seq,
            frame: frame.clone(),
            acknowledged: false,
        });
        records.drain(..records.len().saturating_sub(window));
        frame
    }

    /// The frames behind a cursor; a cursor before the first kept delivery asks for a snapshot.
    pub fn replay(&self, binding_id: &str, cursor: u64) -> BotsDeliveryReplay {
        let records = self
            .logs
            .iter()
            .find(|(id, _)| id == binding_id)
            .map_or(&[][..], |(_, records)| records);
        let needs_snapshot = records
            .first()
            .is_some_and(|first| cursor.saturating_add(1) < first.seq);
        let frames = if needs_snapshot {
            Vec::new()
        } else {
            records
                .iter()
                .filter(|record| record.seq > cursor)
                .map(|record| record.frame.clone())
                .collect()
        };
        BotsDeliveryReplay {
            frames,
            needs_snapshot,
        }
    }

    /// The replay of each binding, in the order of the cursors. A later cursor of the same binding
    /// replaces the answer in its place.
    pub fn resolve_resume(
        &self,
        cursors: &[BotsBridgeResumeCursor],
    ) -> Vec<(String, BotsDeliveryReplay)> {
        let mut result: Vec<(String, BotsDeliveryReplay)> = Vec::new();
        for cursor in cursors {
            let replay = self.replay(&cursor.binding_id, cursor.seq);
            match result.iter_mut().find(|(id, _)| *id == cursor.binding_id) {
                Some((_, earlier)) => *earlier = replay,
                None => result.push((cursor.binding_id.clone(), replay)),
            }
        }
        result
    }

    /// Confirms the first kept delivery of that number, and no other.
    pub fn ack(&mut self, binding_id: &str, seq: u64) {
        let records = self.logs.iter_mut().find(|(id, _)| id == binding_id);
        let record =
            records.and_then(|(_, records)| records.iter_mut().find(|record| record.seq == seq));
        if let Some(record) = record {
            record.acknowledged = true;
        }
    }

    /// Confirms a delivery by the id of its frame and answers where it belongs.
    pub fn ack_by_id(&mut self, delivery_id: &str) -> Option<AcknowledgedDelivery> {
        self.logs.iter_mut().find_map(|(binding_id, records)| {
            let record = records.iter_mut().find(|it| it.frame.id == delivery_id)?;
            record.acknowledged = true;
            Some(AcknowledgedDelivery {
                binding_id: binding_id.clone(),
                seq: record.seq,
            })
        })
    }

    /// Forgets a binding.
    pub fn drop(&mut self, binding_id: &str) {
        self.logs.retain(|(id, _)| id != binding_id);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/delivery_log_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text")
    }

    fn number(value: &Value) -> u64 {
        value.as_u64().expect("a number")
    }

    fn replay_of(value: &Value) -> BotsDeliveryReplay {
        BotsDeliveryReplay {
            frames: serde_json::from_value(value["frames"].clone()).expect("frames"),
            needs_snapshot: value["needsSnapshot"].as_bool().expect("a flag"),
        }
    }

    fn log_of(window: Option<usize>, fixed_id: Option<String>) -> BotsDeliveryLog {
        let ids = AtomicI64::new(0);
        let now = AtomicI64::new(1_700_000_000_000);
        BotsDeliveryLog::new(BotsDeliveryLogOptions {
            id_factory: Box::new(move || match &fixed_id {
                Some(id) => id.clone(),
                None => format!("d{}", ids.fetch_add(1, Ordering::Relaxed) + 1),
            }),
            clock: Box::new(move || now.fetch_add(1, Ordering::Relaxed) + 1),
            window,
        })
    }

    /// Whether one step answers as the original's did. Nothing of the answer is printed.
    fn answers_alike(log: &mut BotsDeliveryLog, step: &Value) -> bool {
        let (input, answer) = (&step["input"], &step["answer"]);
        match text(&step["op"]) {
            "append" => {
                let frame = log.append(BotsDeliveryInput {
                    binding_id: text(&input["bindingId"]).to_string(),
                    stream_id: text(&input["streamId"]).to_string(),
                    current_cursor: number(&input["currentCursor"]),
                    payload: serde_json::from_value(input["payload"].clone()).expect("a payload"),
                });
                serde_json::to_value(frame).expect("a frame") == *answer
            }
            "replay" => log.replay(text(input), number(&step["seq"])) == replay_of(answer),
            "resume" => {
                let cursors: Vec<BotsBridgeResumeCursor> =
                    serde_json::from_value(input.clone()).expect("cursors");
                let expected: Vec<(String, BotsDeliveryReplay)> = answer
                    .as_array()
                    .expect("a list")
                    .iter()
                    .map(|entry| (text(&entry[0]).to_string(), replay_of(&entry[1])))
                    .collect();
                log.resolve_resume(&cursors) == expected
            }
            "ack" => {
                log.ack(text(input), number(&step["seq"]));
                answer.is_null()
            }
            "ackById" => {
                let found = log
                    .ack_by_id(text(input))
                    .map(|it| json!({ "bindingId": it.binding_id, "seq": it.seq }));
                found.unwrap_or(Value::Null) == *answer
            }
            "drop" => {
                log.drop(text(input));
                answer.is_null()
            }
            _ => false,
        }
    }

    #[test]
    fn every_step_answers_as_the_original_and_leaves_the_same_marks() {
        let mut steps = 0;
        for row in rows("steps") {
            let window = row["window"].as_u64().map(|it| it as usize);
            let mut log = log_of(window, row["fixedId"].as_str().map(str::to_string));
            for (at, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                steps += 1;
                let case = format!("{} step {at} ({})", row["name"], step["op"]);
                assert!(answers_alike(&mut log, step), "{case}: the answer");
                let marks: Vec<Value> = log
                    .logs
                    .iter()
                    .map(|(binding, records)| {
                        let mut entry = vec![json!(binding)];
                        entry.extend(records.iter().map(|it| json!([it.seq, it.acknowledged])));
                        Value::Array(entry)
                    })
                    .collect();
                assert_eq!(Value::Array(marks), step["marks"], "{case}: the marks");
            }
        }
        assert_eq!(steps, 87);
    }

    #[test]
    fn a_log_without_a_window_keeps_two_hundred() {
        assert_eq!(rows("constant")[0]["value"], json!(BOTS_DELIVERY_WINDOW));
        let row = &rows("default-window")[0];
        let mut log = log_of(None, None);
        for at in 0..number(&row["appended"]) {
            log.append(BotsDeliveryInput {
                binding_id: "a".to_string(),
                stream_id: "s".to_string(),
                current_cursor: at,
                payload: serde_json::from_value(json!({ "type": "text", "text": "x" }))
                    .expect("a payload"),
            });
        }
        for seen in row["seen"].as_array().expect("a list") {
            let replay = log.replay("a", number(&seen["cursor"]));
            assert_eq!(
                json!({
                    "cursor": seen["cursor"],
                    "needsSnapshot": replay.needs_snapshot,
                    "count": replay.frames.len(),
                    "first": replay.frames.first().map(|it| it.seq),
                }),
                *seen
            );
        }
    }
}

//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/input-history.ts`:
//! the `input_history` table (the newest 100 inputs, deduplicated against the previous one).
//!
//! `Date.now()` is the `clock` parameter; `crypto.randomUUID()` is `zc_libs::ids::uuid_v4`.
//! Stored attachments are read as JSON values and filtered the way the TypeScript filters them,
//! so an attachment of an unknown type is dropped instead of failing the decode.

use serde_json::Value;
use zc_contracts::interfaces::input_history_port::{
    InputHistoryAttachment, InputHistoryAttachmentType, InputHistoryEntry, InputHistoryEntryTime,
    InputHistoryKind, RecallPreviousInputHistoryInput, RecordInputHistoryInput,
};
use zc_contracts::interfaces::shared::ProjectId;
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::{decode_json, encode_json_of};
use super::super::rows::{InputHistoryRow, SqliteDb, sql_params};

const INPUT_HISTORY_LIMIT: i64 = 100;

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn kind_text(kind: InputHistoryKind) -> String {
    match serde_json::to_value(kind) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// Records one input; `None` when it is empty or repeats the previous one.
pub fn record_input_history(
    db: &SqliteDb,
    input: &RecordInputHistoryInput,
    clock: &dyn Clock,
) -> Result<Option<InputHistoryEntry>, StorageError> {
    let text = js_trim(&input.text).to_string();
    if text.is_empty() {
        return Ok(None);
    }
    let attachments = normalized_input_history_attachments(input.attachments.as_deref());

    let latest = recall_previous_input_history(
        db,
        &RecallPreviousInputHistoryInput {
            project_id: input.project_id.clone(),
            skip: None,
        },
    )?;
    if let Some(latest) = &latest
        && latest.text == text
        && stable_input_history_attachments(latest.attachments.as_deref())
            == stable_input_history_attachments(attachments.as_deref())
    {
        return Ok(None);
    }

    let id = create_storage_input_history_id(clock);
    let time_created = input
        .time
        .and_then(|time| time.created)
        .unwrap_or_else(|| clock.wall_ms());

    db.exec("begin immediate")?;
    let outcome = (|| -> Result<(), StorageError> {
        db.run(
            r#"
        insert into input_history (id, project_id, session_id, text, attachments, kind, time_created)
        values (?, ?, ?, ?, ?, ?, ?)
        "#,
            &sql_params![
                &id,
                &input.project_id,
                input.session_id.as_deref(),
                &text,
                encode_json_of(attachments.as_ref())?,
                kind_text(input.kind),
                time_created,
            ],
        )?;
        db.run(
            r#"
        delete from input_history
        where id not in (
          select id from input_history
          order by time_created desc, id desc
          limit ?
        )
        "#,
            &sql_params![INPUT_HISTORY_LIMIT],
        )?;
        db.exec("commit")?;
        Ok(())
    })();
    if let Err(error) = outcome {
        db.exec("rollback")?;
        return Err(error);
    }

    Ok(Some(InputHistoryEntry {
        id,
        project_id: input.project_id.clone(),
        session_id: input.session_id.clone(),
        text,
        attachments,
        kind: input.kind,
        time: InputHistoryEntryTime {
            created: time_created,
        },
    }))
}

/// The input recorded before the newest `skip` ones of the project.
pub fn recall_previous_input_history(
    db: &SqliteDb,
    input: &RecallPreviousInputHistoryInput,
) -> Result<Option<InputHistoryEntry>, StorageError> {
    let skip_count = input.skip.unwrap_or(0);
    let row = db.get(
        r#"
      select * from input_history
      where project_id = ?
      order by time_created desc, id desc
      limit 1 offset ?
      "#,
        &sql_params![&input.project_id, skip_count],
    )?;
    row.map(|row| decode_input_history_row(&InputHistoryRow::from_row(&row)?))
        .transpose()
}

fn decode_input_history_row(row: &InputHistoryRow) -> Result<InputHistoryEntry, StorageError> {
    let stored = decode_json::<Vec<Value>>(row.attachments.as_deref())?;
    let attachments = stored.and_then(|stored| {
        let typed: Vec<InputHistoryAttachment> =
            stored.iter().filter_map(attachment_from_value).collect();
        normalized_input_history_attachments(Some(&typed))
    });
    let project_id: ProjectId = row.project_id.clone();
    Ok(InputHistoryEntry {
        id: row.id.clone(),
        project_id,
        session_id: row.session_id.clone().filter(|id| !id.is_empty()),
        text: row.text.clone(),
        attachments,
        kind: serde_json::from_value(Value::from(row.kind.clone())).map_err(|error| {
            StorageError::Error {
                name: "TypeError".to_string(),
                message: format!("stored input history kind does not decode: {error}"),
            }
        })?,
        time: InputHistoryEntryTime {
            created: row.time_created,
        },
    })
}

/// An attachment of one of the four known types, with its string members (others are dropped).
fn attachment_from_value(value: &Value) -> Option<InputHistoryAttachment> {
    let type_ = match value.get("type").and_then(Value::as_str)? {
        "file" => InputHistoryAttachmentType::File,
        "image" => InputHistoryAttachmentType::Image,
        "pdf" => InputHistoryAttachmentType::Pdf,
        "url" => InputHistoryAttachmentType::Url,
        _ => return None,
    };
    Some(InputHistoryAttachment {
        type_,
        path: value
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string),
        content: value
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn normalized_input_history_attachments(
    attachments: Option<&[InputHistoryAttachment]>,
) -> Option<Vec<InputHistoryAttachment>> {
    let normalized: Vec<InputHistoryAttachment> = attachments
        .unwrap_or_default()
        .iter()
        .filter_map(|attachment| {
            let path = normalized_optional_string(attachment.path.as_deref());
            let content = normalized_attachment_content(attachment.content.as_deref());
            if path.is_none() && content.is_none() {
                return None;
            }
            Some(InputHistoryAttachment {
                type_: attachment.type_,
                path,
                content,
            })
        })
        .collect();

    (!normalized.is_empty()).then_some(normalized)
}

fn normalized_optional_string(value: Option<&str>) -> Option<String> {
    let normalized = js_trim(value?);
    (!normalized.is_empty()).then(|| normalized.to_string())
}

fn normalized_attachment_content(value: Option<&str>) -> Option<String> {
    let normalized = normalized_optional_string(value)?;
    (!normalized.starts_with("data:")).then_some(normalized)
}

fn stable_input_history_attachments(attachments: Option<&[InputHistoryAttachment]>) -> String {
    let normalized = normalized_input_history_attachments(attachments).unwrap_or_default();
    zc_json::stringify::stringify(&normalized).unwrap_or_default()
}

fn create_storage_input_history_id(clock: &dyn Clock) -> String {
    format!(
        "input_{}_{}",
        to_base36(clock.wall_ms()),
        zc_libs::ids::uuid_v4()
    )
}

/// `n.toString(36)` of an integer (also used by the goal ids of `session_target`).
pub(crate) fn to_base36(value: i64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let negative = value < 0;
    let mut rest = value.unsigned_abs();
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(rest % 36) as usize]);
        rest /= 36;
        if rest == 0 {
            break;
        }
    }
    if negative {
        out.push(b'-');
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base36_matches_number_to_string() {
        // `(1795591047087).toString(36)` in JavaScript.
        assert_eq!(to_base36(1_795_591_047_087), "mwvsjr1r");
        assert_eq!(to_base36(0), "0");
        assert_eq!(to_base36(35), "z");
    }

    #[test]
    fn attachments_are_normalized() {
        let attachments = vec![
            InputHistoryAttachment {
                type_: InputHistoryAttachmentType::Image,
                path: Some("  /a.png ".into()),
                content: Some("data:image/png;base64,xx".into()),
            },
            InputHistoryAttachment {
                type_: InputHistoryAttachmentType::Url,
                path: Some(" ".into()),
                content: None,
            },
        ];
        let normalized =
            normalized_input_history_attachments(Some(&attachments)).expect("one left");
        assert_eq!(normalized.len(), 1);
        assert_eq!(normalized[0].path.as_deref(), Some("/a.png"));
        assert_eq!(normalized[0].content, None);
        assert_eq!(stable_input_history_attachments(None), "[]");
        assert!(attachment_from_value(&serde_json::json!({"type":"audio","path":"/x"})).is_none());
    }
}

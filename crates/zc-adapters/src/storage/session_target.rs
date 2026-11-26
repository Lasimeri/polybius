//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-target.ts`: the SQLite helpers
//! of the session goal (`session_target`).
//!
//! `Date.now()` is the `clock` parameter, `randomUUID()` is `zc_libs::ids::uuid_v4`. A stored
//! status outside the goal vocabulary is a `TypeError` (the TypeScript casts it).

use serde_json::Value;
use zc_contracts::interfaces::session_store_port::{
    AccountTargetUsageInput, CreateTargetInput, FinishTargetRunInput, SetTargetInput, TargetRunRef,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tools::target::{GoalStatus, SessionGoal, SessionGoalTime};
use zc_json::Maybe;
use zc_rt::Clock;

use super::session_store::errors::StorageError;
use super::session_store::repositories::input_history::to_base36;
use super::session_store::rows::{Row, SqliteDb, sql_params};

/// A `session_target` row.
struct TargetRow {
    session_id: String,
    target_id: String,
    objective: String,
    summary_title: Option<String>,
    status: String,
    token_budget: Option<i64>,
    tokens_used: i64,
    time_used_seconds: i64,
    active_input_id: Option<String>,
    active_run_started_at: Option<i64>,
    active_run_last_seen_at: Option<i64>,
    time_created: i64,
    time_updated: i64,
}

impl TargetRow {
    fn from_row(row: &Row) -> Result<TargetRow, StorageError> {
        Ok(TargetRow {
            session_id: row.text("session_id")?,
            target_id: row.text("target_id")?,
            objective: row.text("objective")?,
            summary_title: row.opt_text("summary_title")?,
            status: row.text("status")?,
            token_budget: row.opt_int("token_budget")?,
            tokens_used: row.int("tokens_used")?,
            time_used_seconds: row.int("time_used_seconds")?,
            active_input_id: row.opt_text("active_input_id")?,
            active_run_started_at: row.opt_int("active_run_started_at")?,
            active_run_last_seen_at: row.opt_int("active_run_last_seen_at")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

fn status_text(status: GoalStatus) -> String {
    match serde_json::to_value(status) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// The goal of a session.
pub fn read_session_target(
    db: &SqliteDb,
    session_id: &SessionId,
) -> Result<Option<SessionGoal>, StorageError> {
    let row = db.get(
        "select * from session_target where session_id = ?",
        &sql_params![session_id],
    )?;
    row.map(|row| decode_target_row(&TargetRow::from_row(&row)?))
        .transpose()
}

/// Replaces the goal of a session with a new one.
pub fn set_session_target(
    db: &SqliteDb,
    input: &SetTargetInput,
    status: GoalStatus,
    clock: &dyn Clock,
) -> Result<SessionGoal, StorageError> {
    let now = clock.wall_ms();
    let target_id = create_storage_target_id(clock);
    db.run(
        r#"
    insert into session_target (
      session_id, target_id, objective, summary_title, status, token_budget, tokens_used, time_used_seconds, time_created, time_updated
    ) values (?, ?, ?, null, ?, ?, 0, 0, ?, ?)
    on conflict(session_id) do update set
      target_id = excluded.target_id,
      objective = excluded.objective,
      summary_title = excluded.summary_title,
      status = excluded.status,
      token_budget = excluded.token_budget,
      tokens_used = excluded.tokens_used,
      time_used_seconds = excluded.time_used_seconds,
      active_input_id = null,
      active_run_started_at = null,
      active_run_last_seen_at = null,
      time_created = excluded.time_created,
      time_updated = excluded.time_updated
    "#,
        &sql_params![
            &input.session_id,
            &target_id,
            &input.objective,
            status_text(status),
            input.token_budget.value(),
            now,
            now,
        ],
    )?;
    touch_session_for_target(db, &input.session_id, now)?;
    must_read_target(db, &input.session_id)
}

/// Copies a goal into a fork, keeping its id and creation time.
pub fn clone_session_target_for_fork(
    db: &SqliteDb,
    source: &SessionGoal,
    session_id: &SessionId,
    status: GoalStatus,
    clock: &dyn Clock,
) -> Result<SessionGoal, StorageError> {
    let now = clock.wall_ms();
    // A fork is a branch of session state, not a new goal: target_id and the original creation
    // time stay, so the copied goal-continuation / verifier metadata keeps lining up. The active
    // run fields belong to the parent's current run; a child must not inherit them, or it would
    // show a ghost run.
    db.run(
        r#"
    insert into session_target (
      session_id,
      target_id,
      objective,
      summary_title,
      status,
      token_budget,
      tokens_used,
      time_used_seconds,
      active_input_id,
      active_run_started_at,
      active_run_last_seen_at,
      time_created,
      time_updated
    ) values (?, ?, ?, ?, ?, ?, ?, ?, null, null, null, ?, ?)
    on conflict(session_id) do update set
      target_id = excluded.target_id,
      objective = excluded.objective,
      summary_title = excluded.summary_title,
      status = excluded.status,
      token_budget = excluded.token_budget,
      tokens_used = excluded.tokens_used,
      time_used_seconds = excluded.time_used_seconds,
      active_input_id = null,
      active_run_started_at = null,
      active_run_last_seen_at = null,
      time_created = excluded.time_created,
      time_updated = excluded.time_updated
    "#,
        &sql_params![
            session_id,
            &source.target_id,
            &source.objective,
            source.summary_title.as_deref(),
            status_text(status),
            source.token_budget,
            source.tokens_used,
            source.time_used_seconds,
            source.time.created,
            source.time.updated,
        ],
    )?;
    touch_session_for_target(db, session_id, now)?;
    must_read_target(db, session_id)
}

/// Creates a goal unless the session has one; `None` when one existed.
pub fn create_session_target(
    db: &SqliteDb,
    input: &CreateTargetInput,
    clock: &dyn Clock,
) -> Result<Option<SessionGoal>, StorageError> {
    let now = clock.wall_ms();
    let target_id = create_storage_target_id(clock);
    db.run(
        r#"
    insert or ignore into session_target (
      session_id, target_id, objective, summary_title, status, token_budget, tokens_used, time_used_seconds, time_created, time_updated
    ) values (?, ?, ?, null, 'active', ?, 0, 0, ?, ?)
    "#,
        &sql_params![
            &input.session_id,
            &target_id,
            &input.objective,
            input.token_budget.value(),
            now,
            now,
        ],
    )?;

    let target = read_session_target(db, &input.session_id)?;
    if target.as_ref().map(|target| &target.target_id) != Some(&target_id) {
        return Ok(None);
    }
    touch_session_for_target(db, &input.session_id, now)?;
    Ok(target)
}

/// Changes the goal's status; `None` without a goal.
pub fn update_session_target_status(
    db: &SqliteDb,
    session_id: &SessionId,
    status: GoalStatus,
    clock: &dyn Clock,
) -> Result<Option<SessionGoal>, StorageError> {
    let now = clock.wall_ms();
    let result = db.run(
        r#"
      update session_target
      set status = ?, time_updated = ?
      where session_id = ?
      "#,
        &sql_params![status_text(status), now, session_id],
    )?;
    if result.changes == 0 {
        return Ok(None);
    }
    touch_session_for_target(db, session_id, now)?;
    must_read_target(db, session_id).map(Some)
}

/// Marks a goal run as started.
pub fn start_session_target_run(
    db: &SqliteDb,
    run: &TargetRunRef,
    started_at_ms: i64,
) -> Result<Option<SessionGoal>, StorageError> {
    let started_at = started_at_ms.max(0);
    // Goal live timing must be stored at the agent's run boundaries, never inferred by the UI
    // from an assistant message timestamp: after a snapshot restore that timestamp may be an old
    // round, and the time would grow wrongly after switching back.
    let result = db.run(
        r#"
      update session_target
      set
        active_input_id = ?,
        active_run_started_at = ?,
        active_run_last_seen_at = ?,
        time_updated = max(time_updated, ?)
      where session_id = ?
        and target_id = ?
        and status = 'active'
      "#,
        &sql_params![
            &run.input_id,
            started_at,
            started_at,
            started_at,
            &run.session_id,
            &run.target_id
        ],
    )?;
    if result.changes == 0 {
        return read_session_target(db, &run.session_id);
    }
    touch_session_for_target(db, &run.session_id, started_at)?;
    must_read_target(db, &run.session_id).map(Some)
}

/// Records that a goal run is alive.
pub fn heartbeat_session_target_run(
    db: &SqliteDb,
    run: &TargetRunRef,
    seen_at_ms: i64,
) -> Result<Option<SessionGoal>, StorageError> {
    let seen_at = seen_at_ms.max(0);
    let result = db.run(
        r#"
      update session_target
      set
        active_run_last_seen_at = max(coalesce(active_run_last_seen_at, 0), ?),
        time_updated = max(time_updated, ?)
      where session_id = ?
        and target_id = ?
        and active_input_id = ?
        and active_run_started_at is not null
      "#,
        &sql_params![
            seen_at,
            seen_at,
            &run.session_id,
            &run.target_id,
            &run.input_id
        ],
    )?;
    if result.changes == 0 {
        return read_session_target(db, &run.session_id);
    }
    touch_session_for_target(db, &run.session_id, seen_at)?;
    must_read_target(db, &run.session_id).map(Some)
}

/// Settles a finished goal run: tokens, elapsed seconds, status.
pub fn finish_session_target_run(
    db: &SqliteDb,
    input: &FinishTargetRunInput,
) -> Result<Option<SessionGoal>, StorageError> {
    let run = &input.run;
    let current = read_session_target(db, &run.session_id)?;
    let Some(current) = current else {
        return Ok(None);
    };
    let started_at = current.active_run_started_at_ms.value();
    let (Some(active_run_started_at_ms), true, true) = (
        started_at,
        current.target_id == run.target_id,
        current.active_input_id.value_ref() == Some(&run.input_id),
    ) else {
        return Ok(Some(current));
    };

    let ended_at = input.ended_at_ms.max(0);
    let token_delta = input.tokens_used_delta.unwrap_or(0).max(0);
    let time_delta = elapsed_seconds_between(active_run_started_at_ms, ended_at);
    let status = input.status.map(status_text);
    let result = db.run(
        r#"
      update session_target
      set
        tokens_used = tokens_used + ?,
        time_used_seconds = time_used_seconds + ?,
        status = case
          when ? is not null then ?
          when status = 'active' and token_budget is not null and tokens_used + ? >= token_budget then 'budget_limited'
          else status
        end,
        active_input_id = null,
        active_run_started_at = null,
        active_run_last_seen_at = null,
        time_updated = max(time_updated, ?)
      where session_id = ?
        and target_id = ?
        and active_input_id = ?
        and active_run_started_at = ?
      "#,
        &sql_params![
            token_delta,
            time_delta,
            status.clone(),
            status,
            token_delta,
            ended_at,
            &run.session_id,
            &run.target_id,
            &run.input_id,
            active_run_started_at_ms,
        ],
    )?;
    if result.changes == 0 {
        return read_session_target(db, &run.session_id);
    }
    touch_session_for_target(db, &run.session_id, ended_at)?;
    must_read_target(db, &run.session_id).map(Some)
}

/// Settles a goal run that a crash interrupted, up to its last heartbeat.
pub fn recover_interrupted_session_target_run(
    db: &SqliteDb,
    session_id: &SessionId,
) -> Result<Option<SessionGoal>, StorageError> {
    let Some(current) = read_session_target(db, session_id)? else {
        return Ok(None);
    };
    let active_input_id = current
        .active_input_id
        .value_ref()
        .filter(|id| !id.is_empty())
        .cloned();
    let (Some(active_input_id), Some(started_at)) = (
        active_input_id,
        current.active_run_started_at_ms.value_ref().copied(),
    ) else {
        return Ok(Some(current));
    };

    // After a crash or exit, active_run_started_at only says the last run was not closed
    // normally. Recovery must not settle with Date.now(), or the time the app was offline would
    // count as goal run time.
    let ended_at = current
        .active_run_last_seen_at_ms
        .value_ref()
        .copied()
        .unwrap_or(started_at);
    let time_delta = elapsed_seconds_between(started_at, ended_at);
    let next_status = if current.status == GoalStatus::Active {
        GoalStatus::Paused
    } else {
        current.status
    };
    let result = db.run(
        r#"
      update session_target
      set
        time_used_seconds = time_used_seconds + ?,
        status = ?,
        active_input_id = null,
        active_run_started_at = null,
        active_run_last_seen_at = null,
        time_updated = max(time_updated, ?)
      where session_id = ?
        and target_id = ?
        and active_input_id = ?
        and active_run_started_at = ?
      "#,
        &sql_params![
            time_delta,
            status_text(next_status),
            ended_at,
            session_id,
            &current.target_id,
            &active_input_id,
            started_at,
        ],
    )?;
    if result.changes == 0 {
        return read_session_target(db, session_id);
    }
    touch_session_for_target(db, session_id, ended_at)?;
    must_read_target(db, session_id).map(Some)
}

/// Adds token and time usage to a goal.
pub fn account_session_target_usage(
    db: &SqliteDb,
    input: &AccountTargetUsageInput,
    clock: &dyn Clock,
) -> Result<Option<SessionGoal>, StorageError> {
    let now = clock.wall_ms();
    let token_delta = input.tokens_used_delta.unwrap_or(0).max(0);
    let time_delta = input.time_used_seconds_delta.unwrap_or(0).max(0);
    if token_delta == 0 && time_delta == 0 {
        return read_session_target(db, &input.session_id);
    }

    let result = db.run(
        r#"
      update session_target
      set
        tokens_used = tokens_used + ?,
        time_used_seconds = time_used_seconds + ?,
        status = case
          when status = 'active' and token_budget is not null and tokens_used + ? >= token_budget then 'budget_limited'
          else status
        end,
        time_updated = ?
      where session_id = ? and target_id = ?
      "#,
        &sql_params![token_delta, time_delta, token_delta, now, &input.session_id, &input.target_id],
    )?;
    if result.changes == 0 {
        return read_session_target(db, &input.session_id);
    }
    touch_session_for_target(db, &input.session_id, now)?;
    must_read_target(db, &input.session_id).map(Some)
}

/// Writes the goal's summary title, only for the same goal.
pub fn update_session_target_summary_title(
    db: &SqliteDb,
    session_id: &SessionId,
    target_id: &str,
    summary_title: &str,
    clock: &dyn Clock,
) -> Result<Option<SessionGoal>, StorageError> {
    let now = clock.wall_ms();
    // The goal summary comes from the asynchronous title sidecar; the user may replace or clear
    // the goal before the model answers. The write carries the target_id condition so an old
    // objective's summary never overwrites a new goal.
    let result = db.run(
        r#"
      update session_target
      set summary_title = ?, time_updated = ?
      where session_id = ? and target_id = ?
      "#,
        &sql_params![summary_title, now, session_id, target_id],
    )?;
    if result.changes == 0 {
        return read_session_target(db, session_id);
    }
    touch_session_for_target(db, session_id, now)?;
    must_read_target(db, session_id).map(Some)
}

/// Removes the goal; `true` when there was one.
pub fn clear_session_target(
    db: &SqliteDb,
    session_id: &SessionId,
    clock: &dyn Clock,
) -> Result<bool, StorageError> {
    let now = clock.wall_ms();
    let result = db.run(
        "delete from session_target where session_id = ?",
        &sql_params![session_id],
    )?;
    if result.changes == 0 {
        return Ok(false);
    }
    touch_session_for_target(db, session_id, now)?;
    Ok(true)
}

fn must_read_target(db: &SqliteDb, session_id: &SessionId) -> Result<SessionGoal, StorageError> {
    read_session_target(db, session_id)?.ok_or_else(|| {
        StorageError::error(format!(
            "Session target not found after write: {session_id}"
        ))
    })
}

fn touch_session_for_target(
    db: &SqliteDb,
    session_id: &SessionId,
    time_updated: i64,
) -> Result<(), StorageError> {
    db.run(
        "update session set time_updated = max(time_updated, ?) where id = ?",
        &sql_params![time_updated, session_id],
    )?;
    Ok(())
}

fn decode_target_row(row: &TargetRow) -> Result<SessionGoal, StorageError> {
    let status: GoalStatus =
        serde_json::from_value(Value::from(row.status.clone())).map_err(|error| {
            StorageError::Error {
                name: "TypeError".to_string(),
                message: format!("stored goal status does not decode: {error}"),
            }
        })?;
    Ok(SessionGoal {
        session_id: row.session_id.clone(),
        target_id: row.target_id.clone(),
        objective: row.objective.clone(),
        summary_title: row.summary_title.clone(),
        status,
        token_budget: row.token_budget,
        tokens_used: row.tokens_used,
        time_used_seconds: row.time_used_seconds,
        active_input_id: Maybe::from_nullable(row.active_input_id.clone()),
        active_run_started_at_ms: Maybe::from_nullable(row.active_run_started_at),
        active_run_last_seen_at_ms: Maybe::from_nullable(row.active_run_last_seen_at),
        time: SessionGoalTime {
            created: row.time_created,
            updated: row.time_updated,
        },
    })
}

fn create_storage_target_id(clock: &dyn Clock) -> String {
    format!(
        "target_{}_{}",
        to_base36(clock.wall_ms()),
        zc_libs::ids::uuid_v4()
    )
}

fn elapsed_seconds_between(started_at_ms: i64, ended_at_ms: i64) -> i64 {
    // `Math.max(0, Math.ceil((ended - started) / 1000))`; epoch milliseconds are exact in f64.
    (((ended_at_ms - started_at_ms) as f64 / 1000.0)
        .ceil()
        .max(0.0)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_seconds_round_up_and_never_go_negative() {
        assert_eq!(elapsed_seconds_between(1_000, 1_001), 1);
        assert_eq!(elapsed_seconds_between(1_000, 3_000), 2);
        assert_eq!(elapsed_seconds_between(3_000, 1_000), 0);
        assert_eq!(to_base36(1_795_591_047_087), "mwvsjr1r");
    }
}

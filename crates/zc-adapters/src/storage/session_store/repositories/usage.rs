//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/usage.ts`:
//! model, turn and tool usage accounting (`model_usage`, `turn_usage`, `tool_usage`) and its
//! queries.
//!
//! `Date.now()` is the `clock` parameter. Every count the TypeScript reads through `Number(..)`
//! is read as an integer column; averages are JavaScript numbers (`f64`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{
    AppUsageDayModelRow, AppUsageDayRow, AppUsageModelRow, AppUsageQueryInput, AppUsageQueryResult,
    AppUsageToolRow, AppUsageToolTotalsRow, AppUsageTotalsRow, AppUsageTurnTotalsRow,
    ModelUsageRecord, TaskUsageQueryInput, TaskUsageQueryResult, ToolUsageRecord, TurnUsageRecord,
};
use zc_rt::Clock;

use super::super::errors::StorageError;
use super::super::json::encode_json_of;
use super::super::rows::{Row, SqlValue, SqliteDb, sql_params};

const USAGE_RETENTION_DAYS: i64 = 30;
const USAGE_RETENTION_MS: i64 = USAGE_RETENTION_DAYS * 24 * 60 * 60 * 1000;

fn wire<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// Records one model request attempt and prunes old records.
pub fn record_model_usage(
    db: &SqliteDb,
    input: &ModelUsageRecord,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let computed_total_tokens = input.computed_total_tokens.unwrap_or_else(|| {
        input_side_tokens_from_normalized_usage(
            input.input_tokens,
            input.cache_creation_input_tokens,
            input.cache_read_input_tokens,
        ) + integer(input.output_tokens)
    });

    // The database keeps the historical column names of 0010; the domain uses the more precise
    // reasoningLevel.
    db.run(
        r#"
      insert into model_usage (
        id,
        logical_request_id,
        attempt_index,
        session_id,
        turn_id,
        trace_id,
        span_id,
        assistant_message_id,
        parent_user_message_id,
        query_source,
        provider_id,
        model_id,
        variant,
        agent,
        mode,
        task_type,
        status,
        started_at,
        first_token_at,
        completed_at,
        duration_ms,
        time_to_first_token_ms,
        finish_reason,
        tool_call_count,
        input_tokens,
        output_tokens,
        reasoning_tokens,
        cache_creation_input_tokens,
        cache_read_input_tokens,
        provider_total_tokens,
        computed_total_tokens,
        retry_count,
        retryable,
        cancelled_by_user,
        context_exceeded,
        error_type,
        error_code,
        error_message,
        raw_usage_json,
        provider_metadata_json
      )
      values (
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
      )
      on conflict(id) do update set
        logical_request_id = excluded.logical_request_id,
        attempt_index = excluded.attempt_index,
        session_id = excluded.session_id,
        turn_id = excluded.turn_id,
        trace_id = excluded.trace_id,
        span_id = excluded.span_id,
        assistant_message_id = excluded.assistant_message_id,
        parent_user_message_id = excluded.parent_user_message_id,
        query_source = excluded.query_source,
        provider_id = excluded.provider_id,
        model_id = excluded.model_id,
        variant = excluded.variant,
        agent = excluded.agent,
        mode = excluded.mode,
        task_type = excluded.task_type,
        status = excluded.status,
        started_at = excluded.started_at,
        first_token_at = excluded.first_token_at,
        completed_at = excluded.completed_at,
        duration_ms = excluded.duration_ms,
        time_to_first_token_ms = excluded.time_to_first_token_ms,
        finish_reason = excluded.finish_reason,
        tool_call_count = excluded.tool_call_count,
        input_tokens = excluded.input_tokens,
        output_tokens = excluded.output_tokens,
        reasoning_tokens = excluded.reasoning_tokens,
        cache_creation_input_tokens = excluded.cache_creation_input_tokens,
        cache_read_input_tokens = excluded.cache_read_input_tokens,
        provider_total_tokens = excluded.provider_total_tokens,
        computed_total_tokens = excluded.computed_total_tokens,
        retry_count = excluded.retry_count,
        retryable = excluded.retryable,
        cancelled_by_user = excluded.cancelled_by_user,
        context_exceeded = excluded.context_exceeded,
        error_type = excluded.error_type,
        error_code = excluded.error_code,
        error_message = excluded.error_message,
        raw_usage_json = excluded.raw_usage_json,
        provider_metadata_json = excluded.provider_metadata_json
      "#,
        &sql_params![
            &input.id,
            &input.logical_request_id,
            integer(input.attempt_index),
            &input.session_id,
            input.turn_id.as_deref(),
            input.trace_id.as_deref(),
            input.span_id.as_deref(),
            input.assistant_message_id.as_deref(),
            input.parent_user_message_id.as_deref(),
            &input.query_source,
            &input.provider_id,
            &input.model_id,
            input.reasoning_level.as_deref(),
            input.agent.as_deref(),
            input.mode.as_deref(),
            input.task_type.map(|task_type| task_type.as_str()),
            wire(&input.status),
            input.started_at,
            input.first_token_at,
            input.completed_at,
            input.duration_ms,
            input.time_to_first_token_ms,
            input.finish_reason.as_deref(),
            integer(input.tool_call_count),
            integer(input.input_tokens),
            integer(input.output_tokens),
            integer(input.reasoning_tokens),
            integer(input.cache_creation_input_tokens),
            integer(input.cache_read_input_tokens),
            input.provider_total_tokens,
            computed_total_tokens,
            integer(input.retry_count),
            boolean(input.retryable),
            boolean(input.cancelled_by_user),
            boolean(input.context_exceeded),
            input.error_type.as_deref(),
            input.error_code.as_deref(),
            input.error_message.as_deref(),
            encode_json_of(input.raw_usage.as_ref())?,
            encode_json_of(input.provider_metadata.as_ref())?,
        ],
    )?;
    prune_usage(db, None, clock)
}

/// Inserts or updates a turn and prunes old records.
pub fn upsert_turn_usage(
    db: &SqliteDb,
    input: &TurnUsageRecord,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    db.run(
        r#"
      insert into turn_usage (
        session_id,
        turn_id,
        trace_id,
        user_message_id,
        status,
        started_at,
        first_model_start_at,
        first_token_at,
        completed_at,
        duration_ms,
        time_to_first_token_ms,
        model_request_count,
        model_retry_count,
        tool_call_count,
        tool_error_count,
        input_tokens,
        output_tokens,
        reasoning_tokens,
        cache_creation_input_tokens,
        cache_read_input_tokens,
        computed_total_tokens,
        retryable,
        cancelled_by_user,
        context_exceeded,
        error_type,
        error_code
      )
      values (
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?
      )
      on conflict(session_id, turn_id) do update set
        trace_id = coalesce(excluded.trace_id, turn_usage.trace_id),
        user_message_id = coalesce(excluded.user_message_id, turn_usage.user_message_id),
        status = excluded.status,
        started_at = min(turn_usage.started_at, excluded.started_at),
        first_model_start_at = coalesce(turn_usage.first_model_start_at, excluded.first_model_start_at),
        first_token_at = coalesce(turn_usage.first_token_at, excluded.first_token_at),
        completed_at = coalesce(excluded.completed_at, turn_usage.completed_at),
        duration_ms = coalesce(excluded.duration_ms, turn_usage.duration_ms),
        time_to_first_token_ms = coalesce(excluded.time_to_first_token_ms, turn_usage.time_to_first_token_ms),
        model_request_count = excluded.model_request_count,
        model_retry_count = excluded.model_retry_count,
        tool_call_count = excluded.tool_call_count,
        tool_error_count = excluded.tool_error_count,
        input_tokens = excluded.input_tokens,
        output_tokens = excluded.output_tokens,
        reasoning_tokens = excluded.reasoning_tokens,
        cache_creation_input_tokens = excluded.cache_creation_input_tokens,
        cache_read_input_tokens = excluded.cache_read_input_tokens,
        computed_total_tokens = excluded.computed_total_tokens,
        retryable = excluded.retryable,
        cancelled_by_user = excluded.cancelled_by_user,
        context_exceeded = excluded.context_exceeded,
        error_type = coalesce(excluded.error_type, turn_usage.error_type),
        error_code = coalesce(excluded.error_code, turn_usage.error_code)
      "#,
        &sql_params![
            &input.session_id,
            &input.turn_id,
            input.trace_id.as_deref(),
            input.user_message_id.as_deref(),
            wire(&input.status),
            input.started_at,
            input.first_model_start_at,
            input.first_token_at,
            input.completed_at,
            input.duration_ms,
            input.time_to_first_token_ms,
            integer(input.model_request_count),
            integer(input.model_retry_count),
            integer(input.tool_call_count),
            integer(input.tool_error_count),
            integer(input.input_tokens),
            integer(input.output_tokens),
            integer(input.reasoning_tokens),
            integer(input.cache_creation_input_tokens),
            integer(input.cache_read_input_tokens),
            integer(input.computed_total_tokens),
            boolean(input.retryable),
            boolean(input.cancelled_by_user),
            boolean(input.context_exceeded),
            input.error_type.as_deref(),
            input.error_code.as_deref(),
        ],
    )?;
    prune_usage(db, None, clock)
}

/// Inserts or updates a tool call and prunes old records.
pub fn upsert_tool_usage(
    db: &SqliteDb,
    input: &ToolUsageRecord,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    db.run(
        r#"
      insert into tool_usage (
        id,
        session_id,
        turn_id,
        trace_id,
        tool_call_id,
        tool_name,
        side_effect_scope,
        read_only,
        destructive,
        approval_status,
        status,
        started_at,
        first_output_at,
        completed_at,
        duration_ms,
        time_to_first_output_ms,
        exit_code,
        output_bytes,
        stdout_bytes,
        stderr_bytes,
        truncated,
        retry_count,
        retryable,
        cancelled_by_user,
        error_type,
        error_code,
        error_message
      )
      values (
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?, ?, ?
      )
      on conflict(id) do update set
        session_id = excluded.session_id,
        turn_id = coalesce(excluded.turn_id, tool_usage.turn_id),
        trace_id = coalesce(excluded.trace_id, tool_usage.trace_id),
        tool_call_id = excluded.tool_call_id,
        tool_name = case
          when excluded.tool_name = 'unknown' then tool_usage.tool_name
          else excluded.tool_name
        end,
        side_effect_scope = coalesce(excluded.side_effect_scope, tool_usage.side_effect_scope),
        read_only = coalesce(excluded.read_only, tool_usage.read_only),
        destructive = coalesce(excluded.destructive, tool_usage.destructive),
        approval_status = coalesce(excluded.approval_status, tool_usage.approval_status),
        status = case
          when tool_usage.status in ('completed', 'error', 'cancelled') and excluded.status = 'running'
            then tool_usage.status
          else excluded.status
        end,
        started_at = min(tool_usage.started_at, excluded.started_at),
        first_output_at = coalesce(tool_usage.first_output_at, excluded.first_output_at),
        completed_at = coalesce(excluded.completed_at, tool_usage.completed_at),
        duration_ms = coalesce(excluded.duration_ms, tool_usage.duration_ms),
        time_to_first_output_ms = coalesce(excluded.time_to_first_output_ms, tool_usage.time_to_first_output_ms),
        exit_code = coalesce(excluded.exit_code, tool_usage.exit_code),
        output_bytes = max(tool_usage.output_bytes, excluded.output_bytes),
        stdout_bytes = max(tool_usage.stdout_bytes, excluded.stdout_bytes),
        stderr_bytes = max(tool_usage.stderr_bytes, excluded.stderr_bytes),
        truncated = max(tool_usage.truncated, excluded.truncated),
        retry_count = excluded.retry_count,
        retryable = excluded.retryable,
        cancelled_by_user = excluded.cancelled_by_user,
        error_type = coalesce(excluded.error_type, tool_usage.error_type),
        error_code = coalesce(excluded.error_code, tool_usage.error_code),
        error_message = coalesce(excluded.error_message, tool_usage.error_message)
      "#,
        &tool_usage_values(input),
    )?;
    prune_usage(db, None, clock)
}

/// Drops usage records that started before `before_time` (default: 30 days ago).
pub fn prune_usage(
    db: &SqliteDb,
    before_time: Option<i64>,
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let before_time = before_time.unwrap_or_else(|| clock.wall_ms() - USAGE_RETENTION_MS);
    db.immediate(|| {
        db.run(
            "delete from model_usage where started_at < ?",
            &sql_params![before_time],
        )?;
        db.run(
            "delete from turn_usage where started_at < ?",
            &sql_params![before_time],
        )?;
        db.run(
            "delete from tool_usage where started_at < ?",
            &sql_params![before_time],
        )?;
        Ok(())
    })
}

fn tool_usage_values(input: &ToolUsageRecord) -> Vec<SqlValue> {
    sql_params![
        &input.id,
        &input.session_id,
        input.turn_id.as_deref(),
        input.trace_id.as_deref(),
        &input.tool_call_id,
        &input.tool_name,
        input.side_effect_scope.as_deref(),
        nullable_boolean(input.read_only),
        nullable_boolean(input.destructive),
        input.approval_status.as_ref().map(wire),
        wire(&input.status),
        input.started_at,
        input.first_output_at,
        input.completed_at,
        input.duration_ms,
        input.time_to_first_output_ms,
        input.exit_code,
        integer(input.output_bytes),
        integer(input.stdout_bytes),
        integer(input.stderr_bytes),
        boolean(input.truncated),
        integer(input.retry_count),
        boolean(input.retryable),
        boolean(input.cancelled_by_user),
        input.error_type.as_deref(),
        input.error_code.as_deref(),
        input.error_message.as_deref(),
    ]
    .to_vec()
}

fn count(row: &Option<Row>, column: &str) -> Result<i64, StorageError> {
    match row {
        Some(row) => Ok(row.opt_int(column)?.unwrap_or(0)),
        None => Ok(0),
    }
}

fn average(row: &Option<Row>, column: &str) -> Result<Option<f64>, StorageError> {
    match row {
        Some(row) => row.opt_num(column),
        None => Ok(None),
    }
}

// Note: local days are bucketed with the fixed offset tzOffsetMs, dayIndex =
// floor((started_at + off) / DAY). Across a DST day boundary that is off by at most one hour,
// acceptable for usage statistics.

/// App-wide usage in `[since, until]`.
pub fn query_app_usage(
    db: &SqliteDb,
    input: &AppUsageQueryInput,
) -> Result<AppUsageQueryResult, StorageError> {
    let AppUsageQueryInput {
        since,
        until,
        tz_offset_ms,
    } = *input;
    const DAY_MS: i64 = 86_400_000;

    let totals = db.get(
        r#"select
         coalesce(sum(computed_total_tokens), 0) as totalTokens,
         coalesce(sum(input_tokens), 0) as inputTokens,
         coalesce(sum(output_tokens), 0) as outputTokens,
         coalesce(sum(reasoning_tokens), 0) as reasoningTokens,
         coalesce(sum(cache_creation_input_tokens), 0) as cacheCreationTokens,
         coalesce(sum(cache_read_input_tokens), 0) as cacheReadTokens,
         count(*) as modelRequestCount,
         coalesce(sum(case when status = 'error' then 1 else 0 end), 0) as modelErrorCount,
         avg(time_to_first_token_ms) as avgTimeToFirstTokenMs
       from model_usage
       where started_at >= ? and started_at <= ?"#,
        &sql_params![since, until],
    )?;

    let turn_totals = db.get(
        r#"select
         count(distinct session_id) as totalSessions,
         count(*) as totalTurns,
         avg(case when status = 'completed' then duration_ms else null end) as avgTurnDurationMs
       from turn_usage
       where started_at >= ? and started_at <= ?"#,
        &sql_params![since, until],
    )?;
    let longest_session = db.get(
        r#"select coalesce(max(sessionDurationMs), 0) as longestSessionMs
       from (
         select coalesce(sum(case when status = 'completed' then duration_ms else 0 end), 0)
           as sessionDurationMs
         from turn_usage
         where started_at >= ? and started_at <= ?
         group by session_id
       )"#,
        &sql_params![since, until],
    )?;

    let tool_totals = db.get(
        r#"select
         count(*) as toolCallCount,
         coalesce(sum(case when status = 'error' then 1 else 0 end), 0) as toolErrorCount
       from tool_usage
       where started_at >= ? and started_at <= ?"#,
        &sql_params![since, until],
    )?;

    let models = db.all(
        r#"select
         model_id as modelId,
         coalesce(sum(computed_total_tokens), 0) as totalTokens,
         coalesce(sum(input_tokens), 0) as inputTokens,
         coalesce(sum(output_tokens), 0) as outputTokens,
         count(*) as requestCount
       from model_usage
       where started_at >= ? and started_at <= ?
       group by model_id
       order by totalTokens desc"#,
        &sql_params![since, until],
    )?;

    let tools = db.all(
        r#"select
         tool_name as toolName,
         count(*) as callCount,
         coalesce(sum(case when status = 'error' then 1 else 0 end), 0) as errorCount,
         avg(duration_ms) as avgDurationMs
       from tool_usage
       where started_at >= ? and started_at <= ?
       group by tool_name
       order by callCount desc"#,
        &sql_params![since, until],
    )?;

    let days = db.all(
        r#"select
         cast((started_at + ?) / ? as integer) as dayIndex,
         coalesce(sum(computed_total_tokens), 0) as totalTokens
       from model_usage
       where started_at >= ? and started_at <= ?
       group by dayIndex"#,
        &sql_params![tz_offset_ms, DAY_MS, since, until],
    )?;

    let turn_days = db.all(
        r#"select cast((started_at + ?) / ? as integer) as dayIndex, count(*) as turnCount
       from turn_usage
       where started_at >= ? and started_at <= ?
       group by dayIndex"#,
        &sql_params![tz_offset_ms, DAY_MS, since, until],
    )?;

    let tool_days = db.all(
        r#"select cast((started_at + ?) / ? as integer) as dayIndex, count(*) as toolCallCount
       from tool_usage
       where started_at >= ? and started_at <= ?
       group by dayIndex"#,
        &sql_params![tz_offset_ms, DAY_MS, since, until],
    )?;

    // Merge the three per-day counts into one dayIndex (sorted by dayIndex at the end).
    let mut day_map: BTreeMap<i64, AppUsageDayRow> = BTreeMap::new();
    let empty_day = |day_index: i64| AppUsageDayRow {
        day_index,
        total_tokens: 0,
        turn_count: 0,
        tool_call_count: 0,
    };
    for row in &days {
        let day_index = row.int("dayIndex")?;
        day_map.insert(
            day_index,
            AppUsageDayRow {
                total_tokens: row.int("totalTokens")?,
                ..empty_day(day_index)
            },
        );
    }
    for row in &turn_days {
        let day_index = row.int("dayIndex")?;
        day_map
            .entry(day_index)
            .or_insert_with(|| empty_day(day_index))
            .turn_count = row.int("turnCount")?;
    }
    for row in &tool_days {
        let day_index = row.int("dayIndex")?;
        day_map
            .entry(day_index)
            .or_insert_with(|| empty_day(day_index))
            .tool_call_count = row.int("toolCallCount")?;
    }

    let day_models = db.all(
        r#"select
         cast((started_at + ?) / ? as integer) as dayIndex,
         model_id as modelId,
         coalesce(sum(computed_total_tokens), 0) as totalTokens
       from model_usage
       where started_at >= ? and started_at <= ?
       group by dayIndex, model_id"#,
        &sql_params![tz_offset_ms, DAY_MS, since, until],
    )?;

    Ok(AppUsageQueryResult {
        totals: AppUsageTotalsRow {
            total_tokens: count(&totals, "totalTokens")?,
            input_tokens: count(&totals, "inputTokens")?,
            output_tokens: count(&totals, "outputTokens")?,
            reasoning_tokens: count(&totals, "reasoningTokens")?,
            cache_creation_tokens: count(&totals, "cacheCreationTokens")?,
            cache_read_tokens: count(&totals, "cacheReadTokens")?,
            model_request_count: count(&totals, "modelRequestCount")?,
            model_error_count: count(&totals, "modelErrorCount")?,
            avg_time_to_first_token_ms: average(&totals, "avgTimeToFirstTokenMs")?,
        },
        turn_totals: AppUsageTurnTotalsRow {
            total_sessions: count(&turn_totals, "totalSessions")?,
            total_turns: count(&turn_totals, "totalTurns")?,
            avg_turn_duration_ms: average(&turn_totals, "avgTurnDurationMs")?,
            longest_session_ms: count(&longest_session, "longestSessionMs")?,
        },
        tool_totals: AppUsageToolTotalsRow {
            tool_call_count: count(&tool_totals, "toolCallCount")?,
            tool_error_count: count(&tool_totals, "toolErrorCount")?,
        },
        models: models
            .iter()
            .map(|row| {
                Ok(AppUsageModelRow {
                    model_id: row.opt_text("modelId")?,
                    total_tokens: row.int("totalTokens")?,
                    input_tokens: row.int("inputTokens")?,
                    output_tokens: row.int("outputTokens")?,
                    request_count: row.int("requestCount")?,
                })
            })
            .collect::<Result<_, StorageError>>()?,
        tools: tools
            .iter()
            .map(|row| {
                Ok(AppUsageToolRow {
                    tool_name: row.text("toolName")?,
                    call_count: row.int("callCount")?,
                    error_count: row.int("errorCount")?,
                    avg_duration_ms: row.opt_num("avgDurationMs")?,
                })
            })
            .collect::<Result<_, StorageError>>()?,
        days: day_map.into_values().collect(),
        day_models: day_models
            .iter()
            .map(|row| {
                Ok(AppUsageDayModelRow {
                    day_index: row.int("dayIndex")?,
                    model_id: row.opt_text("modelId")?,
                    total_tokens: row.int("totalTokens")?,
                })
            })
            .collect::<Result<_, StorageError>>()?,
    })
}

/// The stored token columns of one model request.
struct StoredUsage {
    cache_creation_tokens: i64,
    cache_read_tokens: i64,
    computed_total_tokens: i64,
    input_tokens: i64,
    output_tokens: i64,
    provider_total_tokens: Option<i64>,
}

/// One task's usage, counting the context input of main turns, subagents and workflow children
/// incrementally per source.
pub fn query_task_usage(
    db: &SqliteDb,
    input: &TaskUsageQueryInput,
) -> Result<TaskUsageQueryResult, StorageError> {
    let rows = db.all(
        r#"select
         id,
         query_source as querySource,
         status,
         input_tokens as inputTokens,
         output_tokens as outputTokens,
         reasoning_tokens as reasoningTokens,
         cache_creation_input_tokens as cacheCreationTokens,
         cache_read_input_tokens as cacheReadTokens,
         computed_total_tokens as computedTotalTokens,
         provider_total_tokens as providerTotalTokens
       from model_usage
       where session_id = ?
       order by started_at asc, id asc"#,
        &sql_params![&input.session_id],
    )?;

    let mut total_tokens = 0_i64;
    let mut input_tokens = 0_i64;
    let mut output_tokens = 0_i64;
    let mut reasoning_tokens = 0_i64;
    let mut cache_creation_tokens = 0_i64;
    let mut cache_read_tokens = 0_i64;
    let mut model_error_count = 0_i64;
    let mut input_baseline_by_source: Map<String, Value> = Map::new();

    for row in &rows {
        let stored = StoredUsage {
            cache_creation_tokens: row.opt_int("cacheCreationTokens")?.unwrap_or(0),
            cache_read_tokens: row.opt_int("cacheReadTokens")?.unwrap_or(0),
            computed_total_tokens: row.opt_int("computedTotalTokens")?.unwrap_or(0),
            input_tokens: row.opt_int("inputTokens")?.unwrap_or(0),
            output_tokens: row.opt_int("outputTokens")?.unwrap_or(0),
            provider_total_tokens: row.opt_int("providerTotalTokens")?,
        };
        let raw_total_tokens = stored
            .provider_total_tokens
            .unwrap_or(stored.computed_total_tokens);
        let input_side_tokens = input_side_tokens_from_stored_usage(&stored);
        let query_source = row.text("querySource")?;
        let source = task_usage_input_baseline_source(&query_source);
        let incremental_input_tokens = match source {
            None => input_side_tokens,
            Some(source) => {
                let baseline = input_baseline_by_source
                    .get(source)
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                (input_side_tokens - baseline).max(0)
            }
        };
        if let Some(source) = source {
            // Compaction makes later context input smaller; the accumulated consumption must not
            // give history back, but the baseline must drop to the compacted value so later
            // rounds keep counting incrementally.
            input_baseline_by_source.insert(source.to_string(), Value::from(input_side_tokens));
        }

        let non_input_tokens = (raw_total_tokens - input_side_tokens).max(0);
        total_tokens += incremental_input_tokens + non_input_tokens;
        input_tokens += incremental_input_tokens;
        output_tokens += stored.output_tokens;
        reasoning_tokens += row.opt_int("reasoningTokens")?.unwrap_or(0);
        if source.is_none() {
            cache_creation_tokens += stored.cache_creation_tokens;
            cache_read_tokens += stored.cache_read_tokens;
        }
        if row.opt_text("status")?.as_deref() == Some("error") {
            model_error_count += 1;
        }
    }

    Ok(TaskUsageQueryResult {
        session_id: input.session_id.clone(),
        total_tokens,
        input_tokens,
        output_tokens,
        reasoning_tokens,
        cache_creation_tokens,
        cache_read_tokens,
        model_request_count: i64::try_from(rows.len()).unwrap_or(i64::MAX),
        model_error_count,
        input_baseline_by_source,
    })
}

fn input_side_tokens_from_normalized_usage(
    input_tokens: Option<i64>,
    cache_creation_tokens: Option<i64>,
    cache_read_tokens: Option<i64>,
) -> i64 {
    let input = integer(input_tokens);
    if input > 0 {
        return input;
    }
    integer(cache_creation_tokens) + integer(cache_read_tokens)
}

fn input_side_tokens_from_stored_usage(row: &StoredUsage) -> i64 {
    let input = integer(Some(row.input_tokens));
    let cache = integer(Some(row.cache_creation_tokens)) + integer(Some(row.cache_read_tokens));
    if input <= 0 {
        return cache;
    }
    if cache <= 0 {
        return input;
    }

    let output = integer(Some(row.output_tokens));
    let total = integer(Some(
        row.provider_total_tokens
            .unwrap_or(row.computed_total_tokens),
    ));
    if total > 0 {
        let total_input_distance = (total - (input + output)).abs();
        let no_cache_input_distance = (total - (input + cache + output)).abs();
        if no_cache_input_distance < total_input_distance {
            return input + cache;
        }
    }

    // The inputTokens AI SDK v6 writes are already the total input; the cache columns of the
    // history table are only a breakdown. Task usage and the compaction baseline must not add
    // cache reads/writes on top of inputTokens again.
    input
}

fn task_usage_input_baseline_source(query_source: &str) -> Option<&'static str> {
    match query_source {
        "main_turn" => Some("main_turn"),
        "subagent" => Some("subagent"),
        "workflow_child" => Some("workflow_child"),
        _ => None,
    }
}

/// `Math.max(0, Math.trunc(value))`, 0 for an absent value.
fn integer(value: Option<i64>) -> i64 {
    value.unwrap_or(0).max(0)
}

fn boolean(value: Option<bool>) -> i64 {
    i64::from(value == Some(true))
}

fn nullable_boolean(value: Option<bool>) -> Option<i64> {
    value.map(|value| boolean(Some(value)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_input_side_tokens_pick_the_closer_total() {
        let row = |input, cache_read, output, total| StoredUsage {
            cache_creation_tokens: 0,
            cache_read_tokens: cache_read,
            computed_total_tokens: total,
            input_tokens: input,
            output_tokens: output,
            provider_total_tokens: None,
        };
        // inputTokens already include the cache: total = input + output.
        assert_eq!(
            input_side_tokens_from_stored_usage(&row(100, 80, 10, 110)),
            100
        );
        // inputTokens exclude the cache: total = input + cache + output.
        assert_eq!(
            input_side_tokens_from_stored_usage(&row(20, 80, 10, 110)),
            100
        );
        assert_eq!(input_side_tokens_from_stored_usage(&row(0, 80, 10, 90)), 80);
        assert_eq!(
            input_side_tokens_from_normalized_usage(None, Some(3), Some(4)),
            7
        );
        assert_eq!(integer(Some(-5)), 0);
        assert_eq!(nullable_boolean(None), None);
        assert_eq!(boolean(Some(true)), 1);
    }
}

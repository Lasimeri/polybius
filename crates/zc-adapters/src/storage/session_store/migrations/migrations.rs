//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/migrations.ts`: the
//! ordered migrations of the session database.
//!
//! Every SQL text is byte-identical to the TypeScript template literal (no interpolation, no
//! escape sequences occur in them): the runner checksums the trimmed text, and the schema in
//! `sqlite_master` keeps each statement as written. `SQLITE_MIGRATIONS` is a lazily built list
//! because two entries compute their SQL (0020, 0022) and one carries a data closure (0023).

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use zc_shared::errors::SharedError;
pub use zc_shared::sqlite_migrations::contract::SqliteMigration;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};
use zc_shared::sqlite_migrations::legacy::SESSION_DATABASE_IDENTITY_MIGRATION;

use super::n0020_provider_model_selection::PROVIDER_MODEL_SELECTION_MIGRATION_SQL;
use super::n0021_official_glm_selection::OFFICIAL_GLM_SELECTION_MIGRATION_SQL;
use super::n0022_backfilled_session_reasoning::BACKFILLED_SESSION_REASONING_MIGRATION_SQL;

fn migration(id: &str, app_version: &str, touched_tables: &[&str], sql: &str) -> SqliteMigration {
    SqliteMigration {
        id: id.to_string(),
        previous_ids: None,
        app_version: app_version.to_string(),
        sql: sql.to_string(),
        touched_tables: touched_tables
            .iter()
            .map(|table| (*table).to_string())
            .collect(),
        apply: None,
    }
}

/// `apply` of 0023: adds the two columns that are missing (a database that ran the same change
/// under its earlier id 0020 already has them).
fn apply_session_soft_delete_outcome(db: &dyn SqliteConnection) -> Result<(), SharedError> {
    let columns: HashSet<String> = db
        .all("pragma table_info(session)", &[])?
        .iter()
        .filter_map(|row| {
            row_value(row, "name")
                .and_then(SqlValue::as_text)
                .map(str::to_string)
        })
        .collect();
    if !columns.contains("time_deleted") {
        db.exec("alter table session add column time_deleted integer")?;
    }
    if !columns.contains("last_outcome") {
        db.exec("alter table session add column last_outcome text")?;
    }
    Ok(())
}

/// The migrations of the session database, in order.
pub static SQLITE_MIGRATIONS: LazyLock<Vec<SqliteMigration>> = LazyLock::new(|| {
    vec![
        migration(
            "0001_base_session_store",
            "0.2.0",
            &[
                "input_history",
                "message",
                "part",
                "permission",
                "session",
                "session_entry",
                "todo",
            ],
            r#"
      create table if not exists session (
        id text primary key,
        project_id text not null,
        workspace_id text,
        parent_id text,
        slug text not null,
        directory text not null,
        path text,
        title text not null,
        version text not null,
        share_url text,
        summary_additions integer,
        summary_deletions integer,
        summary_files integer,
        summary_diffs text,
        revert text,
        permission text,
        time_created integer not null,
        time_updated integer not null,
        time_compacting integer,
        time_archived integer
      );

      create index if not exists session_project_idx on session(project_id);
      create index if not exists session_workspace_idx on session(workspace_id);
      create index if not exists session_parent_idx on session(parent_id);

      create table if not exists message (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        time_created integer not null,
        time_updated integer not null,
        data text not null
      );

      create index if not exists message_session_time_created_id_idx
        on message(session_id, time_created, id);

      create table if not exists part (
        id text primary key,
        message_id text not null references message(id) on delete cascade,
        session_id text not null,
        time_created integer not null,
        time_updated integer not null,
        data text not null
      );

      create index if not exists part_message_id_id_idx on part(message_id, id);
      create index if not exists part_session_idx on part(session_id);

      create table if not exists todo (
        session_id text not null references session(id) on delete cascade,
        content text not null,
        status text not null,
        priority text not null,
        position integer not null,
        time_created integer not null,
        time_updated integer not null,
        primary key(session_id, position)
      );

      create index if not exists todo_session_idx on todo(session_id);

      create table if not exists session_entry (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        type text not null,
        time_created integer not null,
        time_updated integer not null,
        data text not null
      );

      create index if not exists session_entry_session_idx on session_entry(session_id);
      create index if not exists session_entry_session_type_idx on session_entry(session_id, type);
      create index if not exists session_entry_time_created_idx on session_entry(time_created);

      create table if not exists permission (
        project_id text primary key,
        time_created integer not null,
        time_updated integer not null,
        data text not null
      );

      create table if not exists input_history (
        id text primary key,
        project_id text not null,
        session_id text,
        text text not null,
        kind text not null,
        time_created integer not null
      );

      create index if not exists input_history_project_time_idx
        on input_history(project_id, time_created desc, id desc);
      create index if not exists input_history_time_idx
        on input_history(time_created desc, id desc);
    "#,
        ),
        migration(
            "0002_local_setting",
            "0.2.0",
            &["local_setting"],
            r#"
      create table if not exists local_setting (
        scope text not null,
        scope_id text not null,
        namespace text not null,
        key text not null,
        value text not null,
        schema_version integer not null,
        time_created integer not null,
        time_updated integer not null,
        primary key(scope, scope_id, namespace, key)
      );

      create index if not exists local_setting_scope_idx
        on local_setting(scope, scope_id);

      create index if not exists local_setting_namespace_key_idx
        on local_setting(namespace, key);
    "#,
        ),
        migration(
            "0003_backfill_permission_local_setting",
            "0.2.0",
            &["local_setting"],
            r#"
      insert or ignore into local_setting (
        scope,
        scope_id,
        namespace,
        key,
        value,
        schema_version,
        time_created,
        time_updated
      )
      select
        'project',
        project_id,
        'permission',
        'ruleset',
        data,
        1,
        time_created,
        time_updated
      from permission
      where data is not null;
    "#,
        ),
        migration(
            "0004_session_target",
            "0.7.0",
            &["session_target"],
            r#"
      create table if not exists session_target (
        session_id text primary key references session(id) on delete cascade,
        target_id text not null,
        objective text not null,
        status text not null check(status in ('active', 'paused', 'complete')),
        time_created integer not null,
        time_updated integer not null
      );
    "#,
        ),
        migration(
            "0005_session_target_accounting",
            "0.7.0",
            &["session_target", "session_target_next"],
            r#"
      create table if not exists session_target_next (
        session_id text primary key references session(id) on delete cascade,
        target_id text not null,
        objective text not null,
        status text not null check(status in ('active', 'paused', 'budget_limited', 'complete')),
        token_budget integer,
        tokens_used integer not null default 0,
        time_used_seconds integer not null default 0,
        time_created integer not null,
        time_updated integer not null
      );

      insert into session_target_next (
        session_id,
        target_id,
        objective,
        status,
        token_budget,
        tokens_used,
        time_used_seconds,
        time_created,
        time_updated
      )
      select
        session_id,
        target_id,
        objective,
        status,
        null,
        0,
        0,
        time_created,
        time_updated
      from session_target;

      drop table session_target;
      alter table session_target_next rename to session_target;
    "#,
        ),
        migration(
            "0006_input_history_attachments",
            "0.11.0",
            &["input_history"],
            r#"
      alter table input_history add column attachments text;
    "#,
        ),
        migration(
            "0007_workflow_script_runtime",
            "0.13.0",
            &[
                "session",
                "session_task_link",
                "workflow_activity",
                "workflow_definition",
                "workflow_event",
                "workflow_run",
            ],
            r#"
      alter table session add column task_type text not null default 'interactive';

      create index if not exists session_task_type_idx on session(task_type);

      create table if not exists workflow_definition (
        id text primary key,
        name text not null,
        source text not null check(source in ('builtin', 'user')),
        trusted integer not null default 0 check(trusted in (0, 1)),
        enabled integer not null default 1 check(enabled in (0, 1)),
        script_path text,
        script_hash text not null,
        meta_json text not null,
        time_created integer not null,
        time_updated integer not null
      );

      create index if not exists workflow_definition_source_idx
        on workflow_definition(source, enabled);

      create table if not exists workflow_run (
        id text primary key,
        definition_id text,
        name text not null,
        kind text not null default 'script',
        parent_session_id text references session(id) on delete set null,
        cwd text not null,
        script_path text,
        script_hash text not null,
        args_json text,
        args_hash text,
        status text not null check(status in (
          'pending',
          'running',
          'paused',
          'completed',
          'failed',
          'cancelled'
        )),
        current_phase text,
        budget_total integer,
        budget_spent integer not null default 0,
        stats_json text,
        failure_json text,
        time_created integer not null,
        time_started integer,
        time_updated integer not null,
        time_completed integer
      );

      create index if not exists workflow_run_parent_session_idx
        on workflow_run(parent_session_id);
      create index if not exists workflow_run_cwd_status_idx
        on workflow_run(cwd, status, time_updated desc);
      create index if not exists workflow_run_definition_idx
        on workflow_run(definition_id);

      create table if not exists workflow_activity (
        id text primary key,
        run_id text not null references workflow_run(id) on delete cascade,
        parent_activity_id text,
        call_index integer not null,
        call_path text not null,
        attempt integer not null default 1,
        type text not null,
        phase text,
        label text,
        input_hash text not null,
        prompt text,
        opts_json text,
        status text not null check(status in (
          'queued',
          'running',
          'completed',
          'failed',
          'skipped',
          'cancelled',
          'cached',
          'lost'
        )),
        child_session_id text references session(id) on delete set null,
        result_json text,
        error_json text,
        time_created integer not null,
        time_started integer,
        time_updated integer not null,
        time_completed integer,
        unique(run_id, call_path, attempt)
      );

      create index if not exists workflow_activity_run_status_idx
        on workflow_activity(run_id, status, call_index);
      create index if not exists workflow_activity_child_session_idx
        on workflow_activity(child_session_id);

      create table if not exists workflow_event (
        id text primary key,
        run_id text not null references workflow_run(id) on delete cascade,
        sequence integer not null,
        type text not null,
        phase text,
        activity_id text references workflow_activity(id) on delete set null,
        payload_json text,
        time_created integer not null,
        unique(run_id, sequence)
      );

      create index if not exists workflow_event_run_sequence_idx
        on workflow_event(run_id, sequence);

      create table if not exists session_task_link (
        id text primary key,
        root_workflow_run_id text references workflow_run(id) on delete cascade,
        parent_link_id text references session_task_link(id) on delete cascade,
        activity_id text references workflow_activity(id) on delete set null,
        parent_session_id text references session(id) on delete set null,
        child_session_id text not null references session(id) on delete cascade,
        role text not null,
        depth integer not null default 0,
        path text not null,
        phase text,
        label text,
        agent_type text,
        model text,
        status text not null,
        time_created integer not null,
        time_updated integer not null,
        unique(child_session_id)
      );

      create index if not exists session_task_link_root_workflow_idx
        on session_task_link(root_workflow_run_id, depth, path);
      create index if not exists session_task_link_parent_idx
        on session_task_link(parent_link_id);
      create index if not exists session_task_link_activity_idx
        on session_task_link(activity_id);
    "#,
        ),
        migration(
            "0008_workflow_definition_scope",
            "0.13.0",
            &["workflow_definition"],
            r#"
      alter table workflow_definition
        add column scope text not null default 'explicit'
        check(scope in ('builtin', 'explicit', 'project', 'user'));
    "#,
        ),
        migration(
            "0009_session_title_metadata",
            "0.14.0",
            &["session"],
            r#"
      alter table session
        add column title_source text not null default 'first_input'
        check(title_source in ('default', 'first_input', 'generated', 'custom'));

      alter table session
        add column title_message_id text;

      alter table session
        add column time_title_updated integer;
    "#,
        ),
        migration(
            "0010_usage_observability",
            "0.15.0",
            &["model_usage", "tool_usage", "turn_usage"],
            r#"
      create table if not exists model_usage (
        id text primary key,
        logical_request_id text not null,
        attempt_index integer not null default 0,
        session_id text not null references session(id) on delete cascade,
        turn_id text,
        trace_id text,
        span_id text,
        assistant_message_id text,
        parent_user_message_id text,
        query_source text not null,
        provider_id text not null,
        model_id text not null,
        variant text,
        agent text,
        mode text,
        task_type text,
        status text not null check(status in ('running', 'completed', 'error', 'cancelled')),
        started_at integer not null,
        first_token_at integer,
        completed_at integer,
        duration_ms integer,
        time_to_first_token_ms integer,
        finish_reason text,
        tool_call_count integer not null default 0,
        input_tokens integer not null default 0,
        output_tokens integer not null default 0,
        reasoning_tokens integer not null default 0,
        cache_creation_input_tokens integer not null default 0,
        cache_read_input_tokens integer not null default 0,
        provider_total_tokens integer,
        computed_total_tokens integer not null default 0,
        retry_count integer not null default 0,
        retryable integer not null default 0 check(retryable in (0, 1)),
        cancelled_by_user integer not null default 0 check(cancelled_by_user in (0, 1)),
        context_exceeded integer not null default 0 check(context_exceeded in (0, 1)),
        error_type text,
        error_code text,
        error_message text,
        raw_usage_json text,
        provider_metadata_json text
      );

      create index if not exists model_usage_started_model_idx
        on model_usage(started_at, provider_id, model_id);
      create index if not exists model_usage_session_turn_idx
        on model_usage(session_id, turn_id);
      create index if not exists model_usage_trace_idx
        on model_usage(trace_id);
      create index if not exists model_usage_query_source_idx
        on model_usage(query_source);

      create table if not exists turn_usage (
        session_id text not null references session(id) on delete cascade,
        turn_id text not null,
        trace_id text,
        user_message_id text,
        status text not null check(status in ('running', 'completed', 'error', 'cancelled')),
        started_at integer not null,
        first_model_start_at integer,
        first_token_at integer,
        completed_at integer,
        duration_ms integer,
        time_to_first_token_ms integer,
        model_request_count integer not null default 0,
        model_retry_count integer not null default 0,
        tool_call_count integer not null default 0,
        tool_error_count integer not null default 0,
        input_tokens integer not null default 0,
        output_tokens integer not null default 0,
        reasoning_tokens integer not null default 0,
        cache_creation_input_tokens integer not null default 0,
        cache_read_input_tokens integer not null default 0,
        computed_total_tokens integer not null default 0,
        retryable integer not null default 0 check(retryable in (0, 1)),
        cancelled_by_user integer not null default 0 check(cancelled_by_user in (0, 1)),
        context_exceeded integer not null default 0 check(context_exceeded in (0, 1)),
        error_type text,
        error_code text,
        primary key(session_id, turn_id)
      );

      create index if not exists turn_usage_started_idx
        on turn_usage(started_at);

      create table if not exists tool_usage (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        turn_id text,
        trace_id text,
        tool_call_id text not null,
        tool_name text not null,
        side_effect_scope text,
        read_only integer check(read_only in (0, 1)),
        destructive integer check(destructive in (0, 1)),
        approval_status text,
        status text not null check(status in ('running', 'completed', 'error', 'cancelled')),
        started_at integer not null,
        first_output_at integer,
        completed_at integer,
        duration_ms integer,
        time_to_first_output_ms integer,
        exit_code integer,
        output_bytes integer not null default 0,
        stdout_bytes integer not null default 0,
        stderr_bytes integer not null default 0,
        truncated integer not null default 0 check(truncated in (0, 1)),
        retry_count integer not null default 0,
        retryable integer not null default 0 check(retryable in (0, 1)),
        cancelled_by_user integer not null default 0 check(cancelled_by_user in (0, 1)),
        error_type text,
        error_code text,
        error_message text
      );

      create unique index if not exists tool_usage_session_tool_call_idx
        on tool_usage(session_id, tool_call_id);
      create index if not exists tool_usage_started_tool_idx
        on tool_usage(started_at, tool_name);
      create index if not exists tool_usage_session_turn_idx
        on tool_usage(session_id, turn_id);
    "#,
        ),
        migration(
            "0011_session_target_summary_title",
            "0.15.0",
            &["session_target"],
            r#"
      alter table session_target add column summary_title text;
    "#,
        ),
        migration(
            "0012_session_trace_id",
            "0.15.0",
            &["session"],
            r#"
      alter table session add column trace_id text;

      create index if not exists session_trace_idx on session(trace_id);
    "#,
        ),
        migration(
            "0013_session_target_active_run_accounting",
            "0.15.0",
            &["session_target"],
            r#"
      alter table session_target add column active_input_id text;
      alter table session_target add column active_run_started_at integer;
      alter table session_target add column active_run_last_seen_at integer;
    "#,
        ),
        migration(
            "0014_message_part_sequence",
            "0.15.0",
            &["message", "part"],
            r#"
      alter table message add column sequence integer;
      alter table part add column sequence integer;

      with ordered_message as (
        select
          id,
          row_number() over (
            partition by session_id
            order by time_created, rowid
          ) - 1 as stable_sequence
        from message
      )
      update message
      set sequence = (
        select stable_sequence
        from ordered_message
        where ordered_message.id = message.id
      )
      where sequence is null;

      with ordered_part as (
        select
          id,
          row_number() over (
            partition by message_id
            order by time_created, rowid
          ) - 1 as stable_sequence
        from part
      )
      update part
      set sequence = (
        select stable_sequence
        from ordered_part
        where ordered_part.id = part.id
      )
      where sequence is null;

      create index if not exists message_session_sequence_idx
        on message(session_id, sequence, time_created, id);

      create index if not exists part_message_sequence_idx
        on part(message_id, sequence, time_created, id);

      create index if not exists part_session_message_sequence_idx
        on part(session_id, message_id, sequence);
    "#,
        ),
        // Background (16-timeline-authority-plan P0): NULL sequences kept appearing after the
        // 0014 backfill (observed locally: message 1,690 / part 5,933 rows across 331
        // sessions), most likely an old binary writing the same DB (its INSERT lacks the
        // sequence column). This migration does two things:
        // 1. Incremental backfill: only NULL rows, numbered from each scope's max(sequence)+1
        //    in time_created/rowid order, exactly the read path fallback (NULL sequences sort
        //    after non-NULL), so the hydrate order is unchanged. 0014's row_number-1 cannot be
        //    reused: it numbers all rows and would collide with existing sequences.
        // 2. An AFTER INSERT trigger as a guard: an old binary writing a NULL sequence gets the
        //    current tail of its scope; new code always writes a sequence, so it never fires.
        migration(
            "0015_message_part_sequence_backfill_and_guard",
            "0.15.2",
            &["message", "part"],
            r#"
      with session_max as (
        select session_id, coalesce(max(sequence), -1) as max_sequence
        from message
        group by session_id
      ),
      ordered_null_message as (
        select
          m.id as id,
          sm.max_sequence + row_number() over (
            partition by m.session_id
            order by m.time_created, m.rowid
          ) as stable_sequence
        from message m
        join session_max sm on sm.session_id = m.session_id
        where m.sequence is null
      )
      update message
      set sequence = (
        select stable_sequence
        from ordered_null_message
        where ordered_null_message.id = message.id
      )
      where sequence is null;

      with message_max as (
        select message_id, coalesce(max(sequence), -1) as max_sequence
        from part
        group by message_id
      ),
      ordered_null_part as (
        select
          p.id as id,
          mm.max_sequence + row_number() over (
            partition by p.message_id
            order by p.time_created, p.rowid
          ) as stable_sequence
        from part p
        join message_max mm on mm.message_id = p.message_id
        where p.sequence is null
      )
      update part
      set sequence = (
        select stable_sequence
        from ordered_null_part
        where ordered_null_part.id = part.id
      )
      where sequence is null;

      create trigger if not exists message_sequence_autofill
      after insert on message
      when new.sequence is null
      begin
        update message
        set sequence = (
          select coalesce(max(sequence), -1) + 1
          from message
          where session_id = new.session_id
        )
        where id = new.id;
      end;

      create trigger if not exists part_sequence_autofill
      after insert on part
      when new.sequence is null
      begin
        update part
        set sequence = (
          select coalesce(max(sequence), -1) + 1
          from part
          where message_id = new.message_id
        )
        where id = new.id;
      end;
    "#,
        ),
        // The session_input ledger (16-timeline-authority-plan P3): the durable lifecycle of an
        // input, admitted -> promoted / cancelled / discarded. Queues and wakes used to exist
        // only in process memory (the event log too) and vanished silently in a crash; the
        // ledger makes "queue gone but not in history" impossible to happen silently and gives
        // input commands durable idempotency.
        migration(
            "0016_session_input_ledger",
            "0.15.2",
            &["session_input"],
            r#"
      create table if not exists session_input (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        kind text not null,
        delivery text not null check(delivery in ('guide', 'queue')),
        payload text not null,
        admitted_sequence integer not null,
        promoted_sequence integer,
        promoted_message_id text,
        status text not null check(status in ('admitted', 'promoted', 'cancelled', 'discarded')),
        status_reason text,
        time_created integer not null,
        time_updated integer not null
      );

      create index if not exists session_input_session_admitted_idx
        on session_input(session_id, admitted_sequence);
      create index if not exists session_input_session_status_idx
        on session_input(session_id, status);
    "#,
        ),
        // 05C: every input command records a durable admission before it runs; startNow needs
        // its own delivery and must not pose as queue. SQLite cannot change a CHECK in place, so
        // the table is rebuilt with the ledger preserved.
        migration(
            "0017_session_input_start_now_delivery",
            "0.15.2",
            &["session_input", "session_input_before_start_now"],
            r#"
      alter table session_input rename to session_input_before_start_now;

      create table session_input (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        kind text not null,
        delivery text not null check(delivery in ('startNow', 'guide', 'queue')),
        payload text not null,
        admitted_sequence integer not null,
        promoted_sequence integer,
        promoted_message_id text,
        status text not null check(status in ('admitted', 'promoted', 'cancelled', 'discarded')),
        status_reason text,
        time_created integer not null,
        time_updated integer not null
      );

      insert into session_input (
        id, session_id, kind, delivery, payload, admitted_sequence,
        promoted_sequence, promoted_message_id, status, status_reason,
        time_created, time_updated
      )
      select
        id, session_id, kind, delivery, payload, admitted_sequence,
        promoted_sequence, promoted_message_id, status, status_reason,
        time_created, time_updated
      from session_input_before_start_now;

      drop table session_input_before_start_now;

      create index session_input_session_admitted_idx
        on session_input(session_id, admitted_sequence);
      create index session_input_session_status_idx
        on session_input(session_id, status);
    "#,
        ),
        // Bugfix: after a fork bundle commits, the child runtime may still fail to start
        // synchronously. The parent's accepted fact already accepted that input, so it must not
        // pose as cancelled/discarded; a durable failed terminal state is added, and the CHECK is
        // rebuilt so upgraded databases can write it and a restart neither consumes nor rewrites
        // it again.
        migration(
            "0018_session_input_failed_status",
            "0.15.2",
            &["session_input", "session_input_before_failed_status"],
            r#"
      alter table session_input rename to session_input_before_failed_status;

      create table session_input (
        id text primary key,
        session_id text not null references session(id) on delete cascade,
        kind text not null,
        delivery text not null check(delivery in ('startNow', 'guide', 'queue')),
        payload text not null,
        admitted_sequence integer not null,
        promoted_sequence integer,
        promoted_message_id text,
        status text not null check(status in ('admitted', 'promoted', 'cancelled', 'discarded', 'failed')),
        status_reason text,
        time_created integer not null,
        time_updated integer not null
      );

      insert into session_input (
        id, session_id, kind, delivery, payload, admitted_sequence,
        promoted_sequence, promoted_message_id, status, status_reason,
        time_created, time_updated
      )
      select
        id, session_id, kind, delivery, payload, admitted_sequence,
        promoted_sequence, promoted_message_id, status, status_reason,
        time_created, time_updated
      from session_input_before_failed_status;

      drop table session_input_before_failed_status;

      create index session_input_session_admitted_idx
        on session_input(session_id, admitted_sequence);
      create index session_input_session_status_idx
        on session_input(session_id, status);
    "#,
        ),
        // The durable journal of the dynamic workflow engine (docs/execution-engine.md "Journal
        // & storage"). The legacy workflow_* tables were a template, not a home: dwf_* is a set
        // of its own, independent of the existing workflow mechanism.
        //
        // This entry is the single baseline the development migrations 0019-0030 were squashed
        // into before beta: four tables built at once, shaped as after 0030. After beta it can no
        // longer change: the runner keeps a checksum ledger, historical migrations only append.
        //
        // Deliberate design points:
        // 1) parent_session_id / session_id are plain text without FOREIGN KEY: subagent
        //    sessions run on the in-memory event store without a session row, and the runner
        //    has foreign_keys = on, so a real FK would reject legitimate journal records.
        // 2) dwf_run has no node cap / token budget columns: run token usage is an observation
        //    only (spent_tokens).
        // 3) dwf_node's unique(run_id, actor_id, actor_seq) is not implementable: putNode is the
        //    admission -> settlement -> stats backfill upsert; the engine keeps actor_seq unique
        //    per subagent. Report / artifact rows have no node: written once, always completed,
        //    all three actor columns empty.
        // 4) Nullable columns are all "NULL means absent" and decode as absent keys (args_json
        //    as `{}`), never dummy values.
        // 5) Indexes are query shapes: dwf_run_cwd_idx (runs by cwd, newest first, limited),
        //    dwf_node_artifact_idx (the run's artifact rows and tagged report rows),
        //    dwf_event_artifact_idx (board reads page by journal sequence from dwf_event; the
        //    expression index avoids scanning the journal, and its third column sequence keeps
        //    the planner off the automatic unique(run_id, sequence) index).
        migration(
            "0019_dwf_journal",
            "0.16.5",
            &[
                "dwf_run",
                "dwf_actor",
                "dwf_artifact",
                "dwf_node",
                "dwf_event",
            ],
            r#"
      create table if not exists dwf_run (
        id text primary key,
        parent_session_id text,
        cwd text,
        name text,
        script_text text,
        script_hash text,
        args_json text,
        tool_call_id text,
        resumed_from text,
        caps_max_concurrency integer not null,
        spent_tokens integer not null default 0,
        status text not null check(status in (
          'pending',
          'running',
          'completed',
          'failed',
          'cancelled'
        )),
        result_json text,
        failure_json text,
        time_created integer not null,
        time_updated integer not null
      );

      create index if not exists dwf_run_cwd_idx on dwf_run(cwd, time_updated);

      create table if not exists dwf_actor (
        id integer primary key autoincrement,
        run_id text not null references dwf_run(id) on delete cascade,
        site_id text not null,
        ordinal integer not null,
        name text,
        persona_json text,
        resolved_model text,
        session_id text,
        time_created integer not null,
        time_updated integer not null,
        unique(run_id, site_id, ordinal)
      );

      create index if not exists dwf_actor_run_idx on dwf_actor(run_id);

      create table if not exists dwf_node (
        id integer primary key autoincrement,
        run_id text not null references dwf_run(id) on delete cascade,
        site_id text not null,
        ordinal integer not null,
        kind text not null check(kind in ('ask', 'world-read', 'world-run', 'report', 'artifact')),
        actor_site_id text,
        actor_ordinal integer,
        actor_seq integer,
        input_hash text not null,
        input_json text,
        status text not null check(status in ('running', 'completed', 'failed')),
        result_json text,
        error_json text,
        stats_json text,
        message_boundary integer,
        artifact_id text,
        time_created integer not null,
        time_updated integer not null,
        unique(run_id, site_id, ordinal)
      );

      create index if not exists dwf_node_run_idx on dwf_node(run_id);
      create index if not exists dwf_node_artifact_idx on dwf_node(run_id, artifact_id);

      create table if not exists dwf_event (
        id integer primary key autoincrement,
        run_id text not null references dwf_run(id) on delete cascade,
        sequence integer not null,
        type text not null,
        payload_json text not null,
        time_created integer not null,
        unique(run_id, sequence)
      );

      create index if not exists dwf_event_artifact_idx
        on dwf_event(run_id, json_extract(payload_json, '$.artifactId'), sequence);
    "#,
        ),
        migration(
            "0020_provider_model_selection",
            "0.16.5",
            &["message", "part", "session_entry"],
            &PROVIDER_MODEL_SELECTION_MIGRATION_SQL,
        ),
        migration(
            "0021_official_glm_selection",
            "0.16.5",
            &["session_entry"],
            OFFICIAL_GLM_SELECTION_MIGRATION_SQL,
        ),
        migration(
            "0022_backfilled_session_reasoning",
            "0.16.5",
            &["session_entry"],
            &BACKFILLED_SESSION_REASONING_MIGRATION_SQL,
        ),
        SqliteMigration {
            previous_ids: Some(vec!["0020_session_soft_delete_outcome".to_string()]),
            apply: Some(Arc::new(apply_session_soft_delete_outcome)),
            ..migration(
                "0023_session_soft_delete_outcome",
                "0.16.9",
                &["session"],
                r#"
      alter table session add column time_deleted integer;
      alter table session add column last_outcome text;
    "#,
            )
        },
        migration(
            &SESSION_DATABASE_IDENTITY_MIGRATION.id,
            &SESSION_DATABASE_IDENTITY_MIGRATION.app_version,
            &["zcode_database_identity"],
            &SESSION_DATABASE_IDENTITY_MIGRATION.sql,
        ),
    ]
});

#[cfg(test)]
mod tests {
    use super::*;

    /// `select id, checksum from schema_migration order by rowid` of the database the
    /// TypeScript program created (ref/home/.zcodium/cli/db/db.sqlite).
    const REFERENCE_CHECKSUMS: [(&str, &str); 24] = [
        (
            "0001_base_session_store",
            "60e2d6a38ab36f31417c4f92c02690c96c7dcaaa0b6abe1741117d62a55c6462",
        ),
        (
            "0002_local_setting",
            "22a6ada9325c9ad55a00a1f0ecf72332c63c1e89fc3d91fec8d155bb0058b465",
        ),
        (
            "0003_backfill_permission_local_setting",
            "bd880375ba7b948c8bcda847e7eb52bc568d065bcba48190f6c3bfb14d11b7dc",
        ),
        (
            "0004_session_target",
            "df670752991c78e38e2f25b0a003abc0e9689bc8d4894351358f2f83335a3ae1",
        ),
        (
            "0005_session_target_accounting",
            "6138ed4562dfdd5b571d39d3b62266c55dd9eb8f2f41948e046441a0e4a954cc",
        ),
        (
            "0006_input_history_attachments",
            "a2eab98649d738e15bdae27de7c5c114713f7777c55aa4111b19e03ee5ced54f",
        ),
        (
            "0007_workflow_script_runtime",
            "0068fc4bcaffe4de4669442a62eee227726e0e8e81b61c7458213a20ac596009",
        ),
        (
            "0008_workflow_definition_scope",
            "f7ee304e4005c291fb8883cfc180005263e6c6b2f94077487443f2c17a71d3eb",
        ),
        (
            "0009_session_title_metadata",
            "3855cf957177ae6319ae91866cdff59e946ca07a10b36b5b59689818bd13fe00",
        ),
        (
            "0010_usage_observability",
            "36918b0a98f465fe844097aa60c65ef73ea9c62cc266f02742bf3fc2cedf860b",
        ),
        (
            "0011_session_target_summary_title",
            "2b7723479426a4e7a1ed9901ed817495c1bbf63e9547eb1c63cd9e24bf9305f8",
        ),
        (
            "0012_session_trace_id",
            "9dcef90998dd00c8ed1b22a2170e180eb15471b93947e65ebe101d41e96bdb60",
        ),
        (
            "0013_session_target_active_run_accounting",
            "7ab185540ebb7d26c5403ca52a50de6cf161c79cb93ccd47ff1b43b87415fe1c",
        ),
        (
            "0014_message_part_sequence",
            "66b45c45e4d3a1a60829f193f38d865dcdbd3de2eb78aa79ba954fe7ef1aab08",
        ),
        (
            "0015_message_part_sequence_backfill_and_guard",
            "da3046bf061ebb5ba253bb772f0fc9e4d1f2856dac4cdbc4cc0a65aae00e8511",
        ),
        (
            "0016_session_input_ledger",
            "18d51ae3f5e1425dc1e5c809282129fdc7430cacb6b1ce517b412ddbc34be790",
        ),
        (
            "0017_session_input_start_now_delivery",
            "8c2da5985ecdf342438a2df713c9e18114276a0e85ce6f2e4f79bdf1596b52f8",
        ),
        (
            "0018_session_input_failed_status",
            "a4d1a7b7c5d4af426b695769ed0f3a031efac8aa7af1f6412a85292c42b5d15b",
        ),
        (
            "0019_dwf_journal",
            "1c8da5568d2357f25c392be486fae80e1f3ad3ebc830dab1bee941634573e8ba",
        ),
        (
            "0020_provider_model_selection",
            "681180b4fcb497e13289b6970021678f24c975efdf3538777541105c5b2b444e",
        ),
        (
            "0021_official_glm_selection",
            "433a8da454682406e962b043f2e0f412e9801bf7e4641ff25760aa16625ebafe",
        ),
        (
            "0022_backfilled_session_reasoning",
            "aee472fe499e9c25d2e71df0fbc68d92e462b30d1d02919ca35d540bf133c99a",
        ),
        (
            "0023_session_soft_delete_outcome",
            "999cc9840e30c94f8a6628440f3e729c24e7ee839720f3e76099b3c3127a8bd8",
        ),
        (
            "0024_session_database_identity",
            "3eb41922313d66d492544ac05e0b314d55cdccbfc49f118768c0b4b0121e18b3",
        ),
    ];

    #[test]
    fn ids_order_and_checksums_match_the_reference_database() {
        let ours: Vec<(String, String)> = SQLITE_MIGRATIONS
            .iter()
            .map(|migration| {
                let digest =
                    ring::digest::digest(&ring::digest::SHA256, migration.sql.trim().as_bytes());
                (
                    migration.id.clone(),
                    zc_libs::codec::hex_encode(digest.as_ref()),
                )
            })
            .collect();
        let reference: Vec<(String, String)> = REFERENCE_CHECKSUMS
            .iter()
            .map(|(id, checksum)| ((*id).to_string(), (*checksum).to_string()))
            .collect();
        assert_eq!(ours, reference);
    }

    #[test]
    fn soft_delete_migration_keeps_its_alias_and_backfill() {
        let migration = SQLITE_MIGRATIONS
            .iter()
            .find(|migration| migration.id == "0023_session_soft_delete_outcome")
            .expect("0023 is listed");
        assert_eq!(
            migration.previous_ids.as_deref(),
            Some(&["0020_session_soft_delete_outcome".to_string()][..])
        );
        assert!(migration.apply.is_some());
    }
}

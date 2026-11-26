//! Port of `packages/shared/src/sqlite-migrations/runner.ts`: the migration runner.
//!
//! The per-database admission queue (`flights`, a map of promises by database path) is a
//! process-wide map of one mutex per database path: a second migration of the same file waits
//! until the first is done, whatever its outcome. Entries are kept for the life of the process
//! (one per distinct database file), so no waiter can ever lock a mutex that was replaced.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::backup::{MigrationBackupOutcome, create_migration_backup};
use super::contract::{
    MigrationChecksumError, MigrationJournalTable, MigrationOptions, MigrationResult, SqlValue,
    SqliteConnection, SqliteMigration, row_value,
};
use super::table_snapshot::identifier;
use crate::errors::SharedError;

fn flights() -> &'static Mutex<HashMap<String, Arc<Mutex<()>>>> {
    static FLIGHTS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    FLIGHTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_valid_table_name(table: &str) -> bool {
    let mut chars = table.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Runs the pending migrations in one transaction, after a backup of the tables they touch.
pub fn migrate(
    db: &dyn SqliteConnection,
    migrations: &[SqliteMigration],
    options: &MigrationOptions,
) -> Result<MigrationResult, SharedError> {
    // A merge of upstream migrations once left the list out: the run succeeded without a
    // backup. It must be rejected before any SQL writes.
    for migration in migrations {
        if migration.touched_tables.is_empty()
            || migration
                .touched_tables
                .iter()
                .any(|table| !is_valid_table_name(table))
        {
            return Err(SharedError::message(format!(
                "Migration {} requires valid touchedTables",
                migration.id
            )));
        }
    }
    if options.transaction_open == Some(true) {
        return migrate_exclusive(db, migrations, options);
    }
    let location = db
        .all("pragma database_list", &[])?
        .into_iter()
        .find(|row| row_value(row, "name").and_then(SqlValue::as_text) == Some("main"))
        .and_then(|row| {
            row_value(&row, "file")
                .and_then(SqlValue::as_text)
                .map(str::to_owned)
        })
        .filter(|location| !location.is_empty());
    let Some(location) = location else {
        return migrate_exclusive(db, migrations, options);
    };
    // A second synchronous SQLite lock wait in the same process would block the first
    // migration's backup; admission is serialized by the real database path.
    let flight = flights()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(location)
        .or_default()
        .clone();
    let _turn = flight
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    migrate_exclusive(db, migrations, options)
}

fn wall_now() -> i64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms()
}

fn migrate_exclusive(
    db: &dyn SqliteConnection,
    migrations: &[SqliteMigration],
    options: &MigrationOptions,
) -> Result<MigrationResult, SharedError> {
    let transaction_open = options.transaction_open == Some(true);
    if db.is_transaction() != transaction_open {
        return Err(SharedError::message(
            "Migration transaction ownership mismatch",
        ));
    }
    if options.backup_directories.is_empty() {
        return Err(SharedError::message(
            "Migration requires a backup directory",
        ));
    }
    if !transaction_open {
        db.exec("begin immediate")?;
    }
    match run_migrations(db, migrations, options) {
        Ok(result) => Ok(result),
        Err(error) => {
            if db.is_transaction() {
                db.exec("rollback")?;
            }
            Err(error)
        }
    }
}

fn run_migrations(
    db: &dyn SqliteConnection,
    migrations: &[SqliteMigration],
    options: &MigrationOptions,
) -> Result<MigrationResult, SharedError> {
    let task_journal = options.journal_table == Some(MigrationJournalTable::TasksSchemaMigration);
    let journal = identifier(
        options
            .journal_table
            .map_or("schema_migration", MigrationJournalTable::as_str),
    )?;
    let applied_at = identifier(if task_journal {
        "time_applied"
    } else {
        options
            .applied_at_column
            .map_or("applied_at", |column| column.as_str())
    })?;
    let version_definition = if task_journal {
        ""
    } else {
        "app_version text,"
    };
    let version_column = if task_journal { "" } else { "app_version," };
    db.exec(&format!(
        "create table if not exists {journal} (id text primary key, checksum text not null, {version_definition} {applied_at} integer not null)"
    ))?;
    let mut pending: Vec<SqliteMigration> = Vec::new();
    for migration in migrations {
        let mut ids = vec![migration.id.clone()];
        ids.extend(migration.previous_ids.iter().flatten().cloned());
        let mut applied_ids: Vec<String> = Vec::new();
        for id in ids {
            let applied = db.get(
                &format!("select checksum from {journal} where id=?"),
                &[SqlValue::from(id.as_str())],
            )?;
            if let Some(applied) = applied {
                if row_value(&applied, "checksum").and_then(SqlValue::as_text)
                    != Some(checksum(&migration.sql).as_str())
                {
                    return Err(MigrationChecksumError::new(id).into());
                }
                applied_ids.push(id);
            }
        }
        if applied_ids.is_empty() {
            pending.push(migration.clone());
        } else if !applied_ids.contains(&migration.id) {
            // A project migration creates containers and assigns ownership; a renumbered
            // migration can only reuse the old result and must never run apply again.
            db.run(
                &format!(
                    "insert into {journal}(id,checksum,{version_column}{applied_at})\n          select ?,checksum,{version_column}{applied_at} from {journal} where id=?"
                ),
                &[
                    SqlValue::from(migration.id.as_str()),
                    SqlValue::from(applied_ids[0].as_str()),
                ],
            )?;
        }
    }
    let backup = if pending.is_empty() {
        MigrationBackupOutcome::default()
    } else {
        create_migration_backup(db, &pending, options)?
    };
    for migration in &pending {
        if let Some(on_before_apply) = &options.on_before_apply {
            on_before_apply(&migration.id)?;
        }
        match &migration.apply {
            Some(apply) => apply(db)?,
            None => db.exec(&migration.sql)?,
        }
        if let Some(on_applied) = &options.on_applied {
            on_applied(&migration.id);
        }
        let mut params = vec![
            SqlValue::from(migration.id.as_str()),
            SqlValue::Text(checksum(&migration.sql)),
        ];
        if !task_journal {
            params.push(SqlValue::from(migration.app_version.as_str()));
        }
        params.push(SqlValue::Integer(
            options.now.as_ref().map_or_else(wall_now, |now| now()),
        ));
        db.run(
            &format!(
                "insert into {journal} (id,checksum,{version_column}{applied_at}) values (?,?{},?)",
                if task_journal { "" } else { ",?" }
            ),
            &params,
        )?;
    }
    if let Some(on_committing) = &options.on_committing {
        on_committing()?;
    }
    db.exec("commit")?;
    Ok(MigrationResult {
        applied: pending
            .iter()
            .map(|migration| migration.id.clone())
            .collect(),
        backup_path: backup.path,
        backup_skipped: backup.skipped,
    })
}

fn checksum(sql: &str) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        sql.trim_matches(zc_json::number::is_js_whitespace)
            .as_bytes(),
    );
    zc_libs::codec::hex_encode(digest.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Printed by `./x js lanes/q1/pin_sqlite.ts`.
    #[test]
    fn checksum_is_sha256_of_the_trimmed_sql() {
        assert_eq!(
            checksum("  update session set title='migrated'\n"),
            "4359a871a2978fc45cb01d86445adffa396a571cbb6130f12022b97171f3913a"
        );
    }

    #[test]
    fn table_names_are_checked() {
        assert!(is_valid_table_name("session"));
        assert!(is_valid_table_name("_x1"));
        assert!(!is_valid_table_name(""));
        assert!(!is_valid_table_name("bad;table"));
    }
}

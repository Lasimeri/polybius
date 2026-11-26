//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/todos.ts`:
//! the `todo` table. `Date.now()` is the `clock` parameter.

use serde::Serialize;
use serde_json::Value;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tools::todo::TodoItem;
use zc_rt::Clock;

use super::super::codecs::decode_todo_row;
use super::super::errors::StorageError;
use super::super::rows::{SqliteDb, TodoRow, sql_params};
use super::sessions::touch_session;

fn wire<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// The todos of a session in position order.
pub fn read_todos(db: &SqliteDb, session_id: &SessionId) -> Result<Vec<TodoItem>, StorageError> {
    let rows = db.all(
        r#"
      select * from todo
      where session_id = ?
      order by position asc
      "#,
        &sql_params![session_id],
    )?;

    rows.iter()
        .map(|row| decode_todo_row(&TodoRow::from_row(row)?))
        .collect()
}

/// Replaces the todos of a session in one transaction.
pub fn update_todos(
    db: &SqliteDb,
    session_id: &SessionId,
    todos: &[TodoItem],
    clock: &dyn Clock,
) -> Result<(), StorageError> {
    let now = clock.wall_ms();

    db.exec("begin immediate")?;
    let outcome = (|| -> Result<(), StorageError> {
        db.run(
            "delete from todo where session_id = ?",
            &sql_params![session_id],
        )?;
        for (position, todo) in todos.iter().enumerate() {
            db.run(
                r#"
        insert into todo (
          session_id, content, status, priority, position, time_created, time_updated
        ) values (?, ?, ?, ?, ?, ?, ?)
        "#,
                &sql_params![
                    session_id,
                    &todo.content,
                    wire(&todo.status),
                    wire(&todo.priority),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    now,
                    now,
                ],
            )?;
        }
        touch_session(db, session_id, now)?;
        db.exec("commit")?;
        Ok(())
    })();
    if let Err(error) = outcome {
        db.exec("rollback")?;
        return Err(error);
    }
    Ok(())
}

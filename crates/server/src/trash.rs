//! Corbeille: deleted tasks and events, archived past events, tasks done
//! more than a day ago. Everything can be restored; "delete for good" and the
//! 30-day purge follow `helvyx_core::trash`.

use crate::events::{EVENT_SELECT, EventView, enrich, series_view};
use crate::tasks::{TASK_SELECT, TaskView, views};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Path, State};
use chrono::Utc;
use helvyx_core::lang::tr;
use helvyx_core::models::{Event, Item, Task};
use helvyx_core::task::{TaskAction, TaskState, transition};
use helvyx_core::trash;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let pool = &state.pool;
    let tz = state.notifier.timezone();
    let c = helvyx_core::cleanup::load(pool, &state.cfg.cleanup)
        .await
        .map_err(AppError::internal)?;
    let done_hours = c.done_task_days * 24;
    let retired_hours = c.retired_task_days * 24;
    let tasks: Vec<Task> = sqlx::query_as(AssertSqlSafe(format!(
        "{TASK_SELECT} WHERE trashed_at IS NOT NULL AND NOT purged ORDER BY trashed_at DESC, id DESC LIMIT 500"
    )))
    .fetch_all(pool)
    .await?;
    let done: Vec<Task> = sqlx::query_as(AssertSqlSafe(format!(
        "{TASK_SELECT} WHERE status = 'done' AND trashed_at IS NULL AND NOT purged
         AND done_at < now() - $1 * interval '1 hour'
         ORDER BY done_at DESC, id DESC LIMIT 200"
    )))
    .bind(done_hours)
    .fetch_all(pool)
    .await?;
    // Retired tasks past their window (rows retired before the date was kept count as old).
    let dismissed: Vec<Task> = sqlx::query_as(AssertSqlSafe(format!(
        "{TASK_SELECT} WHERE status = 'dismissed' AND trashed_at IS NULL AND NOT purged
         AND (dismissed_at IS NULL OR dismissed_at < now() - $1 * interval '1 hour')
         ORDER BY dismissed_at DESC NULLS LAST, id DESC LIMIT 200"
    )))
    .bind(retired_hours)
    .fetch_all(pool)
    .await?;
    let trashed: Vec<Event> = sqlx::query_as(AssertSqlSafe(format!(
        "{EVENT_SELECT} WHERE trashed_at IS NOT NULL AND NOT purged ORDER BY trashed_at DESC, id DESC LIMIT 500"
    )))
    .fetch_all(pool)
    .await?;
    let archived: Vec<Event> = sqlx::query_as(AssertSqlSafe(format!(
        "{EVENT_SELECT} WHERE archived AND trashed_at IS NULL AND NOT purged
         ORDER BY start_at DESC, id DESC LIMIT 200"
    )))
    .fetch_all(pool)
    .await?;
    let items: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {} FROM items WHERE status = 'trashed' ORDER BY trashed_at DESC, id DESC LIMIT 500",
        crate::ITEM_COLUMNS
    )))
    .fetch_all(pool)
    .await?;
    let event_views = |rows: &[Event]| -> Vec<EventView> {
        let mut out: Vec<EventView> = rows
            .iter()
            .map(|e| series_view(e, state.notifier.timezone()))
            .collect();
        enrich(&state, &mut out);
        out
    };
    let tasks: Vec<TaskView> = views(pool, tz, tasks).await?;
    let done: Vec<TaskView> = views(pool, tz, done).await?;
    let dismissed: Vec<TaskView> = views(pool, tz, dismissed).await?;
    Ok(Json(json!({
        "tasks": tasks,
        "events": event_views(&trashed),
        "archived": event_views(&archived),
        "items": items,
        "done": done,
        "dismissed": dismissed,
        "purge_days": c.trash_days,
    })))
}

fn kind_error() -> AppError {
    AppError::bad(tr(
        "invalid type (task, event, or item)",
        "type invalide (task, event ou item)",
    ))
}

pub async fn restore(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, i64)>,
) -> Result<Json<Value>, AppError> {
    let changed = match kind.as_str() {
        // A retired task comes back open.
        "task" => {
            // FOR UPDATE: the status must not change between the read and the write.
            let mut tx = state.pool.begin().await?;
            let (status, trashed_at, due_at) = sqlx::query_as(
                "SELECT status, trashed_at, due_at FROM tasks WHERE id = $1 AND NOT purged FOR UPDATE",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::not_found)?;
            let task = TaskState::new(status, trashed_at, due_at);
            let status = transition(&task, TaskAction::Restore, Utc::now())?;
            let changed = sqlx::query(
                "UPDATE tasks SET trashed_at = NULL, status = $1, dismissed_at = NULL WHERE id = $2",
            )
            .bind(status)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            tx.commit().await?;
            changed
        }
        "event" => {
            // Same series as trashing: the moved occurrences come back with it.
            let mut changed = 0;
            for row in crate::events::with_moved(&state.pool, id).await? {
                changed += sqlx::query("UPDATE events SET trashed_at = NULL, archived = false, decided_at = NULL WHERE id = $1 AND NOT purged")
                    .bind(row)
                    .execute(&state.pool)
                    .await?
                    .rows_affected();
            }
            changed
        }
        // An inbox item comes back as unsorted.
        "item" => sqlx::query(
            "UPDATE items SET status = 'new', trashed_at = NULL, decided_at = NULL WHERE id = $1 AND status = 'trashed'",
        )
        .bind(id)
        .execute(&state.pool)
        .await?
        .rows_affected(),
        _ => return Err(kind_error()),
    };
    if changed == 0 {
        return Err(AppError::not_found());
    }
    if kind == "event" {
        // A restored synced event may have vanished upstream: the next sync must download in full to clean it.
        sqlx::query(
            "UPDATE sources SET http_etag = NULL, http_last_modified = NULL
             WHERE id = (SELECT i.source_id FROM items i JOIN events e ON e.item_id = i.id WHERE e.id = $1)",
        )
        .bind(id)
        .execute(&state.pool)
        .await?;
    }
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "id": id })))
}

pub async fn delete_one(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, i64)>,
) -> Result<Json<Value>, AppError> {
    if !matches!(kind.as_str(), "task" | "event" | "item") {
        return Err(kind_error());
    }
    let mut tx = state.pool.begin().await?;
    match trash::can_delete_for_good(&mut tx, &kind, id)
        .await
        .map_err(AppError::internal)?
    {
        None => return Err(AppError::not_found()),
        Some(false) => {
            return Err(AppError::bad(tr(
                "only an item in the trash can be deleted permanently",
                "seul un élément de la corbeille peut être supprimé pour de bon",
            )));
        }
        Some(true) => {}
    }
    let found = match kind.as_str() {
        "task" => trash::delete_task_for_good(&mut tx, id).await,
        "event" => trash::delete_event_for_good(&mut tx, id).await,
        "item" => trash::delete_item_for_good(&mut tx, id).await,
        _ => return Err(kind_error()),
    }
    .map_err(AppError::internal)?;
    tx.commit().await?;
    if !found {
        return Err(AppError::not_found());
    }
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "id": id })))
}

pub async fn empty(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let count = trash::empty(&state.pool)
        .await
        .map_err(AppError::internal)?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "count": count })))
}

//! Boîte de réception (#24): what the sources imported and nobody sorted yet.
//! Actions: Lu, Créer une tâche, Planifier, Archiver, Corbeille (and Restaurer
//! to undo). Documents and notes have their own views and never come here.

use crate::tasks::{clean_title, page, resolve_due, total_count};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use helvyx_core::inbox::INBOX_WHERE;
use helvyx_core::lang::tr;
use helvyx_core::models::Item;
use helvyx_core::stamp::Stamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

#[derive(Deserialize)]
pub struct InboxQuery {
    source: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<InboxQuery>,
) -> Result<impl IntoResponse, AppError> {
    let (limit, offset) = page(q.limit, q.offset, 500);
    let items: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {} FROM items i WHERE {INBOX_WHERE} AND ($1 IS NULL OR i.source_id = $2)
         ORDER BY (i.status = 'new') DESC, i.fetched_at DESC, i.id DESC LIMIT $3 OFFSET $4",
        crate::ITEM_COLUMNS
    )))
    .bind(q.source)
    .bind(q.source)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    // Groups: one per source, items without a source under "Autres".
    let sources: Vec<(Option<i64>, String, i64, i64)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT i.source_id, coalesce(s.name, 'Autres'), count(*), count(*) FILTER (WHERE i.status = 'new')
         FROM items i LEFT JOIN sources s ON s.id = i.source_id
         WHERE {INBOX_WHERE} GROUP BY i.source_id, s.name
         ORDER BY lower(coalesce(s.name, 'Autres'))"
    )))
    .fetch_all(&state.pool)
    .await?;
    let (new, total) = helvyx_core::inbox::counts(&state.pool)
        .await
        .map_err(AppError::internal)?;
    // The groups already hold the count of each source.
    let filtered = match q.source {
        None => total,
        Some(id) => sources.iter().find(|s| s.0 == Some(id)).map_or(0, |s| s.2),
    };
    let names: std::collections::HashMap<Option<i64>, String> = sources
        .iter()
        .map(|(id, name, _, _)| (*id, name.clone()))
        .collect();
    let items: Vec<Value> = items
        .into_iter()
        .map(|item| {
            let name = names.get(&item.source_id).cloned().unwrap_or_default();
            let mut v = serde_json::to_value(&item).unwrap_or_default();
            v["source_name"] = json!(name);
            v
        })
        .collect();
    let body = json!({
        "items": items,
        "counts": { "new": new, "total": total },
        "sources": sources.iter().map(|(id, name, count, new)| json!({
            "id": id, "name": name, "count": count, "new": new
        })).collect::<Vec<_>>(),
        "read_item_days": helvyx_core::cleanup::load(&state.pool, &state.cfg.cleanup)
            .await
            .map_err(AppError::internal)?
            .read_item_days,
    });
    Ok((total_count(filtered), Json(body)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionBody {
    ids: Vec<i64>,
    action: String,
    /// `plan`: the day (AAAA-MM-JJ) the task is due.
    due_date: Option<String>,
}

pub async fn action(
    State(state): State<AppState>,
    Json(body): Json<ActionBody>,
) -> Result<Json<Value>, AppError> {
    if body.ids.is_empty() {
        return Err(AppError::bad(tr(
            "choose at least one item",
            "choisis au moins un élément",
        )));
    }
    if body.ids.len() > 500 {
        return Err(AppError::bad(tr(
            "at most 500 items at a time",
            "500 éléments au maximum à la fois",
        )));
    }
    let due = match (body.action.as_str(), body.due_date.as_deref()) {
        ("plan", None) => {
            return Err(AppError::bad(tr(
                "choose a day to schedule",
                "choisis un jour pour planifier",
            )));
        }
        ("plan", Some(d)) => resolve_due(None, Some(d), state.notifier.timezone())?,
        (_, Some(_)) => {
            return Err(AppError::bad(tr(
                "the date is only used for scheduling",
                "la date ne sert qu'à planifier",
            )));
        }
        _ => None,
    };
    // One transaction for the whole batch: all of it applies, or none of it.
    // Every row is locked up front, in id order: two batches on the same items wait
    // for each other instead of deadlocking.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT 1 FROM items WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(&body.ids)
        .execute(&mut *tx)
        .await?;
    // Only items the action applies to: documents and notes never move.
    let in_inbox = format!("{INBOX_WHERE} AND i.id = $1");
    let mut count = 0u64;
    let mut tasks = Vec::new();
    for id in &body.ids {
        let changed = match body.action.as_str() {
            "read" => sqlx::query(
                "UPDATE items AS i SET status = 'read', read_at = now(), updated_at = now()
                 WHERE i.status = 'new' AND i.kind NOT IN ('document', 'note') AND i.id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            "archive" => sqlx::query(AssertSqlSafe(format!(
                "UPDATE items AS i SET status = 'archived', decided_at = now(), updated_at = now()
                 WHERE {in_inbox}"
            )))
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            "trash" => sqlx::query(AssertSqlSafe(format!(
                "UPDATE items AS i SET status = 'trashed', trashed_at = now(), updated_at = now()
                 WHERE {in_inbox}"
            )))
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            "restore" => sqlx::query(
                "UPDATE items SET status = 'new', trashed_at = NULL, decided_at = NULL, updated_at = now()
                 WHERE id = $1 AND status IN ('trashed', 'archived', 'sorted')
                   AND kind NOT IN ('document', 'note')",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            "task" | "plan" => match make_task(&mut tx, *id, due.as_ref()).await? {
                Some(task_id) => {
                    tasks.push(task_id);
                    1
                }
                None => 0,
            },
            _ => {
                return Err(AppError::bad(tr(
                    "invalid action (read, task, plan, archive, trash, restore)",
                    "action invalide (read, task, plan, archive, trash, restore)",
                )));
            }
        };
        count += changed;
    }
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "count": count, "tasks": tasks })))
}

/// A manual task linked to the item (title kept, due date for « Planifier »);
/// the item is sorted. An item that already has a task is only sorted and
/// keeps that task. The insert checks for an existing task in the same
/// statement, so two actions on one item cannot both create a task.
async fn make_task(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: i64,
    due: Option<&(Stamp, bool)>,
) -> Result<Option<i64>, AppError> {
    let found: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT i.title, i.summary, i.category FROM items i WHERE {INBOX_WHERE} AND i.id = $1"
        )))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((title, summary, category)) = found else {
        return Ok(None);
    };
    let title = clean_title(&title.chars().take(240).collect::<String>())?;
    let created: Option<(i64,)> = sqlx::query_as(
        "INSERT INTO tasks
         (item_id, title, description, due_at, due_all_day, category, status,
          managed_by_source, origin, position, updated_at)
         SELECT $1, $2, $3, $4, $5, $6, 'open', false, 'manual',
                (SELECT coalesce(max(position), 0) + 1 FROM tasks), now()
         WHERE NOT EXISTS (SELECT 1 FROM tasks WHERE item_id = $7)
         RETURNING id",
    )
    .bind(id)
    .bind(title)
    .bind(summary)
    .bind(due.map(|d| d.0.clone()))
    .bind(due.is_some_and(|d| d.1))
    .bind(category)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let task_id = match created {
        Some((task_id,)) => task_id,
        None => {
            sqlx::query_as::<_, (i64,)>("SELECT id FROM tasks WHERE item_id = $1 LIMIT 1")
                .bind(id)
                .fetch_one(&mut **tx)
                .await?
                .0
        }
    };
    sqlx::query(
        "UPDATE items SET status = 'sorted', decided_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(Some(task_id))
}

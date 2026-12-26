//! `GET /api/search`: one ranked list of tasks, notes, documents, events and inbox items.

use crate::tasks::{literal_sql, only_words, search_sql};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Query, State};
use helvyx_core::inbox::INBOX_WHERE;
use helvyx_core::stamp::Stamp;
use serde::{Deserialize, Serialize};

/// Longest snippet, in characters.
const SNIPPET: usize = 300;

const KINDS: [&str; 5] = ["tasks", "notes", "documents", "events", "inbox"];

#[derive(Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
    kind: Option<String>,
    limit: Option<i64>,
}

#[derive(Serialize)]
pub struct SearchResults {
    query: String,
    results: Vec<Hit>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Hit {
    kind: String,
    id: i64,
    title: String,
    snippet: String,
    rank: f32,
    category: Option<String>,
    /// A document found by the text of its file, not by its title.
    in_text: bool,
    start_at: Option<Stamp>,
    due_at: Option<Stamp>,
}

pub async fn search(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<SearchResults>, AppError> {
    let kinds = match q.kind.as_deref().unwrap_or("all") {
        "all" => KINDS.to_vec(),
        kind if KINDS.contains(&kind) => vec![kind],
        _ => {
            return Err(AppError::bad(
                "type de recherche invalide (all, tasks, notes, documents, events, inbox)",
            ));
        }
    };
    let query = q.q.unwrap_or_default().trim().to_owned();
    if query.is_empty() {
        let results = Vec::new();
        return Ok(Json(SearchResults { query, results }));
    }
    let mut results: Vec<Hit> = sqlx::query_as(&search_all_sql(&kinds, only_words(&query)))
        .bind(&query)
        .bind(q.limit.unwrap_or(20).clamp(1, 100))
        .fetch_all(&state.pool)
        .await?;
    for hit in &mut results {
        hit.snippet = plain(&hit.snippet);
    }
    Ok(Json(SearchResults { query, results }))
}

/// One line without any `<` or `>`: the complete tags are already gone, a cut one may be left.
fn plain(raw: &str) -> String {
    let text = raw.replace(['<', '>'], " ");
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(SNIPPET).collect()
}

/// The best rows of one kind. $1: text; $2: limit. `lead` and `body` give the snippet.
fn kind_sql(kind: &str, words: bool) -> String {
    // Words use the stored vector, and the title for a part of a word. With a sign, also the whole text as written.
    let found = |search: &str, title: &str, rest: &[&str]| {
        let mut columns = vec![title];
        if !words {
            columns.extend(rest);
        }
        search_sql("$1", search, &columns)
    };
    let rank = |search: &str, title: &str, rest: &[&str]| {
        if words {
            // NULL without any word in the text (« ½ »).
            return format!("coalesce(ts_rank({search}, (SELECT search_query($1))), 0)");
        }
        // The text as written comes before its words alone: 32 keeps ts_rank under 1.
        let rank = format!("coalesce(ts_rank({search}, (SELECT search_query($1)), 32), 0)");
        let in_title = literal_sql("$1", &[title]);
        let written = match rest {
            [] => String::new(),
            _ => format!("WHEN {} THEN 1", literal_sql("$1", rest)),
        };
        format!("(CASE WHEN {in_title} THEN 2 {written} ELSE 0 END + {rank})::real")
    };
    let select = match kind {
        "tasks" => format!(
            "SELECT 'task' AS kind, id, title, category, false AS in_text, NULL::timestamptz AS start_at, due_at,
                    NULL AS lead, description AS body, {} AS rank
             FROM tasks WHERE trashed_at IS NULL AND purged = 0 AND {}",
            rank("search", "title", &["description", "json_list(labels)"]),
            found("search", "title", &["description", "json_list(labels)"]),
        ),
        "notes" => format!(
            "SELECT 'note' AS kind, id, title, nullif(category, '') AS category, false AS in_text,
                    NULL::timestamptz AS start_at, NULL::timestamptz AS due_at,
                    NULL AS lead, body_md AS body, {} AS rank
             FROM notes WHERE {}",
            rank("search", "title", &["body_md", "json_list(tags)"]),
            found("search", "title", &["body_md", "json_list(tags)"]),
        ),
        "documents" => {
            let by_title = found("d.search", "d.title", &[]);
            let written = ["i.summary", "i.body_md"];
            let text = search_sql("$1", "i.search", if words { &[] } else { &written });
            let written = ["own.summary", "own.body_md"];
            // The title first. « C++ » written in the text only counts even if the title has the word « C ».
            let in_text = if words {
                format!("{by_title} IS NOT TRUE")
            } else {
                format!(
                    "{} IS NOT TRUE AND ({by_title} IS NOT TRUE OR {} IS TRUE)",
                    literal_sql("$1", &["d.title"]),
                    literal_sql("$1", &written)
                )
            };
            let rank = format!(
                "greatest({}, {})",
                rank("d.search", "d.title", &[]),
                rank("own.search", "own.title", &written)
            );
            // The text of an item belongs to its last document, as in `list_documents`: `own` is the item for that
            // one, nothing for the older ones.
            format!(
                "SELECT 'document' AS kind, d.id, d.title, i.category, {in_text} AS in_text,
                        NULL::timestamptz AS start_at, NULL::timestamptz AS due_at,
                        own.summary AS lead, own.body_md AS body, {rank} AS rank
                 FROM documents d LEFT JOIN items i ON i.id = d.item_id
                 LEFT JOIN items own ON own.id = d.item_id
                    AND NOT EXISTS (SELECT 1 FROM documents l WHERE l.item_id = d.item_id AND l.id > d.id)
                 WHERE (i.id IS NULL OR i.status NOT IN ('trashed', 'purged'))
                   AND ({by_title} OR d.id = ANY(ARRAY(
                        SELECT max(l.id) FROM items i JOIN documents l ON l.item_id = i.id
                        WHERE {text} GROUP BY i.id)))"
            )
        }
        "events" => format!(
            "SELECT 'event' AS kind, id, title, category, false AS in_text, start_at, NULL::timestamptz AS due_at,
                    location AS lead, description AS body, {} AS rank
             FROM events WHERE trashed_at IS NULL AND purged = 0 AND archived = 0 AND hidden = 0 AND {}",
            rank("search", "title", &["location", "description"]),
            found("search", "title", &["location", "description"]),
        ),
        _ => format!(
            "SELECT 'inbox' AS kind, i.id, i.title, i.category, false AS in_text, i.start_at, i.due_at,
                    i.summary AS lead, i.body_md AS body, {} AS rank
             FROM items i WHERE {INBOX_WHERE} AND {}",
            rank("i.search", "i.title", &["i.summary", "i.body_md"]),
            found("i.search", "i.title", &["i.summary", "i.body_md"]),
        ),
    };
    format!("({select} ORDER BY rank DESC, id DESC LIMIT $2)")
}

/// The best rows of all `kinds`. The snippets are computed last, for the rows returned only.
fn search_all_sql(kinds: &[&str], words: bool) -> String {
    let rows: Vec<String> = kinds.iter().map(|kind| kind_sql(kind, words)).collect();
    // No start and stop marks: plain text.
    let headline =
        "coalesce(ts_headline('public.helvyx_fr', left(body, 145000), (SELECT search_query($1)),
        'StartSel=\"\", StopSel=\"\", MaxWords=30, MinWords=12'), left(body, 300))";
    let snippet = if words {
        headline.to_owned()
    } else {
        // shortcut: folding makes « œ » two letters, so many of them before the match move the snippet; map the
        // positions if that shows.
        let at = "strpos(fold_text(body), fold_text($1))";
        format!(
            "CASE WHEN {at} > 0 THEN substr(body, greatest(1, {at} - 60), 300) ELSE {headline} END"
        )
    };
    format!(
        r"SELECT kind, id, title, category, in_text, start_at, due_at, rank,
                 regexp_replace({snippet}, '</?[a-zA-Z!][^>]*>', ' ', 'g') AS snippet
          FROM (SELECT kind, id, title, category, in_text, start_at, due_at, rank,
                       concat_ws(' ', nullif(lead, ''), body) AS body
                FROM ({}) AS found ORDER BY rank DESC, id DESC, kind LIMIT $2) AS best
          ORDER BY rank DESC, id DESC, kind",
        rows.join(" UNION ALL ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_is_one_line_without_angle_brackets() {
        assert_eq!(plain(" a\n\n b <img src=x "), "a b img src=x");
        assert_eq!(plain(&"é".repeat(400)).chars().count(), SNIPPET);
    }

    /// The query of the endpoint itself, not a copy.
    #[tokio::test]
    async fn the_search_reads_its_indexes() {
        let pool = helvyx_core::testdb::pool().await;
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at, description)
                 SELECT 'e' || i, 'E ' || i, now(), repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
             INSERT INTO items (external_id, kind, title, body_md)
                 SELECT 'i' || i, 'document', 'I ' || i, repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
             INSERT INTO documents (item_id, title, path, sha256) SELECT id, title, 'p', 'h' FROM items;
             ANALYZE;",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (kind, index, table) in [
            ("events", "events_search", "events"),
            ("documents", "items_search", "items"),
        ] {
            let sql = format!("EXPLAIN {}", search_all_sql(&[kind], true));
            let plan: Vec<String> = sqlx::query_scalar(&sql)
                .bind("reseau")
                .bind(20_i64)
                .fetch_all(&pool)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(
                plan.contains(&format!("Bitmap Index Scan on {index}")),
                "{plan}"
            );
            assert!(!plan.contains(&format!("Seq Scan on {table}")), "{plan}");
        }
    }
}

//! `GET /api/search`: one ranked list of tasks, notes, documents, events and inbox items.

use crate::tasks::{literal_sql, only_words, search_sql};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Query, State};
use chrono::NaiveDate;
use helvyx_core::inbox::INBOX_WHERE;
use helvyx_core::lang::tr;
use helvyx_core::stamp::Stamp;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};

/// Longest snippet, in characters.
const SNIPPET: usize = 300;

/// Results at most when only close titles are found.
const CLOSE_LIMIT: i64 = 5;

const KINDS: [&str; 5] = ["tasks", "notes", "documents", "events", "inbox"];

/// How the rows are found.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Letters and digits only: by the stored vector.
    Words,
    /// With a sign: also the text as written.
    Written,
    /// A title with almost the same letters (`pg_trgm`), for a typing mistake.
    Close,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
    kind: Option<String>,
    limit: Option<i64>,
    /// First and last day, both included, in the user's time zone: `2027-01-31`.
    from: Option<String>,
    to: Option<String>,
    /// Source id. A text, so that a wrong one gets the French message.
    source: Option<String>,
    category: Option<String>,
    tag: Option<String>,
}

/// What limits the results, combined with AND.
#[derive(Default)]
struct Filters {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    source: Option<i64>,
    category: Option<String>,
    tag: Option<String>,
}

impl Filters {
    async fn read(q: &SearchQuery, pool: &PgPool) -> Result<Self, AppError> {
        let from = q.from.as_deref().map(day).transpose()?;
        let to = q.to.as_deref().map(day).transpose()?;
        if from.zip(to).is_some_and(|(from, to)| to < from) {
            return Err(AppError::bad(tr(
                "period end cannot be before its start",
                "la fin de la période ne peut pas précéder son début",
            )));
        }
        let source = match q.source.as_deref() {
            None => None,
            Some(raw) => {
                let unknown = || AppError::bad(tr("unknown source", "source inconnue"));
                let id: i64 = raw.parse().map_err(|_| unknown())?;
                let known: bool =
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sources WHERE id = $1)")
                        .bind(id)
                        .fetch_one(pool)
                        .await?;
                if !known {
                    return Err(unknown());
                }
                Some(id)
            }
        };
        let filled = |raw: &str| Some(raw.trim().to_owned()).filter(|v| !v.is_empty());
        Ok(Self {
            from,
            to,
            source,
            category: q.category.as_deref().and_then(filled),
            // « # » alone stays an empty tag, which no row has: the filter does not disappear.
            tag: q
                .tag
                .as_deref()
                .and_then(filled)
                .map(|t| t.trim_start_matches('#').trim().to_owned()),
        })
    }

    /// The conditions on the rows of one kind, from ` AND`. The values stay in $3 to $7: see `rows`.
    fn sql(&self, kind: &str) -> String {
        // The date of each kind: start, due date, last change, import, arrival (the date the inbox shows).
        // Only the start of the series counts for a repeated event: its later dates are not in the database.
        let (date, source, category, tags) = match kind {
            "tasks" => (
                "due_at",
                "(SELECT items.source_id FROM items WHERE items.id = tasks.item_id)",
                "category",
                Some("labels"),
            ),
            "notes" => (
                "updated_at",
                "(SELECT items.source_id FROM items WHERE items.id = notes.item_id)",
                "category",
                Some("tags"),
            ),
            "documents" => ("d.created_at", "i.source_id", "i.category", None),
            "events" => (
                "start_at",
                "(SELECT items.source_id FROM items WHERE items.id = events.item_id)",
                "category",
                Some("labels"),
            ),
            _ => (
                "i.fetched_at",
                "i.source_id",
                "i.category",
                Some("i.labels"),
            ),
        };
        let mut sql = String::new();
        if self.from.is_some() {
            sql += &format!(" AND user_date({date}) >= $3");
        }
        if self.to.is_some() {
            sql += &format!(" AND user_date({date}) <= $4");
        }
        if self.source.is_some() {
            sql += &format!(" AND {source} = $5");
        }
        if self.category.is_some() {
            sql += &format!(" AND {category} = $6");
        }
        if self.tag.is_some() {
            sql += &match tags {
                Some(tags) => format!(
                    " AND EXISTS (SELECT 1 FROM json_list({tags}) AS tag WHERE lower(tag) = lower($7))"
                ),
                // A document has no tag.
                None => " AND false".to_owned(),
            };
        }
        sql
    }
}

/// A day of a filter, written exactly `2027-01-05`: chrono also reads « +2027-1-05 » or a leading space.
/// The length keeps out the years after 9999, some of which PostgreSQL does not have.
fn day(raw: &str) -> Result<NaiveDate, AppError> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .filter(|d| raw.len() == 10 && d.to_string() == raw)
        .ok_or_else(|| {
            AppError::bad(tr(
                "invalid filter date (YYYY-MM-DD)",
                "date de filtre invalide (AAAA-MM-JJ)",
            ))
        })
}

#[derive(Serialize)]
pub struct SearchResults {
    query: String,
    /// Nothing has the words asked for: the results are the closest titles.
    approximate: bool,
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
            return Err(AppError::bad(tr(
                "invalid search type (all, tasks, notes, documents, events, inbox)",
                "type de recherche invalide (all, tasks, notes, documents, events, inbox)",
            )));
        }
    };
    let filters = Filters::read(&q, &state.pool).await?;
    let query = q.q.unwrap_or_default().trim().to_owned();
    if query.is_empty() {
        return Ok(Json(SearchResults {
            query,
            approximate: false,
            results: Vec::new(),
        }));
    }
    let mode = if only_words(&query) {
        Mode::Words
    } else {
        Mode::Written
    };
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let mut results = rows(&state.pool, &kinds, mode, &query, limit, &filters).await?;
    let mut approximate = false;
    if results.is_empty() && query.chars().count() >= 3 {
        results = close_titles(&state.pool, &kinds, &query, limit, &filters).await?;
        approximate = !results.is_empty();
    }
    for hit in &mut results {
        hit.snippet = plain(&hit.snippet);
    }
    Ok(Json(SearchResults {
        query,
        approximate,
        results,
    }))
}

/// The best rows of all `kinds`. Every value is bound here, also the ones no condition uses.
async fn rows(
    db: impl PgExecutor<'_>,
    kinds: &[&str],
    mode: Mode,
    query: &str,
    limit: i64,
    filters: &Filters,
) -> Result<Vec<Hit>, sqlx::Error> {
    sqlx::query_as(AssertSqlSafe(search_all_sql(kinds, mode, filters)))
        .bind(query)
        .bind(limit)
        .bind(filters.from)
        .bind(filters.to)
        .bind(filters.source)
        .bind(&filters.category)
        .bind(&filters.tag)
        .fetch_all(db)
        .await
}

/// The titles closest to `query`, the closest first. Nothing without `pg_trgm`, which is optional.
async fn close_titles(
    pool: &PgPool,
    kinds: &[&str],
    query: &str,
    limit: i64,
    filters: &Filters,
) -> Result<Vec<Hit>, AppError> {
    // Without the inbox, as before: its titles have a trigram index only since 0021, and nobody has asked for this yet.
    let kinds: Vec<&str> = kinds.iter().copied().filter(|k| *k != "inbox").collect();
    if kinds.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = pool.begin().await?;
    let installed: bool = sqlx::query_scalar("SELECT to_regoperator('<%(text,text)') IS NOT NULL")
        .fetch_one(&mut *tx)
        .await?;
    if !installed {
        return Ok(Vec::new());
    }
    // LOCAL: the connection goes back to the pool with its usual threshold.
    sqlx::query("SET LOCAL pg_trgm.word_similarity_threshold = 0.45")
        .execute(&mut *tx)
        .await?;
    let limit = limit.min(CLOSE_LIMIT);
    let found = rows(&mut *tx, &kinds, Mode::Close, query, limit, filters).await?;
    tx.commit().await?;
    Ok(found)
}

/// One line without any `<` or `>`: the complete tags are already gone, a cut one may be left.
fn plain(raw: &str) -> String {
    let text = raw.replace(['<', '>'], " ");
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(SNIPPET).collect()
}

/// The text shown for a task, as in `TASK_SELECT`: without a description of its own, the text of its item.
const TASK_BODY: &str =
    "coalesce(description, (SELECT body_md FROM items WHERE items.id = tasks.item_id))";

/// The best rows of one kind. $1: text; $2: limit; $3 to $7: `filters`. `lead` and `body` give the snippet.
fn kind_sql(kind: &str, mode: Mode, filters: &Filters) -> String {
    // Words use the stored vector, and the title for a part of a word. With a sign, also the whole text as written.
    let found = |search: &str, title: &str, rest: &[&str]| {
        if mode == Mode::Close {
            return format!("fold_text($1) <% fold_text({title})");
        }
        let mut columns = vec![title];
        if mode == Mode::Written {
            columns.extend(rest);
        }
        search_sql("$1", search, &columns)
    };
    let rank = |search: &str, title: &str, rest: &[&str]| {
        if mode == Mode::Close {
            return format!("word_similarity(fold_text($1), fold_text({title}))");
        }
        if mode == Mode::Words {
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
                    NULL AS lead, {TASK_BODY} AS body, {} AS rank
             FROM tasks WHERE trashed_at IS NULL AND NOT purged AND {}",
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
            let text = search_sql("$1", "i.search", if mode == Mode::Written { &written } else { &[] });
            let written = ["own.summary", "own.body_md"];
            // The title first. « C++ » written in the text only counts even if the title has the word « C ».
            let in_text = if mode == Mode::Written {
                format!(
                    "{} IS NOT TRUE AND ({by_title} IS NOT TRUE OR {} IS TRUE)",
                    literal_sql("$1", &["d.title"]),
                    literal_sql("$1", &written)
                )
            } else {
                format!("{by_title} IS NOT TRUE")
            };
            let by_text = if mode == Mode::Close {
                "false".to_owned()
            } else {
                format!(
                    "d.id = ANY(ARRAY(
                        SELECT max(l.id) FROM items i JOIN documents l ON l.item_id = i.id
                        WHERE {text} GROUP BY i.id))"
                )
            };
            let rank = format!(
                "greatest({}, {})",
                rank("d.search", "d.title", &[]),
                // The title of the item (weight A) is not always the title shown: it does not count here.
                rank("ts_filter(own.search, '{b,c,d}')", "d.title", &written)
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
                   AND ({by_title} OR {by_text})"
            )
        }
        "events" => format!(
            "SELECT 'event' AS kind, id, title, category, false AS in_text, start_at, NULL::timestamptz AS due_at,
                    location AS lead, description AS body, {} AS rank
             FROM events WHERE trashed_at IS NULL AND NOT purged AND NOT archived AND NOT hidden AND {}",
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
    // Before the limit: a row that fits the filters is found whatever its rank.
    let filters = filters.sql(kind);
    format!("({select}{filters} ORDER BY rank DESC, id DESC LIMIT $2)")
}

/// The best rows of all `kinds`. The snippets are computed last, for the rows returned only.
fn search_all_sql(kinds: &[&str], mode: Mode, filters: &Filters) -> String {
    let rows: Vec<String> = kinds
        .iter()
        .map(|kind| kind_sql(kind, mode, filters))
        .collect();
    // One language at a time: English when the French stems do not find the words.
    // No start and stop marks: plain text.
    let options = r#"'StartSel="", StopSel="", MaxWords=30, MinWords=12'"#;
    let text = "left(body, 145000)";
    let headline = format!(
        "coalesce(CASE WHEN to_tsvector('public.helvyx_fr', {text}) @@ (SELECT search_query($1))
             THEN ts_headline('public.helvyx_fr', {text}, (SELECT search_query($1)), {options})
             ELSE ts_headline('public.helvyx_english', {text}, plainto_tsquery('public.helvyx_english', $1), {options})
         END, left(body, 300))"
    );
    let snippet = match mode {
        Mode::Words => headline,
        Mode::Close => "left(body, 300)".to_owned(),
        Mode::Written => {
            // Folding makes « œ » two letters. The folded lengths of the pieces of 150 characters give the piece
            // with the match, so the snippet starts 60 to 210 characters before it.
            let at = "strpos(fold_text(body), fold_text($1))";
            format!(
                "CASE WHEN {at} > 0 THEN (
                     SELECT substr(body, greatest(1, count(*)::int * 150 - 59), 300)
                     FROM (SELECT sum(length(fold_text(piece[1]))) OVER (ORDER BY nth) AS folded
                           FROM regexp_matches(body, '.{{1,150}}', 'g') WITH ORDINALITY AS t(piece, nth)) AS pieces
                     WHERE folded < {at})
                 ELSE {headline} END"
            )
        }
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
            let sql = format!(
                "EXPLAIN {}",
                search_all_sql(&[kind], Mode::Words, &Filters::default())
            );
            let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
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

    /// With a sign, one column without an index is enough to read the whole table.
    #[tokio::test]
    async fn a_word_with_a_sign_reads_its_indexes() {
        let pool = helvyx_core::testdb::pool().await;
        sqlx::raw_sql(
            "INSERT INTO tasks (title, description, labels)
                 SELECT md5(i::text), repeat(md5(i::text) || ' ', 20), '[\"cours\"]' FROM generate_series(1, 3000) i;
             INSERT INTO notes (title, body_md, tags)
                 SELECT md5(i::text), repeat(md5(i::text) || ' ', 20), '[\"cours\"]' FROM generate_series(1, 3000) i;
             INSERT INTO events (uid, title, start_at, location, description)
                 SELECT 'e' || i, md5(i::text), now(), 'B 204', repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
             INSERT INTO items (external_id, kind, title, summary, body_md)
                 SELECT 'i' || i, 'document', md5(i::text), 'Cours', repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
             INSERT INTO documents (item_id, title, path, sha256) SELECT id, title, 'p', 'h' FROM items;",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("VACUUM ANALYZE").execute(&pool).await.unwrap();
        for (kind, table, indexes) in [
            ("tasks", "tasks", vec!["title", "description", "labels"]),
            ("notes", "notes", vec!["title", "body", "tags"]),
            ("events", "events", vec!["title", "location", "description"]),
            ("documents", "items", vec!["summary", "body"]),
        ] {
            let plan = async |text: &str| {
                let sql = format!(
                    "EXPLAIN {}",
                    search_all_sql(&[kind], Mode::Written, &Filters::default())
                );
                let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
                    .bind(text)
                    .bind(20_i64)
                    .fetch_all(&pool)
                    .await
                    .unwrap();
                plan.join("\n")
            };
            // No trigram: the index would give every row.
            let whole = plan("C++").await;
            assert!(!whole.contains(&format!("{table}_title_trgm")), "{whole}");
            assert!(whole.contains(&format!("Seq Scan on {table}")), "{whole}");
            let plan = plan("doc-32").await;
            for index in indexes {
                let scan = format!("Bitmap Index Scan on {table}_{index}_trgm");
                assert!(plan.contains(&scan), "{scan}: {plan}");
            }
            assert!(!plan.contains(&format!("Seq Scan on {table}")), "{plan}");
        }
    }

    /// The query of the endpoint for close titles, with its threshold.
    #[tokio::test]
    async fn the_close_titles_read_their_indexes() {
        let pool = helvyx_core::testdb::pool().await;
        sqlx::raw_sql(
            "INSERT INTO tasks (title) SELECT md5(i::text) FROM generate_series(1, 5000) i;
             INSERT INTO notes (title) SELECT md5(i::text) FROM generate_series(1, 5000) i;
             INSERT INTO documents (title, path, sha256) SELECT md5(i::text), 'p', 'h' FROM generate_series(1, 5000) i;
             INSERT INTO events (uid, title, start_at) SELECT 'e' || i, md5(i::text), now() FROM generate_series(1, 5000) i;",
        )
        .execute(&pool)
        .await
        .unwrap();
        // Also empties the waiting list of the GIN indexes, as autovacuum does: the insert above leaves it full.
        sqlx::query("VACUUM ANALYZE").execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL pg_trgm.word_similarity_threshold = 0.45")
            .execute(&mut *tx)
            .await
            .unwrap();
        for kind in ["tasks", "notes", "documents", "events"] {
            let sql = format!(
                "EXPLAIN {}",
                search_all_sql(&[kind], Mode::Close, &Filters::default())
            );
            let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
                .bind("photosyntese")
                .bind(CLOSE_LIMIT)
                .fetch_all(&mut *tx)
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert!(
                plan.contains(&format!("Bitmap Index Scan on {kind}_title_trgm")),
                "{plan}"
            );
        }
    }
}

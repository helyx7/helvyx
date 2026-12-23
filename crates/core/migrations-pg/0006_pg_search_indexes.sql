-- Ranked search, and indexes for the lists every page asks for.

-- A word of the title weighs more (A) than a tag (B), and a tag more than the text (D). The three limits add
-- up to the 150 000 characters of search_vector: one tsvector holds 1 MB at most.
-- Names are qualified: a restore computes the stored columns with an empty search_path.
CREATE FUNCTION search_ranked(title text, tags text, body text) RETURNS tsvector
LANGUAGE sql IMMUTABLE AS $$
    SELECT setweight(public.search_vector(left(coalesce(title, ''), 1000)), 'A')
        || setweight(public.search_vector(left(coalesce(tags, ''), 4000)), 'B')
        || public.search_vector(left(coalesce(body, ''), 145000))
$$;

-- As in 0001, without a stem equal to its word: the prefix already finds it, and ts_rank gives 0 to
-- 'ech':* | 'ech' (it keeps one of the two, without the prefix).
CREATE OR REPLACE FUNCTION search_query(raw text) RETURNS tsquery
LANGUAGE plpgsql STABLE AS $$
DECLARE
    word text;
    term tsquery;
    stem tsquery;
    out  tsquery;
BEGIN
    FOREACH word IN ARRAY regexp_split_to_array(trim(public.search_words(left(raw, 1000))), '\s+') LOOP
        CONTINUE WHEN word = '';
        term := to_tsquery('public.helvyx_simple', quote_literal(left(word, 200)) || ':*');
        CONTINUE WHEN numnode(term) = 0;
        stem := plainto_tsquery('public.helvyx_fr', left(word, 200));
        IF numnode(stem) > 0 AND stem::text || ':*' <> term::text THEN
            term := term || stem;
        END IF;
        out := CASE WHEN out IS NULL THEN term ELSE out && term END;
    END LOOP;
    RETURN out;
END
$$;

-- Stored: the rank reads the vector of every row found, and computing one takes about 1 ms for a note.
ALTER TABLE notes ADD COLUMN search tsvector GENERATED ALWAYS AS (search_ranked(title, tags, body_md)) STORED;
DROP INDEX notes_search;
CREATE INDEX notes_search ON notes USING gin (search);

ALTER TABLE tasks ADD COLUMN search tsvector GENERATED ALWAYS AS (search_ranked(title, '', description)) STORED;
CREATE INDEX tasks_search ON tasks USING gin (search);

ALTER TABLE documents ADD COLUMN search tsvector GENERATED ALWAYS AS (search_ranked(title, '', '')) STORED;
CREATE INDEX documents_search ON documents USING gin (search);

-- The inbox is a few rows among all the items ever imported. Same condition as INBOX_WHERE.
CREATE INDEX items_inbox ON items (status, fetched_at)
    WHERE status IN ('new', 'read') AND kind NOT IN ('document', 'note');

-- sync_runs grows with every sync: the last success of a source, and the recent errors.
CREATE INDEX sync_runs_ok ON sync_runs (source_id, finished_at) WHERE status = 'ok';
CREATE INDEX sync_runs_errors ON sync_runs (started_at) WHERE status = 'error';

-- Optional, as in 0005: speed only, for a search inside a word.
DO $$
BEGIN
    CREATE INDEX tasks_description_trgm ON tasks USING gin (public.fold_text(description) gin_trgm_ops);
    CREATE INDEX documents_title_trgm ON documents USING gin (public.fold_text(title) gin_trgm_ops);
EXCEPTION WHEN insufficient_privilege OR undefined_file OR feature_not_supported OR undefined_object THEN
    RAISE NOTICE 'pg_trgm absent: text search stays without its indexes';
END
$$;

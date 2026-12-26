-- Search in events, in the labels of tasks, and a stored vector for items (ADR-021).
-- Every name is qualified: a restore computes the stored columns with an empty search_path.

ALTER TABLE public.events ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, coalesce(location, ''), coalesce(description, ''))) STORED;
CREATE INDEX events_search ON public.events USING gin (search);

-- The labels were missing. PostgreSQL 17 can change the expression in place, older versions cannot.
DROP INDEX public.tasks_search;
ALTER TABLE public.tasks DROP COLUMN search;
ALTER TABLE public.tasks ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, labels, description)) STORED;
CREATE INDEX tasks_search ON public.tasks USING gin (search);

-- Stored: ts_rank reads the vector of every row found.
DROP INDEX public.items_search;
ALTER TABLE public.items ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, coalesce(summary, ''), coalesce(body_md, ''))) STORED;
CREATE INDEX items_search ON public.items USING gin (search);

-- Optional, as in 0005: speed only, for a search inside a word.
DO $$
BEGIN
    CREATE INDEX events_title_trgm ON public.events USING gin (public.fold_text(title) public.gin_trgm_ops);
    CREATE INDEX notes_title_trgm ON public.notes USING gin (public.fold_text(title) public.gin_trgm_ops);
EXCEPTION WHEN insufficient_privilege OR undefined_file OR feature_not_supported OR undefined_object THEN
    RAISE NOTICE 'pg_trgm absent: text search stays without its indexes';
END
$$;

-- Time spans and folded text (accents and case) that an index can use.
-- Every name inside a function is qualified: a restore and an index build run with an empty search_path.

-- An event without an end, or whose end is before its start, is one instant. The end is not part of the span.
CREATE FUNCTION event_span(start_at timestamptz, end_at timestamptz) RETURNS tstzrange
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE WHEN end_at > start_at THEN tstzrange(start_at, end_at, '[)') ELSE tstzrange(start_at, start_at, '[]') END
$$;

-- « Études » and "etudes" are the same text. IMMUTABLE holds while unaccent.rules does not change.
CREATE FUNCTION fold_text(raw text) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT lower(public.unaccent('public.unaccent'::regdictionary, raw))
$$;

-- NULL when the text is not JSON. PL/pgSQL on purpose: PostgreSQL 18 computes the cast of a SQL function
-- while planning it, before the check, and a damaged value is then an error.
CREATE FUNCTION json_or_null(raw text) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE AS $$
BEGIN
    IF pg_input_is_valid(raw, 'jsonb') THEN
        RETURN raw::jsonb;
    END IF;
    RETURN NULL;
END
$$;

-- Same results as before, now safe on PostgreSQL 18.
CREATE OR REPLACE FUNCTION json_list(raw text) RETURNS SETOF text
LANGUAGE sql STABLE AS $$
    SELECT jsonb_array_elements_text(
        CASE WHEN jsonb_typeof(public.json_or_null(raw)) = 'array' THEN public.json_or_null(raw) ELSE '[]' END)
$$;

CREATE OR REPLACE FUNCTION json_field(raw text, field text) RETURNS text
LANGUAGE sql STABLE AS $$
    SELECT public.json_or_null(raw) ->> field
$$;

CREATE INDEX events_span ON events USING gist (event_span(start_at, end_at));
CREATE INDEX events_recurring ON events (start_at) WHERE rrule IS NOT NULL;
-- The same event in two calendars: same start, same title.
CREATE INDEX events_same ON events (start_at, md5(fold_text(title)));

-- Optional: speed only. Without it the same query reads the whole table and gives the same rows.
DO $$
BEGIN
    CREATE EXTENSION IF NOT EXISTS pg_trgm;
    CREATE INDEX tasks_title_trgm ON tasks USING gin (fold_text(title) gin_trgm_ops);
EXCEPTION WHEN insufficient_privilege OR undefined_file OR feature_not_supported OR undefined_object THEN
    RAISE NOTICE 'pg_trgm absent: text search stays without its index';
END
$$;

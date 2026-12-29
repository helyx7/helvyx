-- A search for a word with a sign (« doc-32 ») also looks for the text as written in every column. One column without an
-- index was enough to read and fold every text of the table (ADR-029).
-- Every name is qualified: a restore builds the indexes with an empty search_path.

-- The folded elements of a JSON list, as one text that an index can use. A text in one element is also in this one; the
-- query still checks the elements one by one.
CREATE FUNCTION public.fold_list(raw text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
    SELECT coalesce(string_agg(public.fold_text(value), E'\n'), '') FROM public.json_list(raw) AS value
$$;

-- Optional, as in 0005: speed only, the same rows without it.
DO $$
BEGIN
    CREATE INDEX tasks_labels_trgm ON public.tasks USING gin (public.fold_list(labels) public.gin_trgm_ops);
    CREATE INDEX notes_body_trgm ON public.notes USING gin (public.fold_text(body_md) public.gin_trgm_ops);
    CREATE INDEX notes_tags_trgm ON public.notes USING gin (public.fold_list(tags) public.gin_trgm_ops);
    CREATE INDEX events_location_trgm ON public.events USING gin (public.fold_text(location) public.gin_trgm_ops);
    CREATE INDEX events_description_trgm ON public.events USING gin (public.fold_text(description) public.gin_trgm_ops);
    CREATE INDEX items_title_trgm ON public.items USING gin (public.fold_text(title) public.gin_trgm_ops);
    CREATE INDEX items_summary_trgm ON public.items USING gin (public.fold_text(summary) public.gin_trgm_ops);
    CREATE INDEX items_body_trgm ON public.items USING gin (public.fold_text(body_md) public.gin_trgm_ops);
EXCEPTION WHEN insufficient_privilege OR undefined_file OR feature_not_supported OR undefined_object THEN
    RAISE NOTICE 'pg_trgm absent: text search stays without its indexes';
END
$$;

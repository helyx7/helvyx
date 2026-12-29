-- Lists of labels: parsed twice instead of four times, and checked in events and items too (#165, ADR-028).
-- Every name is qualified: a restore runs with an empty search_path.

-- Same results as in 0005. OFFSET 0 keeps the subquery apart: otherwise json_or_null runs again for each use of list.
CREATE OR REPLACE FUNCTION public.json_list(raw text) RETURNS SETOF text
LANGUAGE sql STABLE AS $$
    SELECT jsonb_array_elements_text(list)
    FROM (SELECT public.json_or_null(raw) AS list OFFSET 0) AS t
    WHERE jsonb_typeof(list) = 'array'
$$;

-- Clean first, as in 0012: upgrading an existing database never fails at startup. json_list() already read a damaged
-- list as empty.
UPDATE public.events SET labels = '[]' WHERE NOT (labels IS JSON ARRAY);
UPDATE public.items SET labels = '[]' WHERE NOT (labels IS JSON ARRAY);

ALTER TABLE public.events ADD CONSTRAINT events_labels_json_array CHECK (labels IS JSON ARRAY);
ALTER TABLE public.items ADD CONSTRAINT items_labels_json_array CHECK (labels IS JSON ARRAY);

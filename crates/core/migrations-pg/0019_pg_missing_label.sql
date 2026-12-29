-- « Gone from its note » is only the column source_missing_since (0004). Up to now a French label in tasks.labels said
-- it too: it goes from the tasks in that state, and stays where a user wrote it (#196). The search column follows.
-- json_or_null: a text that jsonb refuses (\u0000, a lone surrogate) stays as it is and does not stop the server.
UPDATE public.tasks SET labels = (public.json_or_null(labels) - 'absente de la note')::text
WHERE source_missing_since IS NOT NULL
  AND jsonb_exists(public.json_or_null(labels), 'absente de la note');

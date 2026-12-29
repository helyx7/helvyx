-- « Gone from its note » is only the column source_missing_since (0004). Up to now a French label in tasks.labels said
-- it too: it goes from the tasks in that state, and stays where a user wrote it (#196). The search column follows.
UPDATE public.tasks SET labels = (labels::jsonb - 'absente de la note')::text
WHERE source_missing_since IS NOT NULL
  AND jsonb_exists(labels::jsonb, 'absente de la note');

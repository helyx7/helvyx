-- Partial indexes for the dashboard and for the notes of a document, and JSON lists checked by the database.
-- Every name is qualified: a restore runs with an empty search_path.

-- "Recent" on the dashboard: the last rows of a table that only grows.
CREATE INDEX items_active_fetched ON public.items (fetched_at DESC, id DESC)
    WHERE status NOT IN ('trashed', 'purged');
-- Without it, deleting a document reads every note (ON DELETE SET NULL).
CREATE INDEX notes_document_id ON public.notes (document_id) WHERE document_id IS NOT NULL;

-- Clean first, so that upgrading an existing database never fails at startup. json_list() already
-- read a damaged list as empty.
UPDATE public.notes SET tags = '[]' WHERE tags IS NULL OR NOT (tags IS JSON ARRAY);
UPDATE public.tasks SET labels = '[]' WHERE labels IS NULL OR NOT (labels IS JSON ARRAY);

ALTER TABLE public.notes ADD CONSTRAINT notes_tags_json_array CHECK (tags IS JSON ARRAY);
ALTER TABLE public.tasks ADD CONSTRAINT tasks_labels_json_array CHECK (labels IS JSON ARRAY);

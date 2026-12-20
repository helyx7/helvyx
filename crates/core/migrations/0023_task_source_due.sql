-- Which date wins when the source changes (#81, ADR « Échéance : à qui appartient la date »).
-- tasks.source_due_at = the last due date the source gave for this task. The sync
-- compares it with tasks.due_at (as instants): equal means the user never changed
-- the date, so a new source date is applied; different means the user owns it.
ALTER TABLE tasks ADD COLUMN source_due_at TEXT;

UPDATE tasks SET source_due_at = (SELECT i.due_at FROM items i WHERE i.id = tasks.item_id)
WHERE item_id IS NOT NULL AND origin = 'source';

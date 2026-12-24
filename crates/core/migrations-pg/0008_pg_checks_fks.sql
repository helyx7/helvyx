-- CHECK constraints on status/origin/priority columns and foreign keys on notifications (#135).
-- Clean legacy/orphan rows first so upgrading an existing database never fails at startup.

UPDATE notifications SET task_id = NULL
    WHERE task_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.id = task_id);
UPDATE notifications SET event_id = NULL
    WHERE event_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM events e WHERE e.id = event_id);
UPDATE notifications SET priority = LEAST(GREATEST(priority, 1), 5)
    WHERE priority NOT BETWEEN 1 AND 5;
UPDATE notifications SET status = 'failed'
    WHERE status NOT IN ('pending', 'sending', 'sent', 'skipped', 'failed');

UPDATE items SET status = 'archived'
    WHERE status NOT IN ('new', 'read', 'sorted', 'archived', 'trashed', 'purged');
UPDATE items SET priority = LEAST(GREATEST(priority, 0), 3)
    WHERE priority NOT BETWEEN 0 AND 3;

UPDATE tasks SET priority = LEAST(GREATEST(priority, 0), 3)
    WHERE priority NOT BETWEEN 0 AND 3;
-- Back in the lists, where the user sees it.
UPDATE tasks SET status = 'open'
    WHERE status NOT IN ('open', 'late', 'done', 'dismissed');
-- As before: anything but 'manual' keeps a tombstone when it is deleted for good.
UPDATE tasks SET origin = 'source'
    WHERE origin NOT IN ('source', 'manual');

UPDATE sync_runs SET status = 'error'
    WHERE status NOT IN ('running', 'ok', 'error');
-- Unknown until the next sync.
UPDATE sources SET last_status = NULL
    WHERE last_status NOT IN ('ok', 'error');

CREATE INDEX notifications_event ON notifications(event_id);

ALTER TABLE notifications
    ADD CONSTRAINT notifications_task_id_fkey
        FOREIGN KEY (task_id) REFERENCES tasks(id) ON DELETE SET NULL,
    ADD CONSTRAINT notifications_event_id_fkey
        FOREIGN KEY (event_id) REFERENCES events(id) ON DELETE SET NULL,
    ADD CONSTRAINT notifications_status_check
        CHECK (status IN ('pending', 'sending', 'sent', 'skipped', 'failed')),
    ADD CONSTRAINT notifications_priority_check
        CHECK (priority BETWEEN 1 AND 5);

ALTER TABLE items
    ADD CONSTRAINT items_status_check
        CHECK (status IN ('new', 'read', 'sorted', 'archived', 'trashed', 'purged')),
    ADD CONSTRAINT items_priority_check
        CHECK (priority BETWEEN 0 AND 3);

ALTER TABLE tasks
    ADD CONSTRAINT tasks_status_check
        CHECK (status IN ('open', 'late', 'done', 'dismissed')),
    ADD CONSTRAINT tasks_origin_check
        CHECK (origin IN ('source', 'manual')),
    ADD CONSTRAINT tasks_priority_check
        CHECK (priority BETWEEN 0 AND 3);

ALTER TABLE sync_runs
    ADD CONSTRAINT sync_runs_status_check
        CHECK (status IN ('running', 'ok', 'error'));

ALTER TABLE sources
    ADD CONSTRAINT sources_last_status_check
        CHECK (last_status IS NULL OR last_status IN ('ok', 'error'));

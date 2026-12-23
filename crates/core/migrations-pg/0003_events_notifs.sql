-- NULL: the setting shared by every event; '{}': no reminder; {1440,30}: both, in minutes before.
-- reminder_minutes, the single reminder of before, is read while this is NULL.
ALTER TABLE events ADD COLUMN reminders bigint[];
-- Link of a meeting or a page (http or https). Shown after login, never put in a push.
ALTER TABLE events ADD COLUMN url text;

-- The occurrence a push is about: its buttons act on it alone.
ALTER TABLE notifications ADD COLUMN occurrence_start timestamptz;

ALTER TABLE notification_actions ALTER COLUMN task_id DROP NOT NULL;
ALTER TABLE notification_actions
    ADD COLUMN event_id         bigint REFERENCES events(id) ON DELETE CASCADE,
    ADD COLUMN occurrence_start timestamptz,
    ADD CONSTRAINT notification_actions_target CHECK (
        num_nonnulls(task_id, event_id) = 1 AND (event_id IS NULL) = (occurrence_start IS NULL));
CREATE INDEX notification_actions_event ON notification_actions(event_id, occurrence_start);

-- « Ignorer » on a push: no more reminder for this occurrence. The event itself stays.
CREATE TABLE event_reminder_dismissals (
    event_id         bigint NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    occurrence_start timestamptz NOT NULL,
    PRIMARY KEY (event_id, occurrence_start)
);

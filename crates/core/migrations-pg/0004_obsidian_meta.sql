-- Tasks read in Obsidian notes: `scheduled` and `start` days, and since when the line is no
-- longer in its note. The line as written stays in items.raw.
ALTER TABLE tasks
    ADD COLUMN scheduled_date       date,
    ADD COLUMN start_date           date,
    ADD COLUMN source_missing_since timestamptz;

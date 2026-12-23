-- The time span of an event, stored: a range query and its index read a plain column.
-- The function is qualified: a restore computes the column with an empty search_path.
-- No EXCLUDE constraint: two events may overlap, the agenda marks them.
DROP INDEX events_span;
ALTER TABLE events ADD COLUMN span tstzrange
    GENERATED ALWAYS AS (public.event_span(start_at, end_at)) STORED;
CREATE INDEX events_span ON events USING gist (span);

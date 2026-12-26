-- Time zone a synced series is repeated in (#142): an IANA name, 'UTC' for a start written in UTC.
-- NULL: the time zone of the user (events made in Helvyx, whole days, times without a zone).
ALTER TABLE public.events ADD COLUMN rrule_tz text;

-- The next sync fills it. A calendar that answers "304 Not Modified" would not be read again.
UPDATE public.sources SET http_etag = NULL, http_last_modified = NULL WHERE kind IN ('ics', 'caldav');

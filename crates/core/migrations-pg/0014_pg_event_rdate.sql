-- The calendar gives extra dates one by one (RDATE), which Helvyx does not read (#143): the event says so.
ALTER TABLE public.events ADD COLUMN has_rdate boolean NOT NULL DEFAULT false;

-- The next sync fills it. A calendar that answers "304 Not Modified" would not be read again.
UPDATE public.sources SET http_etag = NULL, http_last_modified = NULL WHERE kind IN ('ics', 'caldav');

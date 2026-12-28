-- Extra dates of a series given one by one (RDATE, #143): JSON array of RFC 3339 instants, as `exdates`.
-- `has_rdate` now means that some of them could not be read (a PERIOD): the event says so.
ALTER TABLE public.events ADD COLUMN rdates text;
-- As `events_recurring`: a period of the Agenda reads these series without a scan of the table.
CREATE INDEX events_rdates ON public.events (start_at) WHERE rdates IS NOT NULL;

-- The next sync fills it. A calendar that answers "304 Not Modified" would not be read again.
UPDATE public.sources SET http_etag = NULL, http_last_modified = NULL WHERE kind IN ('ics', 'caldav');

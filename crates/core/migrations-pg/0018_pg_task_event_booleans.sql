-- The 0/1 flags of tasks and events become real booleans (#135), as sources.enabled in 0009.
-- Every name is qualified: a restore runs with an empty search_path.

-- Never written by Helvyx, but accepted until now: another number counts as 1. First, so that the triggers also
-- fill the dates of an all-day row.
UPDATE public.events SET all_day = 1 WHERE all_day NOT IN (0, 1);
UPDATE public.tasks SET due_all_day = 1 WHERE due_all_day NOT IN (0, 1);

-- A column named by a trigger cannot change its type: both triggers are made again below.
DROP TRIGGER events_dates ON public.events;
DROP TRIGGER tasks_dates ON public.tasks;

-- One ALTER TABLE per table: it is rewritten once.
ALTER TABLE public.events
    ALTER COLUMN all_day DROP DEFAULT,
    ALTER COLUMN all_day TYPE boolean USING (all_day <> 0),
    ALTER COLUMN all_day SET DEFAULT false,
    ALTER COLUMN hidden DROP DEFAULT,
    ALTER COLUMN hidden TYPE boolean USING (hidden <> 0),
    ALTER COLUMN hidden SET DEFAULT false,
    ALTER COLUMN manual DROP DEFAULT,
    ALTER COLUMN manual TYPE boolean USING (manual <> 0),
    ALTER COLUMN manual SET DEFAULT false,
    ALTER COLUMN archived DROP DEFAULT,
    ALTER COLUMN archived TYPE boolean USING (archived <> 0),
    ALTER COLUMN archived SET DEFAULT false,
    ALTER COLUMN purged DROP DEFAULT,
    ALTER COLUMN purged TYPE boolean USING (purged <> 0),
    ALTER COLUMN purged SET DEFAULT false;

ALTER TABLE public.tasks
    ALTER COLUMN managed_by_source DROP DEFAULT,
    ALTER COLUMN managed_by_source TYPE boolean USING (managed_by_source <> 0),
    ALTER COLUMN managed_by_source SET DEFAULT true,
    ALTER COLUMN due_all_day DROP DEFAULT,
    ALTER COLUMN due_all_day TYPE boolean USING (due_all_day <> 0),
    ALTER COLUMN due_all_day SET DEFAULT false,
    ALTER COLUMN purged DROP DEFAULT,
    ALTER COLUMN purged TYPE boolean USING (purged <> 0),
    ALTER COLUMN purged SET DEFAULT false;

CREATE OR REPLACE FUNCTION public.events_dates() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.start_date := CASE WHEN NEW.all_day THEN public.user_date(NEW.start_at) END;
    NEW.end_date := CASE WHEN NEW.all_day THEN public.user_date(NEW.end_at) END;
    RETURN NEW;
END
$$;
CREATE TRIGGER events_dates
    BEFORE INSERT OR UPDATE OF start_at, end_at, all_day, start_date, end_date ON public.events
    FOR EACH ROW EXECUTE FUNCTION public.events_dates();

CREATE OR REPLACE FUNCTION public.tasks_dates() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.due_date := CASE WHEN NEW.due_all_day THEN public.user_date(NEW.due_at) END;
    RETURN NEW;
END
$$;
CREATE TRIGGER tasks_dates
    BEFORE INSERT OR UPDATE OF due_at, due_all_day, due_date ON public.tasks
    FOR EACH ROW EXECUTE FUNCTION public.tasks_dates();

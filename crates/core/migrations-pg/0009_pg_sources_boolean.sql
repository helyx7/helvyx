-- Convert sources.enabled from 0/1 bigint to real boolean (#135).
ALTER TABLE sources
    ALTER COLUMN enabled DROP DEFAULT,
    ALTER COLUMN enabled TYPE boolean USING (enabled <> 0),
    ALTER COLUMN enabled SET DEFAULT true,
    ALTER COLUMN enabled SET NOT NULL;

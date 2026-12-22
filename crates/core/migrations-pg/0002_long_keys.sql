-- A btree index entry holds 2704 bytes at most; a feed's own ids (guid, URL, UID) have no limit.
-- Same answer as sources_kind_config: the hash is unique, whatever the length of the text.
ALTER TABLE items DROP CONSTRAINT items_source_id_external_id_key;
CREATE UNIQUE INDEX items_source_external ON items (source_id, md5(external_id));
ALTER TABLE events DROP CONSTRAINT events_uid_key;
CREATE UNIQUE INDEX events_uid ON events (md5(uid));
DROP INDEX items_category;
CREATE INDEX items_category ON items USING hash (category);

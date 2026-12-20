-- Links between events, documents and notes.
-- A note points to at most one event; an event can hold any number of documents.
ALTER TABLE notes ADD COLUMN event_id INTEGER REFERENCES events(id) ON DELETE SET NULL;
ALTER TABLE notes ADD COLUMN category TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS notes_event ON notes(event_id);

CREATE TABLE IF NOT EXISTS event_documents (
    event_id    INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
    PRIMARY KEY (event_id, document_id)
);
CREATE INDEX IF NOT EXISTS event_documents_doc ON event_documents(document_id);

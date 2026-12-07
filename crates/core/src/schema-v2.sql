ALTER TABLE cards ADD COLUMN external_path TEXT CHECK (
    external_path IS NULL OR (own_path IS NULL AND length(external_path) > 0)
);

CREATE UNIQUE INDEX unique_owned_content ON cards(fingerprint)
    WHERE own_path IS NOT NULL AND fingerprint IS NOT NULL;
CREATE UNIQUE INDEX unique_owned_path ON cards(own_path) WHERE own_path IS NOT NULL;
CREATE INDEX external_content ON cards(fingerprint) WHERE own_path IS NULL;
CREATE INDEX archived_content ON cards(archived_fingerprint) WHERE state = 'archived';

CREATE TABLE tags (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    normalized_name TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE manual_collections (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL
) STRICT;
CREATE TABLE card_tags (
    card_id TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (card_id, tag_id)
) STRICT;
CREATE TABLE collection_cards (
    collection_id TEXT NOT NULL REFERENCES manual_collections(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    PRIMARY KEY (collection_id, card_id)
) STRICT;
CREATE TABLE pending_file_operation (
    singleton INTEGER NOT NULL PRIMARY KEY CHECK (singleton = 1),
    intent TEXT NOT NULL CHECK (json_valid(intent) AND json_type(intent) = 'object')
) STRICT;

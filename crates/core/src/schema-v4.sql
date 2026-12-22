CREATE TABLE sources (
    id TEXT NOT NULL PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    generation INTEGER NOT NULL DEFAULT 1 CHECK (generation > 0),
    availability TEXT NOT NULL DEFAULT 'unverified' CHECK (availability IN ('unverified','online','root_offline','permission_denied'))
) STRICT;
CREATE TABLE source_files (
    source_id TEXT NOT NULL REFERENCES sources(id),
    path TEXT NOT NULL,
    card_id TEXT NOT NULL REFERENCES cards(id),
    file_identity TEXT,
    fingerprint TEXT,
    availability TEXT NOT NULL DEFAULT 'unverified'
        CHECK (availability IN ('available', 'missing', 'root_offline', 'permission_denied', 'unverified')),
    PRIMARY KEY (source_id, path)
) STRICT;
CREATE INDEX source_files_by_card ON source_files(card_id);
CREATE TABLE notifications (
    id TEXT NOT NULL PRIMARY KEY,
    card_id TEXT REFERENCES cards(id),
    source_id TEXT REFERENCES sources(id),
    kind TEXT NOT NULL,
    path TEXT NOT NULL,
    unread INTEGER NOT NULL DEFAULT 1 CHECK (unread IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;

CREATE TABLE library (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL CHECK (length(id) = 32 AND id NOT GLOB '*[^0-9a-f]*'),
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision >= 0),
    settings TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(settings) AND json_type(settings) = 'object')
) STRICT;

CREATE TABLE cards (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    original_name TEXT,
    note TEXT NOT NULL DEFAULT '',
    favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    media_type TEXT,
    byte_size INTEGER CHECK (byte_size >= 0),
    width INTEGER CHECK (width > 0),
    height INTEGER CHECK (height > 0),
    duration_ms INTEGER CHECK (duration_ms >= 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    modified_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    state TEXT NOT NULL CHECK (state IN ('available', 'missing', 'source_unavailable', 'archived')),
    state_reason TEXT,
    own_path TEXT CHECK (
        substr(own_path, 1, 6) = 'media/'
        AND instr(own_path || '/', '//') = 0
        AND instr(own_path || '/', '/./') = 0
        AND instr(own_path || '/', '/../') = 0
        AND instr(own_path, char(92)) = 0
        AND instr(own_path, ':') = 0
        AND instr(own_path, char(0)) = 0
    ),
    fingerprint TEXT,
    archived_fingerprint TEXT
) STRICT;

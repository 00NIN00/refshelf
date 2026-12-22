-- A v5 catalog may already contain an old path after the active external
-- content changed.  Its original fingerprint cannot be inferred safely.
ALTER TABLE cards ADD COLUMN last_own_fingerprint TEXT;

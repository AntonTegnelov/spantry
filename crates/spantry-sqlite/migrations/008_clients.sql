CREATE TABLE clients (
    name TEXT PRIMARY KEY,
    access TEXT NOT NULL CHECK (access IN ('full', 'agent')),
    added_on TEXT NOT NULL,
    -- The SHA-256 of the client's key; the key itself is never stored.
    fingerprint TEXT NOT NULL UNIQUE
) STRICT;

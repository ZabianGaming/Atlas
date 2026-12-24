CREATE TABLE workspace (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL
);
INSERT INTO workspace VALUES (1, lower(hex(randomblob(16))));

CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    folder TEXT NOT NULL,
    revision INTEGER NOT NULL,
    conflict_of TEXT
);

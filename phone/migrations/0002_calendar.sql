CREATE TABLE calendar_preview (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    snapshot TEXT NOT NULL,
    synced_at TEXT NOT NULL
);

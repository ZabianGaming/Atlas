CREATE TABLE dashboard_snapshot (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    snapshot TEXT NOT NULL,
    synced_at TEXT NOT NULL
);

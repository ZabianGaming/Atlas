CREATE TABLE calendar_changes (
    id TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'applied', 'conflict'))
);
CREATE INDEX calendar_changes_pending ON calendar_changes (status);

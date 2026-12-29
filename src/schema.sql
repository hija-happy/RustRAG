PRAGMA application_id=1381122375;
CREATE TABLE model (
    id INTEGER PRIMARY KEY CHECK(id=1),
    name TEXT NOT NULL,
    dim INTEGER NOT NULL CHECK(dim>0)
);
CREATE TABLE documents (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    bytes INTEGER NOT NULL DEFAULT 0,
    fingerprint TEXT,
    status TEXT NOT NULL,
    indexed_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE chunks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    doc INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    start INTEGER NOT NULL,
    end INTEGER NOT NULL CHECK(end>start),
    text TEXT NOT NULL,
    vector BLOB NOT NULL,
    UNIQUE(doc,ordinal)
);
PRAGMA user_version=1;
CREATE TABLE batches (
    id      INTEGER PRIMARY KEY,
    summary TEXT NOT NULL,
    created INTEGER NOT NULL
);

CREATE TABLE changes (
    id          INTEGER PRIMARY KEY,
    batch       INTEGER NOT NULL REFERENCES batches (id) ON DELETE CASCADE,
    original    BLOB NOT NULL,
    backup      BLOB NOT NULL,
    result      BLOB NOT NULL,
    result_hash BLOB NOT NULL
);

CREATE INDEX changes_by_batch ON changes (batch);

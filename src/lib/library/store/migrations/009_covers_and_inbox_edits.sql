CREATE TABLE covers (
    path     BLOB PRIMARY KEY,
    size     INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    look     BLOB
) WITHOUT ROWID;

CREATE TABLE inbox_edits (
    path     BLOB PRIMARY KEY,
    size     INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    fields   TEXT NOT NULL,
    cover    BLOB
) WITHOUT ROWID;

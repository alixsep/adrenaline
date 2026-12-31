DROP TABLE covers;

CREATE TABLE covers (
    path     BLOB PRIMARY KEY,
    size     INTEGER NOT NULL,
    modified INTEGER NOT NULL,
    look     BLOB,
    width    INTEGER NOT NULL,
    height   INTEGER NOT NULL
) WITHOUT ROWID;

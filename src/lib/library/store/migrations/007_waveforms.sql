CREATE TABLE waveforms (
    path     BLOB PRIMARY KEY,
    modified INTEGER NOT NULL,
    levels   BLOB NOT NULL
) WITHOUT ROWID;

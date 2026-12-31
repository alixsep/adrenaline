CREATE TABLE listens (
    id       INTEGER PRIMARY KEY,
    path     BLOB NOT NULL,
    started  INTEGER NOT NULL,
    seconds  INTEGER NOT NULL,
    finished INTEGER NOT NULL
);
CREATE INDEX listens_by_time ON listens (started);
CREATE INDEX listens_by_path ON listens (path);
ALTER TABLE statistics DROP COLUMN loved;

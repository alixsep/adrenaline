CREATE TABLE music_folders (
    id     INTEGER PRIMARY KEY,
    key    TEXT NOT NULL,
    path   BLOB NOT NULL,
    in_use INTEGER NOT NULL DEFAULT 1
);
INSERT INTO music_folders (key, path) SELECT '', path FROM folders ORDER BY path;
DROP TABLE folders;
CREATE TABLE inboxes (
    path BLOB PRIMARY KEY
) WITHOUT ROWID;

CREATE TABLE playlists (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL,
    query TEXT
);

CREATE TABLE playlist_songs (
    playlist INTEGER NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    path     BLOB NOT NULL,
    PRIMARY KEY (playlist, position)
) WITHOUT ROWID;

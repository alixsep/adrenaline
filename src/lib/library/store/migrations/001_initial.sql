CREATE TABLE folders (
    id   INTEGER PRIMARY KEY,
    path BLOB NOT NULL UNIQUE
);

CREATE TABLE tracks (
    id            INTEGER PRIMARY KEY,
    path          BLOB NOT NULL UNIQUE,
    title         TEXT NOT NULL,
    artists       TEXT NOT NULL,
    album         TEXT NOT NULL,
    album_artists TEXT NOT NULL,
    genres        TEXT NOT NULL,
    year          INTEGER,
    track_number  INTEGER,
    disc_number   INTEGER,
    duration_ms   INTEGER NOT NULL,
    bitrate       INTEGER NOT NULL,
    sample_rate   INTEGER NOT NULL,
    track_gain    REAL,
    track_peak    REAL,
    album_gain    REAL,
    album_peak    REAL,
    file_size     INTEGER NOT NULL,
    modified      INTEGER NOT NULL,
    added         INTEGER NOT NULL
);

CREATE TABLE statistics (
    path        BLOB PRIMARY KEY,
    rating      INTEGER NOT NULL DEFAULT 0,
    loved       INTEGER NOT NULL DEFAULT 0,
    play_count  INTEGER NOT NULL DEFAULT 0,
    skip_count  INTEGER NOT NULL DEFAULT 0,
    last_played INTEGER
) WITHOUT ROWID;

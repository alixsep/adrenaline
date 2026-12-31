CREATE TABLE last_queue (
    position         INTEGER PRIMARY KEY,
    unshuffled_index INTEGER NOT NULL,
    path             BLOB NOT NULL
);

CREATE TABLE last_song (
    only_row   INTEGER PRIMARY KEY CHECK (only_row = 1),
    position   INTEGER NOT NULL,
    elapsed_ms INTEGER NOT NULL
);

CREATE TABLE unsent_listens (
    id INTEGER PRIMARY KEY,
    started INTEGER NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    milliseconds INTEGER NOT NULL
);

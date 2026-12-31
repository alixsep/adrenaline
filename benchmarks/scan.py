#!/usr/bin/env python3
"""Measures how long the players named in PLAYERS take from their start until they know every song. Started by session.sh, inside KWin."""

import json
import os
import shutil
import sqlite3
import statistics
import time
from pathlib import Path

from compare import RUNS, report, run, start, stop

DATABASES = {
    "adrenaline": (".local/share/adrenaline/library.db", "tracks"),
    "dopamine": (".config/Dopamine/Dopamine.db", "Track"),
    "elisa": (".local/share/elisa/elisaDatabase.db", "Tracks"),
}
DERIVED = {"adrenaline": ["tracks", "covers", "waveforms"], "dopamine": ["Track", "FolderTrack", "AlbumArtwork", "QueuedTrack"]}
QUIET_SECONDS = 6
PATIENCE_SECONDS = 60


def forget_songs(name):
    path = Path("/homes", name, DATABASES[name][0])
    if name not in DERIVED:
        shutil.rmtree(path.parent, ignore_errors=True)
        return
    with sqlite3.connect(path) as database:
        for table in DERIVED[name]:
            if database.execute("select 1 from sqlite_master where name = ?", [table]).fetchone():
                database.execute(f"delete from {table}")


def songs_of(name):
    file, table = DATABASES[name]
    try:
        database = sqlite3.connect(f"file:/homes/{name}/{file}?mode=ro", uri=True, timeout=0.05)
        return database.execute(f"select count(*) from {table}").fetchone()[0]
    except sqlite3.Error:
        return 0


def scan(name, command):
    forget_songs(name)
    started = changed = time.time()
    process = start(name, command)
    songs = 0
    while songs == 0 or time.time() - changed < QUIET_SECONDS:
        if (now := songs_of(name)) != songs:
            songs, changed = now, time.time()
        if songs == 0 and time.time() - started > PATIENCE_SECONDS:
            raise TimeoutError(f"{name} found no songs")
        time.sleep(0.02)
    stop(process)
    return songs, changed - started


def main():
    players = [player.split("=", 1) for player in os.environ["PLAYERS"].split()]
    runs = {name: [] for name, _ in players}
    for turn in range(RUNS + 1):
        for name, command in players:
            result = scan(name, command)
            if turn > 0:  # the first turn only brings the files into memory
                runs[name].append(result)
    for name, results in runs.items():
        seconds = [round(taken, 2) for _, taken in results]
        summary = {"songs": results[-1][0], "scan_s": statistics.median(seconds), "from and to": [min(seconds), max(seconds)]}
        report(json.dumps({name: summary}))


if __name__ == "__main__":
    run(main)

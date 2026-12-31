#!/usr/bin/env python3
"""Measures the players named in PLAYERS. Started by session.sh, inside KWin."""

import json
import os
import re
import signal
import statistics
import subprocess
import time
from pathlib import Path

RUNS = int(os.environ.get("RUNS") or 5)
SETTLE_SECONDS = 8
MEASURED_SECONDS = 10
TICKS = os.sysconf("SC_CLK_TCK")
LOG = Path(os.environ["KWIN_LOG"])
SONG = os.environ["SONG"]
RESULTS = Path("/tmp/results")


def report(*words):
    with RESULTS.open("a") as results:
        print(*words, file=results)


def processes():
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                fields = (entry / "stat").read_text().rsplit(")", 1)[1].split()
            except OSError:
                continue
            if fields[0] != "Z":
                yield int(entry.name), fields


def tree(root):
    parents = {pid: int(fields[1]) for pid, fields in processes()}
    found = {root}
    while more := {pid for pid, parent in parents.items() if parent in found} - found:
        found |= more
    return found


def memory_mb(pids):
    rollups = (Path(f"/proc/{pid}/smaps_rollup").read_text() for pid in pids)
    return sum(int(re.search(r"^Pss:\s+(\d+)", rollup, re.M)[1]) for rollup in rollups) / 1024


def cpu_percent(pids):
    def used():
        return sum(int(fields[11]) + int(fields[12]) for pid, fields in processes() if pid in pids) / TICKS

    before = used()
    time.sleep(MEASURED_SECONDS)
    return (used() - before) / MEASURED_SECONDS * 100


def window_of(root, since):
    deadline = time.time() + 15
    while time.time() < deadline:
        for pid, stamp in re.findall(r"added (\d+) (\d+)", LOG.read_text(errors="replace")):
            if int(stamp) >= since and int(pid) in tree(root):
                return int(stamp)
        time.sleep(0.01)
    raise TimeoutError("no window appeared")


def start(name, *command):
    home = Path("/homes", name)
    places = {"HOME": home, "XDG_CONFIG_HOME": home / ".config", "XDG_DATA_HOME": home / ".local/share", "XDG_CACHE_HOME": home / ".cache"}
    environment = os.environ | {key: str(place) for key, place in places.items()}
    silent = subprocess.DEVNULL
    return subprocess.Popen(command, env=environment, stdout=silent, stderr=silent, start_new_session=True)


def stop(process):
    pids = tree(process.pid)
    asked = time.time()
    os.killpg(process.pid, signal.SIGTERM)
    while pids & {pid for pid, _ in processes()} and time.time() - asked < 10:
        process.poll()
        time.sleep(0.002)
    took = (time.time() - asked) * 1000
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
    return took


def is_heard():
    streams = subprocess.run(["pactl", "list", "sink-inputs"], capture_output=True, text=True).stdout
    return "Corked: no" in streams


def play():
    """Players that did not start the song they were given are asked to play."""
    session = ["busctl", "--user", "--no-pager"]
    for _ in range(10):
        if is_heard():
            return
        names = subprocess.run([*session, "list", "--no-legend"], capture_output=True, text=True).stdout
        for name in re.findall(r"^org\.mpris\.MediaPlayer2\.\S+", names, re.M):
            call = [name, "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", "Play"]
            subprocess.run([*session, "call", *call], capture_output=True)
        time.sleep(1)
    raise RuntimeError("nothing is heard")


def idle(name, command):
    started = time.time() * 1000
    process = start(name, command)
    result = {"start_ms": window_of(process.pid, started) - started}
    time.sleep(SETTLE_SECONDS)
    pids = tree(process.pid)
    result |= {"idle_mb": memory_mb(pids), "idle_cpu": cpu_percent(pids)}
    run_script("minimize.js")
    time.sleep(2)
    return result | {"minimized_cpu": cpu_percent(tree(process.pid)), "close_ms": stop(process)}


def playing(name, command):
    process = start(name, command, SONG)
    window_of(process.pid, 0)
    time.sleep(3)
    play()
    time.sleep(SETTLE_SECONDS)
    pids = tree(process.pid)
    result = {"playing_mb": memory_mb(pids), "playing_cpu": cpu_percent(pids)}
    stop(process)
    return result


def bus(*arguments):
    command = ["busctl", "--user", "call", "org.kde.KWin", *arguments]
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def run_script(name):
    scripting = ["/Scripting", "org.kde.kwin.Scripting"]
    bus(*scripting, "unloadScript", "s", f"/benchmarks/{name}")
    bus(*scripting, "loadScript", "s", f"/benchmarks/{name}")
    bus(*scripting, "start")


def main():
    run_script("window-events.js")
    players = [player.split("=", 1) for player in os.environ["PLAYERS"].split()]
    runs = {name: [] for name, _ in players}
    for turn in range(RUNS + 1):
        for name, command in players:
            result = idle(name, command) | playing(name, command)
            if turn > 0:  # the first turn only brings the files into memory
                runs[name].append(result)
    about = bus("/KWin", "org.kde.KWin", "supportInformation")
    report("drawn by", re.search(r"renderer string: ([^\\]+)", about)[1])
    for name, results in runs.items():
        medians = {key: round(statistics.median(run[key] for run in results), 1) for key in results[0]}
        spread = {key: [round(min(run[key] for run in results), 1), round(max(run[key] for run in results), 1)] for key in medians}
        report(json.dumps({name: medians, "from and to": spread}))


def run(measure):
    try:
        measure()
    except Exception as error:
        report(repr(error))


if __name__ == "__main__":
    run(main)

#!/bin/sh
# benchmarks/run.sh <song> <homes> <name>=<command> ...
# Measures installed players on Fedora with KWin, in a container with its own screen, sound and home folders, and without network.
# With MEASURE=scan, how long they take to read the songs for the first time, and their libraries in <homes> are emptied.
# <homes>/<name> is the home folder of a player that has read the folder of the song before.
set -eu
song=$(realpath "$1") homes=$(realpath "$2") here=$(dirname "$(realpath "$0")")
music=$(dirname "$song")
shift 2
. /etc/os-release
exec podman run --rm --network none --security-opt label=disable --userns keep-id --shm-size 2g --device /dev/dri --volume /run/udev:/run/udev:ro \
  --env RUNS --env MEASURE --env SONG="$song" --env LANG=C.UTF-8 --env XDG_SESSION_TYPE=wayland --env XDG_RUNTIME_DIR=/tmp/run \
  --volume /usr:/usr:ro --volume /opt:/opt:ro --volume /etc/alternatives:/etc/alternatives:ro \
  --volume /etc/fonts:/etc/fonts:ro --volume /etc/alsa:/etc/alsa:ro \
  --volume "$here:/benchmarks:ro" --volume "$homes:/homes" --volume "$music:$music:ro" \
  "registry.fedoraproject.org/fedora:$VERSION_ID" sh /benchmarks/session.sh "$@"

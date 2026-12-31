#!/bin/sh
# Started by run.sh, inside the container.
mkdir -m 700 "$XDG_RUNTIME_DIR"
export HOME=/tmp KWIN_LOG=/tmp/kwin.log PLAYERS="$*"
cp /usr/bin/kwin_wayland /tmp/kwin_wayland # without the privileges it cannot have here
exec dbus-run-session -- sh -c '
  pipewire & sleep 0.5; wireplumber & pipewire-pulse & sleep 1
  pactl load-module module-null-sink sink_name=silence > /dev/null; pactl set-default-sink silence
  QT_LOGGING_RULES="js.debug=true;kwin_scripting.debug=true" QT_FORCE_STDERR_LOGGING=1 \
    /tmp/kwin_wayland --virtual --width 1600 --height 900 --no-lockscreen --exit-with-session "/benchmarks/${MEASURE:-compare}.py" 2> "$KWIN_LOG"
  cat /tmp/results' 2> /tmp/session.log

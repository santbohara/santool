#!/bin/bash
# Checks in a private, invisible Plasma desktop that what Santool copies as secret
# arrives, carries its marker, and stays out of KDE's clipboard history.
# Needs KWin, plasmashell and wl-clipboard. Never touches your own clipboard.
# Usage: cliptest.sh [wayland|x11]   (what the window itself runs on; both by default)
set -e
cd "$(dirname "$0")/.."
for c in kwin_wayland plasmashell wl-copy wl-paste dbus-run-session; do
  command -v $c > /dev/null || { echo "$c is needed for this check" >&2; exit 2; }
done
way=$1
if [ -z "$way" ]; then
  cargo build -q --example clip
  # Each in a desktop of its own, at the same time.
  "$0" wayland & a=$!
  "$0" x11 & b=$!
  ok=0; wait $a || ok=1; wait $b || ok=1
  exit $ok
fi
run=$(mktemp -d)
# Services started on the private bus can outlive it, so end them by their private folder.
finish() {
  for p in $(pgrep -u "$(id -u)"); do
    # One may be gone by now, which is just as well.
    if [ "$p" != $$ ] && tr '\0' '\n' 2>/dev/null < "/proc/$p/environ" | grep -qx "SANTOOL_CLIPTEST=$run"; then
      kill "$p" 2>/dev/null || true
    fi
  done
  sleep 0.5
  # The desktop's document service mounts a folder here.
  fusermount3 -uz "$run/rt/doc" 2>/dev/null || true
  rm -rf --one-file-system "$run"
}
trap finish EXIT
mkdir -m 700 "$run/rt"
mkdir "$run"/{home,config,data,cache,state}
# The on-screen keyboard would swallow some of the keys that the check presses.
printf '[Wayland]\nInputMethod=\nVirtualKeyboardEnabled=false\n' > "$run/config/kwinrc"
cat > "$run/session" <<END
#!/bin/bash
# Services that D-Bus starts need to know the display too; plasmashell waits for one of them.
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY QT_QPA_PLATFORM=wayland
# Nothing here is on screen, so there is nothing for a graphics card to do.
QT_QUICK_BACKEND=software plasmashell > "$run/plasmashell.log" 2>&1 &
GDK_BACKEND=$way "$PWD/target/debug/examples/clip" > "$run/result" 2> "$run/clip.log" && echo finished >> "$run/result"
END
chmod +x "$run/session"
env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u XAUTHORITY -u DBUS_SESSION_BUS_ADDRESS \
  SANTOOL_CLIPTEST="$run" HOME="$run/home" XDG_RUNTIME_DIR="$run/rt" XDG_CONFIG_HOME="$run/config" \
  XDG_DATA_HOME="$run/data" XDG_CACHE_HOME="$run/cache" XDG_STATE_HOME="$run/state" \
  timeout -k 3 60 dbus-run-session -- kwin_wayland --virtual --xwayland --width 1300 --height 900 --no-lockscreen \
  --socket "st-$$" --exit-with-session "$run/session" > "$run/log" 2>&1 < /dev/null || true
sed "s/^/$way: /" "$run/result"
[ -z "$KEEP" ] || { mkdir -p "$KEEP"; cp "$run"/*.log "$run/log" "$KEEP"; }
if ! grep -qx finished "$run/result"; then
  tail -n 5 "$run/clip.log" >&2
  echo "The check failed ($way)." >&2
  exit 1
fi

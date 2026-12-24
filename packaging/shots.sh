#!/bin/bash
# Runs the window in a private, invisible desktop and saves pictures of it.
set -e
out=$(realpath -m "$1"); mkdir -p "$out"
cd "$(dirname "$0")/.."
cargo build -q --bins --examples
run=$(mktemp -d)
# Services started on the private bus can outlive it, so end them by their private folder.
finish() {
  for p in $(pgrep -u "$(id -u)"); do
    tr '\0' '\n' 2>/dev/null < "/proc/$p/environ" | grep -qx "SANTOOL_SHOTS=$run" && [ "$p" != $$ ] && kill "$p" 2>/dev/null
  done
  rm -rf "$run"
}
trap finish EXIT
mkdir -m 700 "$run/rt"; mkdir "$run/config"
# Optional second argument: a gtk-4.0 folder, to see the effect of personal overrides.
[ -n "$2" ] && cp -rL "$2" "$run/config/gtk-4.0"
SANTOOL_SHOTS="$run" XDG_CONFIG_HOME="$run/config" XDG_RUNTIME_DIR="$run/rt" GDK_BACKEND=wayland \
  timeout -k 3 40 dbus-run-session -- kwin_wayland --virtual --width 1300 --height 900 --no-lockscreen --socket "st-$$" \
  --exit-with-session "${RUN:-$PWD/target/debug/examples/shots $out}" > "$run/log" 2>&1 < /dev/null || true
grep -avE '^(kwin|libkwin|qt\.|kf\.)' "$run/log" || true

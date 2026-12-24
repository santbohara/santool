#!/usr/bin/env bash
# Installs a finished package on a clean system and tries it, window included.
# Meant for a throw-away container, as root, with the project as the current folder:
#
#   docker run --rm -v "$PWD:/w:ro" -w /w fedora:latest bash packaging/linux/smoke.sh rpm
set -euo pipefail
kind=${1:?usage: $0 deb|rpm|AppImage}
file=$(ls "$PWD"/dist/santool-*."$kind")
export DEBIAN_FRONTEND=noninteractive
run=santool

case $kind in
  deb)
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends "$file" xvfb dbus libglib2.0-bin > /dev/null
    ;;
  rpm)
    dnf install -y -q --setopt=install_weak_deps=False "$file" xorg-x11-server-Xvfb dbus-daemon glib2 > /dev/null
    ;;
  AppImage)
    # Only what every desktop has. GTK itself must come from the AppImage.
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends xvfb dbus libglib2.0-bin libgl1 libegl1 \
      libgbm1 libfontconfig1 libharfbuzz0b libfribidi0 libx11-xcb1 libwayland-client0 fonts-dejavu-core > /dev/null
    if ls /usr/lib/x86_64-linux-gnu/libgtk-4* 2> /dev/null; then
      echo "GTK is installed here, so this would prove nothing" >&2
      exit 1
    fi
    cp "$file" /tmp/santool.AppImage
    chmod +x /tmp/santool.AppImage
    (cd /tmp && ./santool.AppImage --appimage-extract > /dev/null)
    run=/tmp/squashfs-root/AppRun
    ;;
esac

"$run" --version
test "$(echo '{"a": [1, 2]}' | "$run" json --indent minified)" = '{"a":[1,2]}'
echo "command line: ok"

# The window opens, answers, holds no internet socket, and quits when asked.
cat > /tmp/window.sh <<'E2'
set -eu
Xvfb :7 -screen 0 1280x800x24 > /dev/null 2>&1 &
sleep 1
"$1" gui markdown 2> /tmp/window.log &
app=$!
ask() { gdbus call --session --dest local.Santool --object-path /local/Santool --method "org.gtk.Actions.$@"; }
for _ in $(seq 60); do
  if ask List > /dev/null 2>&1; then
    sleep 2
    kill -0 "$app"
    grep -q '^Seccomp:[[:space:]]*2' "/proc/$app/status"
    ask Activate quit '[]' '{}' > /dev/null
    wait "$app"
    cat /tmp/window.log
    if grep -E 'CRITICAL|panicked|Theme parser|Failed to load' /tmp/window.log; then exit 1; fi
    echo "window: ok"
    exit 0
  fi
  sleep 0.5
done
cat /tmp/window.log
echo "the window never answered" >&2
exit 1
E2
export DISPLAY=:7 GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_RUNTIME_DIR=/tmp/runtime
mkdir -pm 700 "$XDG_RUNTIME_DIR"
timeout 90 dbus-run-session -- bash /tmp/window.sh "$run"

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
screen=/usr/libexec/santool-screen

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
    # As AppRun sets it for the programs it starts. Only for this one: the
    # system's own tools, such as gdbus, may not work with the older libraries.
    screen=/tmp/santool-screen
    cat > "$screen" <<'E1'
#!/bin/sh
LD_LIBRARY_PATH=/tmp/squashfs-root/usr/lib exec /tmp/squashfs-root/usr/libexec/santool-screen "$@"
E1
    chmod +x "$screen"
    ;;
esac

"$run" --version
test "$(echo '{"a": [1, 2]}' | "$run" json --indent minified)" = '{"a":[1,2]}'
test "$("$run" contrast black white | head -n 1 | tr -s ' ')" = 'Contrast 21.00 : 1'
echo "command line: ok"

# Once installed, Markdown files can be opened with it and what is on the screen can be copied. (An AppImage installs nothing.)
if [ "$kind" != AppImage ]; then
  grep -q '^MimeType=text/markdown;' /usr/share/applications/local.Santool.Viewer.desktop
  grep -q '^Exec=santool color ' /usr/share/applications/local.Santool.Color.desktop
  grep -q '^Exec=santool extract ' /usr/share/applications/local.Santool.Extract.desktop
fi

# The window opens, answers, holds no internet socket, and quits when asked.
cat > /tmp/window.sh <<'E2'
set -eu
Xvfb :7 -screen 0 1280x800x24 > /dev/null 2>&1 &
sleep 1
problems='CRITICAL|panicked|Theme parser|Failed to load'

# try NAME BUS-NAME OBJECT ACTION ARGUMENTS...: start it, wait for it to answer, then end it.
try() {
  name=$1 bus=$2 object=$3 action=$4
  shift 4
  "$@" 2> /tmp/window.log &
  app=$!
  ask() { gdbus call --session --dest "$bus" --object-path "$object" --method "org.gtk.Actions.$@"; }
  for _ in $(seq 60); do
    if ask List > /dev/null 2>&1; then
      sleep 2
      kill -0 "$app"
      grep -q '^Seccomp:[[:space:]]*2' "/proc/$app/status"
      if [ "$name" = window ]; then
        # Hiding the list of tools works, and is remembered.
        ask Activate sidebar '[]' '{}' > /dev/null
        sleep 1
        grep -q '"sidebar": false' "${XDG_CONFIG_HOME:-$HOME/.config}/santool/settings.json"
        echo "sidebar: ok"
      fi
      ask Activate "$action" '[]' '{}' > /dev/null
      wait "$app"
      cat /tmp/window.log
      if grep -E "$problems" /tmp/window.log; then exit 1; fi
      echo "$name: ok"
      return
    fi
    sleep 0.5
  done
  cat /tmp/window.log
  # Says whether it is the program that is stuck, or the question that failed.
  kill -0 "$app" && echo "it is still running"
  ask List || true
  echo "the $name never answered" >&2
  exit 1
}
try window local.Santool /local/Santool quit "$1" gui markdown
printf '# Title\n\n[link](https://example.com) and `code`\n' > /tmp/readme.md
try viewer local.Santool.Viewer /local/Santool/Viewer/window/1 close "$1" view /tmp/readme.md
# No desktop runs here, so nothing can pick a color. That must be said plainly.
if "$1" color --print 2> /tmp/color.log; then exit 1; fi
grep 'no color picker' /tmp/color.log
code=0; "$2" color hex > /tmp/color.log 2>&1 || code=$?
cat /tmp/color.log
test "$code" = 3
echo "color picker: ok"
# The same for text. Without Tesseract, the user is told what to install.
if "$1" extract --print 2> /tmp/text.log; then exit 1; fi
cat /tmp/text.log
grep 'needs Tesseract' /tmp/text.log
# With it, only the desktop is missing. For the AppImage this also shows that the
# system's Tesseract works together with the libraries in there.
if [ "$3" != rpm ]; then
  # Every KDE desktop has Cairo.
  apt-get install -y -qq --no-install-recommends tesseract-ocr tesseract-ocr-nep libcairo2 > /dev/null
  "$1" extract --help | grep 'Installed languages: eng, nep'
  if "$1" extract --print 2> /tmp/text.log; then exit 1; fi
  cat /tmp/text.log
  grep 'only works on KDE Plasma' /tmp/text.log
fi
echo "text extractor: ok"
E2
export DISPLAY=:7 GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_RUNTIME_DIR=/tmp/runtime
mkdir -pm 700 "$XDG_RUNTIME_DIR"
timeout 180 dbus-run-session -- bash /tmp/window.sh "$run" "$screen" "$kind"

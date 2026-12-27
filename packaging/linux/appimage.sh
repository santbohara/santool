#!/usr/bin/env bash
# Packs the program and the GTK libraries it needs into an AppImage.
#
#   packaging/linux/appimage.sh path/to/santool path/to/output.AppImage
set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "usage: $0 BINARY OUTPUT" >&2
  exit 2
fi
binary=$1
output=$2

# Fixed versions with their checksums, so every build uses the same tools.
tool_url=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime_url=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() {
  curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$2" "$1"
  echo "$3  $2" | sha256sum --check --quiet -
}
fetch "$tool_url" "$work/appimagetool" "$tool_sha"
fetch "$runtime_url" "$work/runtime" "$runtime_sha"
chmod +x "$work/appimagetool"

app="$work/Santool.AppDir"
lib="$app/usr/lib"
system=/usr/lib/x86_64-linux-gnu
mkdir -p "$lib" "$app/usr/share/doc"
install -Dm755 "$binary" "$app/usr/bin/santool"
install -Dm755 "$(dirname "$binary")/santool-screen" "$app/usr/libexec/santool-screen"
install -Dm644 "$root/data/local.Santool.desktop" "$app/usr/share/applications/local.Santool.desktop"
install -Dm644 "$root/data/local.Santool.Viewer.desktop" "$app/usr/share/applications/local.Santool.Viewer.desktop"
install -Dm644 "$root/data/local.Santool.Color.desktop" "$app/usr/share/applications/local.Santool.Color.desktop"
install -Dm644 "$root/data/local.Santool.Extract.desktop" "$app/usr/share/applications/local.Santool.Extract.desktop"
install -Dm644 "$root/data/icons/scalable/apps/local.Santool.svg" "$app/usr/share/icons/hicolor/scalable/apps/local.Santool.svg"
install -Dm644 "$root/target/THIRD-PARTY-LICENSES.txt" "$app/usr/share/doc/santool/THIRD-PARTY-LICENSES.txt"
cp "$root/data/local.Santool.desktop" "$app/"
cp "$root/data/local.Santool.png" "$app/local.Santool.png"
ln -s local.Santool.png "$app/.DirIcon"

# Image loaders, which the icon theme needs. Listed by name only: the program
# finds them through the library path set in AppRun.
loaders=$system/gdk-pixbuf-2.0
cp "$loaders"/2.10.0/loaders/*.so "$lib/"
"$loaders/gdk-pixbuf-query-loaders" "$loaders"/2.10.0/loaders/*.so |
  sed "s|$loaders/2.10.0/loaders/||" > "$lib/loaders.cache"

# Everything the program and the loaders link to, apart from what belongs to
# the system: the C library, graphics drivers, X11 and Wayland, and fonts.
# (After https://github.com/AppImage/pkg2appimage/blob/master/excludelist)
skip='^(ld-linux-x86-64|linux-vdso|libc|libm|libdl|libpthread|librt|libresolv|libstdc\+\+|libgcc_s|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libdrm|libgbm|libX11|libX11-xcb|libxcb|libwayland-client|libfontconfig|libfreetype|libharfbuzz|libfribidi|libexpat|libz|libuuid)\.so'
ldd "$binary" "$app/usr/libexec/santool-screen" "$lib"/*.so | awk '/=> \// { print $3 }' | sort -u | while read -r file; do
  if ! basename "$file" | grep -qE "$skip"; then
    cp -L "$file" "$lib/"
    # The licence of each library travels with it.
    package=$(dpkg -S "$(realpath "$file")" 2>/dev/null | head -n 1 | cut -d: -f1 || true)
    if [ -n "$package" ] && [ -f "/usr/share/doc/$package/copyright" ]; then
      install -Dm644 "/usr/share/doc/$package/copyright" "$app/usr/share/doc/$package/copyright"
    fi
  fi
done

mkdir -p "$app/usr/share/glib-2.0/schemas" "$app/usr/share/icons/Adwaita"
cp /usr/share/glib-2.0/schemas/org.gtk.gtk4.*.xml "$app/usr/share/glib-2.0/schemas/"
glib-compile-schemas "$app/usr/share/glib-2.0/schemas"
cp /usr/share/icons/Adwaita/index.theme "$app/usr/share/icons/Adwaita/"
cp -r /usr/share/icons/Adwaita/symbolic "$app/usr/share/icons/Adwaita/"
cp /usr/share/icons/hicolor/index.theme "$app/usr/share/icons/hicolor/"
# Without this list of file types, no SVG icon is recognised.
install -Dm644 /usr/share/mime/mime.cache "$app/usr/share/mime/mime.cache"
if [ -d /usr/share/gtksourceview-5 ]; then cp -r /usr/share/gtksourceview-5 "$app/usr/share/"; fi

cat > "$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
# For programs of the system that don't work with the older libraries in here.
export SANTOOL_SYSTEM_LIBRARIES="${LD_LIBRARY_PATH-}"
export LD_LIBRARY_PATH="$here/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export XDG_DATA_DIRS="$here/usr/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export GSETTINGS_SCHEMA_DIR="$here/usr/share/glib-2.0/schemas"
export GDK_PIXBUF_MODULE_FILE="$here/usr/lib/loaders.cache"
# The system's own GTK add-ons may not fit the libraries in here.
export GIO_MODULE_DIR="$here/usr/lib/no-modules"
export GTK_PATH="$here/usr/lib/no-modules"
exec "$here/usr/bin/santool" "$@"
RUN
chmod +x "$app/AppRun"

# Extracting instead of mounting works where FUSE is missing, as on CI.
ARCH=x86_64 "$work/appimagetool" --appimage-extract-and-run \
  --runtime-file "$work/runtime" --no-appstream "$app" "$output"

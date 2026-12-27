#!/usr/bin/env bash
# Builds the .deb, .rpm, AppImage and .tar.gz into dist/ from the already built
# release program, installing the two packaging tools if they are missing.
# Run it on Ubuntu 24.04: the packages work there and on anything newer.
#
#   packaging/linux/package.sh VERSION
set -euo pipefail
cd "$(dirname "$0")/../.."

version=${1:?usage: $0 VERSION}
target=${CARGO_TARGET_DIR:-target}
binary="$target/release/santool"
preview="$target/release/santool-color"
name="santool-$version-linux-x86_64"

command -v cargo-deb >/dev/null || cargo install cargo-deb --version 3.8.0 --locked
command -v cargo-generate-rpm >/dev/null || cargo install cargo-generate-rpm --version 0.21.1 --locked

desktop-file-validate data/local.Santool*.desktop
mkdir -p dist target
python3 packaging/licenses.py > target/THIRD-PARTY-LICENSES.txt

cargo deb --no-build --no-strip --output "dist/$name.deb"

# Require only what the program itself links to. The automatic lists also hold
# the libraries behind those, under names that other distributions don't have.
{
  echo '[requires]'
  echo 'hicolor-icon-theme = "*"'
  objdump -p "$binary" "$preview" | awk '$1 == "NEEDED" && $2 !~ /^ld-linux/ { printf "\"%s()(64bit)\" = \"*\"\n", $2 }' | sort -u
  glibc=$(objdump -T "$binary" "$preview" | grep -oE 'GLIBC_2\.[0-9]+' | sort -Vu | tail -n 1)
  echo "\"libc.so.6($glibc)(64bit)\" = \"*\""
} > target/rpm-requires.toml
cargo generate-rpm --auto-req disabled --metadata-overwrite target/rpm-requires.toml --output "dist/$name.rpm"
bash packaging/linux/appimage.sh "$binary" "dist/$name.AppImage"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
folder="$work/santool-$version"
mkdir "$folder"
cp "$binary" "$preview" data/local.Santool*.desktop data/icons/scalable/apps/local.Santool.svg \
  packaging/santool.1 LICENSE README.md target/THIRD-PARTY-LICENSES.txt "$folder/"
tar -C "$work" --owner=0 --group=0 -czf "dist/$name.tar.gz" "santool-$version"

# The packages must at least hold the program, and the AppImage must start.
dpkg-deb --contents "dist/$name.deb" | grep 'usr/bin/santool' > /dev/null
"dist/$name.AppImage" --appimage-extract-and-run --version
ls -l dist

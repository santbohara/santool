#!/usr/bin/env bash
# Installs what a build needs on Ubuntu or Debian. Used on GitHub.
set -euo pipefail
sudo=$([ "$(id -u)" = 0 ] || echo sudo)
$sudo apt-get update -qq
$sudo apt-get install -y -qq --no-install-recommends \
  libgtk-4-dev libadwaita-1-dev libgtksourceview-5-dev librsvg2-common shared-mime-info \
  desktop-file-utils dpkg-dev file openssl python3 tesseract-ocr tesseract-ocr-nep
rustup show active-toolchain || rustup toolchain install

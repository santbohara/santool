#!/bin/bash
# Builds the RPM into dist/. Needs the network only when vendor/ is missing or out of date.
set -euo pipefail
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
top="$PWD/target/rpmbuild"; mkdir -p "$top/SOURCES" "$top/SPECS" dist
stamp="$top/vendor.sha"
if [ ! -d vendor ] || ! sha256sum -c --status "$stamp" 2>/dev/null; then
  cargo vendor --locked --versioned-dirs vendor > /dev/null 2>&1
  tar --zstd -cf "$top/SOURCES/santool-$v-vendor.tar.zst" vendor
  sha256sum Cargo.lock > "$stamp"
fi
tar -czf "$top/SOURCES/santool-$v.tar.gz" --exclude=__pycache__ --transform "s,^,santool-$v/," Cargo.toml Cargo.lock build.rs LICENSE README.md src data tests examples packaging
cp packaging/Santool.spec "$top/SPECS/"
rpmbuild --quiet --define "_topdir $top" -bb "$top/SPECS/Santool.spec"
cp "$top"/RPMS/*/Santool-"$v"-*.rpm dist/
ls -l dist

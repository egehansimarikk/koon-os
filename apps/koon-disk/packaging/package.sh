#!/usr/bin/env bash
set -euo pipefail
export VERSION
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
test "$1" = "v$VERSION" || { echo "Expected v$VERSION" >&2; exit 1; }
base="koon-disk-$VERSION"
target=../target
out=$target/dist
mkdir -p "$out" "$target/$base"
cp "$target/release/koon-disk" LICENSE README.md "$target/$base/"
cp -r assets "$target/$base/"
archive="$out/$base-x86_64.tar.gz"
tar -czf "$archive" -C "$target" "$base"
digest=$(sha256sum "$archive" | cut -d' ' -f1)
sed -e "s/^pkgver=.*/pkgver=$VERSION/" -e "s/@SHA256@/$digest/" packaging/PKGBUILD > "$out/PKGBUILD"
nfpm package -f packaging/nfpm.yaml -p deb -t "$out/$base-amd64.deb"
nfpm package -f packaging/nfpm.yaml -p rpm -t "$out/$base-x86_64.rpm"

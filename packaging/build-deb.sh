#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

cargo build --release --locked
version=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
architecture=$(dpkg --print-architecture)
output="$root/target/dist"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT HUP INT TERM
mkdir -p "$stage/package/DEBIAN" "$stage/package/usr/bin" "$stage/package/usr/share/doc/terban" "$stage/debian" "$output"
install -m 755 "$root/target/release/terban" "$stage/package/usr/bin/terban"
strip "$stage/package/usr/bin/terban"
install -m 644 "$root/README.md" "$stage/package/usr/share/doc/terban/README.md"

cat > "$stage/debian/control" <<EOF
Source: terban
Section: utils
Priority: optional
Maintainer: Akshat Sabharwal <akshatsabharwal35@gmail.com>
Standards-Version: 4.6.2

Package: terban
Architecture: any
Description: Terminal kanban board
EOF
dependencies=$(cd "$stage" && dpkg-shlibdeps -O -e package/usr/bin/terban | sed 's/^shlibs:Depends=//')
installed_size=$(du -sk "$stage/package/usr" | cut -f1)
cat > "$stage/package/DEBIAN/control" <<EOF
Package: terban
Version: $version
Architecture: $architecture
Maintainer: Akshat Sabharwal <akshatsabharwal35@gmail.com>
Section: utils
Priority: optional
Installed-Size: $installed_size
Depends: $dependencies
Description: Terminal kanban board
 Manage boards, lists, cards, tags, and archives from a terminal.
EOF
dpkg-deb --build --root-owner-group "$stage/package" "$output/terban_${version}_${architecture}.deb"

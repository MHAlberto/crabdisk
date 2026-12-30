#!/usr/bin/env bash
set -euo pipefail

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
out_deb="dist/CrabSpace-${version}-linux-x86_64.deb"
out_tar="dist/crabspace-linux-x86_64.tar.gz"
debversion=$(printf '%s' "$version" | tr '-' '~')

mkdir -p dist

# 1. Portable tar.gz
tar_dir="dist/crabspace-linux-x86_64"
rm -rf "$tar_dir"
mkdir -p "$tar_dir"
cp target/release/crabspace "$tar_dir/"
chmod +x "$tar_dir/crabspace"
cp README.md LICENSE "$tar_dir/"
tar -czf "$out_tar" -C dist crabspace-linux-x86_64

# 2. Debian / Ubuntu .deb package
pkg=$(mktemp -d)
chmod 755 "$pkg"
install -Dm755 target/release/crabspace "$pkg/usr/bin/crabspace"
install -Dm644 assets/crabspace-logo.png "$pkg/usr/share/icons/hicolor/256x256/apps/crabspace.png"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/share/doc/crabspace" "$pkg/usr/share/applications"
cp README.md LICENSE assets/fonts/*.txt "$pkg/usr/share/doc/crabspace/"

cat > "$pkg/usr/share/applications/crabspace.desktop" <<'ENTRY'
[Desktop Entry]
Type=Application
Name=CrabSpace
Comment=Native, local-first storage intelligence
Icon=crabspace
Exec=crabspace %f
Terminal=false
Categories=System;Utility;FileTools;
Keywords=disk;storage;analyzer;cleanup;treemap;duplicates;
ENTRY

cat > "$pkg/DEBIAN/control" <<EOF
Package: crabspace
Version: ${debversion}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: M. H. Alberto <178853318+MHAlberto@users.noreply.github.com>
Depends: libc6, libgcc-s1, libgl1, libxkbcommon0, libwayland-client0, libx11-6, libxcb1, libgtk-3-0
Recommends: curl, xdg-utils
Homepage: https://mhalberto.github.io/crabdisk/
Description: Native, local-first storage intelligence for desktop
 Analyze disk usage, inspect categories, visualize folders with a Squarified
 Treemap, track historical growth in SQLite, detect 12+ dev ecosystems, find
 exact BLAKE3 duplicates, and clean space safely.
EOF

dpkg-deb --root-owner-group --build "$pkg" "$out_deb"
dpkg-deb --info "$out_deb"
rm -rf "$pkg"

#!/usr/bin/env bash
set -euo pipefail

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
short_ver="${version%%-*}"
out_dmg="dist/CrabSpace-${version}-macos-universal.dmg"
out_tar="dist/crabspace-macos-universal.tar.gz"
app="dist/CrabSpace.app"
res="$app/Contents/Resources"

mkdir -p dist "$app/Contents/MacOS" "$res" dist/CrabSpace.iconset

# Build both arm64 and x86_64 and combine into a Universal binary
case "$(uname -m)" in
  arm64)
    native_bin="target/release/crabspace"
    other_target="x86_64-apple-darwin"
    ;;
  x86_64)
    native_bin="target/release/crabspace"
    other_target="aarch64-apple-darwin"
    ;;
  *)
    echo "Unsupported macOS architecture: $(uname -m)" >&2
    exit 1
    ;;
esac

rustup target add "$other_target"
cargo build --release --bin crabspace --target "$other_target"

lipo -create "$native_bin" "target/${other_target}/release/crabspace" -output "$app/Contents/MacOS/crabspace"
lipo "$app/Contents/MacOS/crabspace" -verify_arch arm64 x86_64
chmod +x "$app/Contents/MacOS/crabspace"
cp README.md LICENSE assets/fonts/*.txt "$res/"

# Generate native macOS .icns from assets/crabspace-logo.png
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" assets/crabspace-logo.png --out "dist/CrabSpace.iconset/icon_${n}x${n}.png" >/dev/null
  sips -z "$((2 * n))" "$((2 * n))" assets/crabspace-logo.png --out "dist/CrabSpace.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns dist/CrabSpace.iconset -o "$res/CrabSpace.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.crab.crabspace</string>
  <key>CFBundleName</key><string>CrabSpace</string>
  <key>CFBundleDisplayName</key><string>CrabSpace</string>
  <key>CFBundleExecutable</key><string>crabspace</string>
  <key>CFBundleIconFile</key><string>CrabSpace</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>${GITHUB_RUN_NUMBER:-1}</string>
  <key>CFBundleShortVersionString</key><string>${short_ver}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict>
</plist>
EOF

plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

# 1. Universal .dmg drag-to-Applications installer
rm -rf dist/dmg-stage
mkdir -p dist/dmg-stage
ditto "$app" dist/dmg-stage/CrabSpace.app
ln -s /Applications dist/dmg-stage/Applications
hdiutil create -ov -format UDZO -volname "CrabSpace ${short_ver}" -srcfolder dist/dmg-stage "$out_dmg"
hdiutil verify "$out_dmg"

# 2. Universal portable tar.gz
tar_dir="dist/crabspace-macos-universal"
rm -rf "$tar_dir"
mkdir -p "$tar_dir"
cp "$app/Contents/MacOS/crabspace" "$tar_dir/"
cp README.md LICENSE "$tar_dir/"
tar -czf "$out_tar" -C dist crabspace-macos-universal

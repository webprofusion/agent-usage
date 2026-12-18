#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
export MACOSX_DEPLOYMENT_TARGET=13.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p dist
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
app="$tmp/Agent Usage.app"
contents="$app/Contents"
exe="$contents/MacOS/agent-usage"
mkdir -p "$contents/MacOS" "$contents/Resources"

for arch in aarch64 x86_64; do
    cargo build --locked --release --target "$arch-apple-darwin" --features gpui_platform/runtime_shaders
done
lipo -create "$CARGO_TARGET_DIR"/{aarch64,x86_64}-apple-darwin/release/agent-usage -output "$exe"
lipo "$exe" -verify_arch arm64 x86_64

icons="$tmp/AgentUsage.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
    rsvg-convert -w "$size" packaging/agent-usage.svg -o "$icons/icon_${size}x${size}.png"
    rsvg-convert -w "$((size*2))" packaging/agent-usage.svg -o "$icons/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$icons" -o "$contents/Resources/AgentUsage.icns"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleIdentifier</key><string>com.webprofusion.agentusage</string>
    <key>CFBundleName</key><string>Agent Usage</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleExecutable</key><string>agent-usage</string>
    <key>CFBundleIconFile</key><string>AgentUsage.icns</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
# Re-sign after combining architectures. Ad hoc signing requires no developer secrets.
codesign --force --sign - "$app"
codesign --verify --strict --all-architectures "$app"
pkg="dist/Agent-Usage-$version-macos-universal.pkg"
pkgbuild --component "$app" --install-location /Applications \
    --identifier com.webprofusion.agentusage --version "$version" "$pkg"
pkgutil --payload-files "$pkg" > "$tmp/files"
grep -F 'Agent Usage.app/Contents/MacOS/agent-usage' "$tmp/files"

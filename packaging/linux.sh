#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -m)" == x86_64 ]] || exit 1
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '.packages[0].version')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --locked
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
base="Agent-Usage-$version-linux-x64"
mkdir -p dist "$tmp/debian"
root="$tmp/debian/agent-usage"
install -Dm755 "$CARGO_TARGET_DIR/release/agent-usage" "$root/usr/bin/agent-usage"
install -Dm644 packaging/agent-usage.desktop "$root/usr/share/applications/agent-usage.desktop"
install -Dm644 packaging/agent-usage.svg "$root/usr/share/icons/hicolor/scalable/apps/agent-usage.svg"
desktop-file-validate "$root/usr/share/applications/agent-usage.desktop"
tar --owner=0 --group=0 --numeric-owner -C "$root/usr/bin" -czf "dist/$base.tar.gz" agent-usage

# Resolve linked libraries from the runner, then include dynamically loaded backends.
printf 'Source: agent-usage\n\nPackage: agent-usage\nArchitecture: amd64\n' > "$tmp/debian/control"
depends=$(cd "$tmp" && dpkg-shlibdeps -O -e"debian/agent-usage/usr/bin/agent-usage" | sed -n 's/^shlibs:Depends=//p')
test -n "$depends"
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: agent-usage
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Webprofusion <webprofusion@users.noreply.github.com>
Homepage: https://github.com/webprofusion/agent-usage
Depends: $depends, ca-certificates, libvulkan1, libwayland-client0, libfontconfig1
Description: Tray dashboard for AI usage limits and reset times
CONTROL
dpkg-deb --root-owner-group --build "$root" "dist/$base.deb"
dpkg-deb --info "dist/$base.deb"
dpkg-deb --contents "dist/$base.deb"

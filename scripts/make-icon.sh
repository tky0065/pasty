#!/usr/bin/env bash
# Régénère packaging/AppIcon.icns (icône PROVISOIRE, logo définitif : issue #16)
# depuis le dessin vectoriel packaging/icon/make-icon.swift.
#
# Requiert swiftc et iconutil (Command Line Tools d'Xcode). Le .icns produit est
# versionné : scripts/bundle.sh n'a donc pas besoin de swiftc.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

swiftc -O "$root/packaging/icon/make-icon.swift" -o "$work/make-icon"

iconset="$work/AppIcon.iconset"
mkdir "$iconset"
for points in 16 32 128 256 512; do
    "$work/make-icon" "$points" "$iconset/icon_${points}x${points}.png"
    "$work/make-icon" "$((points * 2))" "$iconset/icon_${points}x${points}@2x.png"
done

iconutil --convert icns --output "$root/packaging/AppIcon.icns" "$iconset"
echo "packaging/AppIcon.icns régénéré"

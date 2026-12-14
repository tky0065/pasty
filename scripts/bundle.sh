#!/usr/bin/env bash
# Construit pasty.app (binaire universel Apple Silicon + Intel) et pasty.dmg (non signé,
# avec un raccourci vers Applications).
#
# Usage : scripts/bundle.sh
# Sorties : $CARGO_TARGET_DIR/dist/pasty.app et pasty.dmg (par défaut target/dist/).
#
# Requiert les Command Line Tools d'Xcode (lipo, plutil, codesign, hdiutil), rustup et
# les deux cibles Rust : rustup target add x86_64-apple-darwin aarch64-apple-darwin
# Le dossier de build est lu dans CARGO_TARGET_DIR uniquement (pas dans la config cargo).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

name="pasty"
targets=(x86_64-apple-darwin aarch64-apple-darwin)
target_dir="${CARGO_TARGET_DIR:-$root/target}"
dist="$target_dir/dist"
app="$dist/$name.app"
dmg="$dist/$name.dmg"

# macOS 13 minimum, aussi pour le code C compilé par les dépendances.
export MACOSX_DEPLOYMENT_TARGET=13.0

fail() {
    echo "bundle : $*" >&2
    exit 1
}

# Version du workspace : première ligne `version = "…"` de [workspace.package].
version="$(awk '
    /^\[workspace\.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && /^version *=/ { gsub(/.*= *"|".*/, ""); print; exit }
' Cargo.toml)"
[[ -n "$version" ]] || fail "version introuvable dans [workspace.package] de Cargo.toml"
# CFBundleVersion n'accepte que des nombres séparés par des points.
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
    fail "version « $version » invalide pour un bundle macOS (attendu : N.N.N)"

command -v rustup >/dev/null || fail "rustup est requis (https://rustup.rs)"
installed="$(rustup target list --installed)"
for target in "${targets[@]}"; do
    grep -qx "$target" <<<"$installed" ||
        fail "cible Rust absente : $target (rustup target add $target)"
done

binaries=()
for target in "${targets[@]}"; do
    echo "==> cargo build --release ($target)"
    cargo build --release --locked -p pasty-app --target "$target"
    binaries+=("$target_dir/$target/release/$name")
done

echo "==> $app"
rm -rf "$app" "$dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/$name" "${binaries[@]}"
sed "s/@VERSION@/$version/g" packaging/Info.plist >"$app/Contents/Info.plist"
printf 'APPL????' >"$app/Contents/PkgInfo"
cp packaging/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"

# Signature ad hoc : aucune identité Apple (l'app reste non signée pour Gatekeeper),
# mais le bundle est scellé, ce qu'exige l'exécution du code arm64 sur Apple Silicon.
codesign --force --sign - --timestamp=none "$app"

echo "==> vérifications"
plutil -lint "$app/Contents/Info.plist" >/dev/null
codesign --verify --strict "$app"
archs="$(lipo -archs "$app/Contents/MacOS/$name")"
for arch in x86_64 arm64; do
    [[ " $archs " == *" $arch "* ]] || fail "architecture $arch absente du binaire ($archs)"
done

echo "==> $dmg"
staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
codesign --verify --strict "$staging/$name.app"
hdiutil create -quiet -volname "$name" -srcfolder "$staging" -fs HFS+ -format UDZO -ov "$dmg"
hdiutil verify -quiet "$dmg"

echo
echo "pasty $version ($archs)"
echo "  $app"
echo "  $dmg"

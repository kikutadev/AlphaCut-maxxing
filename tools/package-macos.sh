#!/usr/bin/env bash
# Package AlphaCut-maxxing for macOS into "AlphaCut-maxxing.app".
#
# Mirrors tools/package-windows.ps1: stages a release layout from the cargo
# release binaries, optionally bundles the pinned ONNX Runtime and an exported
# model, ad-hoc signs the bundle with codesign when available, and can zip the
# result with a SHA-256 checksum file.

set -euo pipefail

readonly APP_NAME='AlphaCut-maxxing.app'

usage() {
    cat <<'USAGE'
Usage: package-macos.sh [options]

Assemble the macOS release package for AlphaCut-maxxing: an "AlphaCut-maxxing.app"
bundle with both executables, plus README, LICENSE and the runtime setup
script.

Options:
  --model <path>      Exported BEN3 ONNX graph to bundle as
                      Contents/Resources/model/ben3-1024.onnx.
  --dest <path>       Package destination directory.
                      Default: <repo root>/dist/alphacut-maxxing-macos
  --build-dir <dir>   Cargo release directory that contains the binaries.
                      Default: <repo root>/target/release
  --with-runtime      Install the pinned ONNX Runtime dylib into
                      Contents/Frameworks and bundle its license files.
  --zip               Also write <dest>.zip with a <dest>.zip.sha256
                      checksum file.
  -h, --help          Show this help.
USAGE
}

die() {
    echo "package-macos.sh: $*" >&2
    exit 1
}

if command -v shasum >/dev/null 2>&1; then
    SHA256_TOOL=(shasum -a 256)
elif command -v sha256sum >/dev/null 2>&1; then
    SHA256_TOOL=(sha256sum)
else
    die 'No SHA-256 tool found (need shasum or sha256sum)'
fi

sha256_of() {
    "${SHA256_TOOL[@]}" "$1" | awk '{print $1}'
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"
APP_VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$REPO_ROOT/Cargo.toml" 2>/dev/null | head -n 1 || true)"
APP_VERSION="${APP_VERSION:-0.1.0}"
MODEL=''
DEST="$REPO_ROOT/dist/alphacut-maxxing-macos"
BUILD_DIR="$REPO_ROOT/target/release"
WITH_RUNTIME=0
MAKE_ZIP=0

while [ $# -gt 0 ]; do
    case "$1" in
        --model)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            MODEL=$2
            shift 2
            ;;
        --dest)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            DEST=$2
            shift 2
            ;;
        --build-dir)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            BUILD_DIR=$2
            shift 2
            ;;
        --with-runtime)
            WITH_RUNTIME=1
            shift
            ;;
        --zip)
            MAKE_ZIP=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            die "Unknown option: $1"
            ;;
    esac
done

DEST="${DEST%/}"
[ -n "$DEST" ] || die 'Package destination (--dest) must not be empty'
if [ -e "$DEST" ]; then
    die "Package destination already exists: $DEST"
fi
if [ "$MAKE_ZIP" -eq 1 ] && [ -e "${DEST}.zip" ]; then
    die "Zip destination already exists: ${DEST}.zip"
fi
for BINARY in alphacut alphacut-desktop; do
    if [ ! -f "$BUILD_DIR/$BINARY" ]; then
        die "Missing $BUILD_DIR/$BINARY. Build both binaries with cargo build --locked --release"
    fi
done
if [ -n "$MODEL" ] && [ ! -f "$MODEL" ]; then
    die "Model not found: $MODEL"
fi

STAGING="${DEST}.partial-$$"
ZIP_PARTIAL=''
trap '
    rm -rf "${STAGING:-}"
    if [ -n "${ZIP_PARTIAL:-}" ]; then
        rm -rf "$ZIP_PARTIAL"
    fi
' EXIT

APP_DIR="$STAGING/$APP_NAME"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
FRAMEWORKS_DIR="$CONTENTS_DIR/Frameworks"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
MODEL_DIR="$RESOURCES_DIR/model"
LICENSES_DIR="$RESOURCES_DIR/licenses"

mkdir -p "$MACOS_DIR" "$MODEL_DIR" "$LICENSES_DIR"
if [ "$WITH_RUNTIME" -eq 1 ]; then
    mkdir -p "$FRAMEWORKS_DIR"
fi

cp "$BUILD_DIR/alphacut-desktop" "$MACOS_DIR/alphacut-desktop"
cp "$BUILD_DIR/alphacut" "$MACOS_DIR/alphacut"
chmod 755 "$MACOS_DIR/alphacut-desktop" "$MACOS_DIR/alphacut"

cat > "$CONTENTS_DIR/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleIdentifier</key>
    <string>dev.studioyebisu.alphacut-maxxing</string>
    <key>CFBundleName</key>
    <string>AlphaCut-maxxing</string>
    <key>CFBundleDisplayName</key>
    <string>AlphaCut-maxxing</string>
    <key>CFBundleExecutable</key>
    <string>alphacut-desktop</string>
    <key>CFBundleVersion</key>
    <string>${APP_VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${APP_VERSION}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>icon.icns</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
</dict>
</plist>
PLIST

cp "$SCRIPT_DIR/install-runtime-macos.sh" "$RESOURCES_DIR/install-runtime-macos.sh"
chmod 755 "$RESOURCES_DIR/install-runtime-macos.sh"
cp "$REPO_ROOT/README.md" "$REPO_ROOT/README.ja.md" "$RESOURCES_DIR/"
cp "$REPO_ROOT/LICENSE" "$RESOURCES_DIR/LICENSE"
cp "$REPO_ROOT/assets/icon.icns" "$RESOURCES_DIR/icon.icns"
cp "$REPO_ROOT/licenses/BEN3-MIT.txt" "$LICENSES_DIR/BEN3-MIT.txt"
cp "$REPO_ROOT/licenses/DINOv3.md" "$LICENSES_DIR/DINOv3.md"
cp "$REPO_ROOT/licenses/THIRD-PARTY-NOTICES.md" "$LICENSES_DIR/THIRD-PARTY-NOTICES.md"
cp -R "$REPO_ROOT/licenses/fonts" "$LICENSES_DIR/fonts"
if [ -n "$MODEL" ]; then
    cp "$MODEL" "$MODEL_DIR/ben3-1024.onnx"
fi

if [ "$WITH_RUNTIME" -eq 1 ]; then
    bash "$SCRIPT_DIR/install-runtime-macos.sh" --dest "$FRAMEWORKS_DIR"
    if [ -d "$FRAMEWORKS_DIR/licenses" ]; then
        mv "$FRAMEWORKS_DIR/licenses/"* "$LICENSES_DIR/"
        rmdir "$FRAMEWORKS_DIR/licenses"
    fi
fi

cp "$REPO_ROOT/README.md" "$STAGING/README.md"
cp "$REPO_ROOT/README.ja.md" "$STAGING/README.ja.md"
cp "$REPO_ROOT/LICENSE" "$STAGING/LICENSE"
mkdir -p "$STAGING/licenses" "$STAGING/tools"
cp "$REPO_ROOT/licenses/BEN3-MIT.txt" "$STAGING/licenses/BEN3-MIT.txt"
cp "$REPO_ROOT/licenses/DINOv3.md" "$STAGING/licenses/DINOv3.md"
cp "$REPO_ROOT/licenses/THIRD-PARTY-NOTICES.md" "$STAGING/licenses/THIRD-PARTY-NOTICES.md"
cp -R "$REPO_ROOT/licenses/fonts" "$STAGING/licenses/fonts"
# Ship the model bootstrap script and exporter so an extracted macOS release
# ZIP can prepare the model directly.
cp "$SCRIPT_DIR/prepare-model.sh" "$STAGING/tools/prepare-model.sh"
chmod 755 "$STAGING/tools/prepare-model.sh"
cp "$SCRIPT_DIR/export_ben3.py" "$STAGING/tools/export_ben3.py"
cp "$SCRIPT_DIR/install-runtime-macos.sh" "$STAGING/install-runtime-macos.sh"
chmod 755 "$STAGING/install-runtime-macos.sh"

if command -v codesign >/dev/null 2>&1; then
    # Sign from the inside out: nested code must be signed before its
    # container, so the deprecated --deep flag is not used.
    if [ -d "$FRAMEWORKS_DIR" ]; then
        for DYLIB in "$FRAMEWORKS_DIR"/*.dylib; do
            [ -e "$DYLIB" ] || continue
            codesign --force --sign - "$DYLIB"
        done
    fi
    codesign --force --sign - "$MACOS_DIR/alphacut"
    codesign --force --sign - "$MACOS_DIR/alphacut-desktop"
    codesign --force --sign - "$APP_DIR"
fi

mv "$STAGING" "$DEST"

if [ "$MAKE_ZIP" -eq 1 ]; then
    ZIP_PATH="${DEST}.zip"
    ZIP_PARTIAL="${ZIP_PATH}.partial-$$"
    if command -v ditto >/dev/null 2>&1; then
        ditto -c -k --sequesterRsrc --keepParent "$DEST" "$ZIP_PARTIAL"
    else
        (
            cd "$(dirname "$DEST")"
            zip -qr "$(basename "$ZIP_PARTIAL")" "$(basename "$DEST")"
        )
    fi
    mv "$ZIP_PARTIAL" "$ZIP_PATH"
    ZIP_PARTIAL=''
    printf '%s  %s\n' "$(sha256_of "$ZIP_PATH")" "$(basename "$ZIP_PATH")" > "${DEST}.zip.sha256"
fi

echo "$DEST"

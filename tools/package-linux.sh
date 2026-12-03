#!/usr/bin/env bash
# Package AlphaCut-maxxing for Linux as a portable directory.
#
# Mirrors tools/package-macos.sh: stages a release layout from the cargo
# release binaries, optionally bundles the pinned ONNX Runtime and an
# exported model, and can tar.gz the result with a SHA-256 checksum file.

set -euo pipefail

usage() {
    cat <<'USAGE'
Usage: package-linux.sh [options]

Assemble the Linux release package for AlphaCut-maxxing: a portable directory
with both executables, plus README, LICENSE, an icon, the model bootstrap
tools and the runtime setup script.

Options:
  --model <path>      Exported BEN3 ONNX graph to bundle as
                      model/ben3-1024.onnx.
  --dest <path>       Package destination directory.
                      Default: <repo root>/dist/alphacut-maxxing-linux-x64
                      (or alphacut-maxxing-linux-arm64, auto-detected from
                      uname -m).
  --build-dir <dir>   Cargo release directory that contains the binaries.
                      Default: <repo root>/target/release
  --with-runtime      Install the pinned ONNX Runtime libraries beside the
                      executables and bundle their license files.
  --tar               Also write <dest>.tar.gz with a
                      <dest>.tar.gz.sha256 checksum file.
  -h, --help          Show this help.
USAGE
}

die() {
    echo "package-linux.sh: $*" >&2
    exit 1
}

if command -v sha256sum >/dev/null 2>&1; then
    SHA256_TOOL=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
    SHA256_TOOL=(shasum -a 256)
else
    die 'No SHA-256 tool found (need sha256sum or shasum -a 256)'
fi

sha256_of() {
    "${SHA256_TOOL[@]}" "$1" | awk '{print $1}'
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"
MODEL=''
DEST=''
BUILD_DIR="$REPO_ROOT/target/release"
WITH_RUNTIME=0
MAKE_TAR=0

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
        --tar)
            MAKE_TAR=1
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

if [ -z "$DEST" ]; then
    UNAME_ARCH="$(uname -m)"
    case "$UNAME_ARCH" in
        x86_64|amd64) ARCH_TAG='x64' ;;
        aarch64|arm64) ARCH_TAG='arm64' ;;
        *) die "Unsupported architecture: $UNAME_ARCH (x86_64/amd64 or aarch64/arm64 is required; pass --dest explicitly)" ;;
    esac
    DEST="$REPO_ROOT/dist/alphacut-maxxing-linux-${ARCH_TAG}"
fi

DEST="${DEST%/}"
[ -n "$DEST" ] || die 'Package destination (--dest) must not be empty'
if [ -e "$DEST" ]; then
    die "Package destination already exists: $DEST"
fi
if [ "$MAKE_TAR" -eq 1 ] && [ -e "${DEST}.tar.gz" ]; then
    die "Tarball destination already exists: ${DEST}.tar.gz"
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
TAR_PARTIAL=''
trap '
    rm -rf "${STAGING:-}"
    if [ -n "${TAR_PARTIAL:-}" ]; then
        rm -rf "$TAR_PARTIAL"
    fi
' EXIT

MODEL_DIR="$STAGING/model"
LICENSES_DIR="$STAGING/licenses"
TOOLS_DIR="$STAGING/tools"
ASSETS_DIR="$STAGING/assets"

mkdir -p "$MODEL_DIR" "$LICENSES_DIR" "$TOOLS_DIR" "$ASSETS_DIR"

cp "$BUILD_DIR/alphacut" "$STAGING/alphacut"
cp "$BUILD_DIR/alphacut-desktop" "$STAGING/alphacut-desktop"
chmod 755 "$STAGING/alphacut" "$STAGING/alphacut-desktop"

cp "$REPO_ROOT/assets/icon-256.png" "$ASSETS_DIR/icon-256.png"
cp "$REPO_ROOT/README.md" "$REPO_ROOT/README.ja.md" "$STAGING/"
cp "$REPO_ROOT/LICENSE" "$STAGING/LICENSE"
cp "$REPO_ROOT/licenses/THIRD-PARTY-NOTICES.md" "$LICENSES_DIR/THIRD-PARTY-NOTICES.md"
cp "$REPO_ROOT/licenses/BEN3-MIT.txt" "$LICENSES_DIR/BEN3-MIT.txt"
cp "$REPO_ROOT/licenses/DINOv3.md" "$LICENSES_DIR/DINOv3.md"
cp -R "$REPO_ROOT/licenses/fonts" "$LICENSES_DIR/fonts"
# The model documentation travels with the model directory so an extracted
# package can verify what ben3-1024.onnx was prepared from.
cp "$REPO_ROOT/licenses/BEN3-MIT.txt" "$MODEL_DIR/BEN3-MIT.txt"
cp "$REPO_ROOT/licenses/DINOv3.md" "$MODEL_DIR/DINOv3.md"
if [ -n "$MODEL" ]; then
    cp "$MODEL" "$MODEL_DIR/ben3-1024.onnx"
fi

# Ship the model bootstrap script and exporter so an extracted Linux
# release can prepare the model directly.
cp "$SCRIPT_DIR/prepare-model.sh" "$TOOLS_DIR/prepare-model.sh"
chmod 755 "$TOOLS_DIR/prepare-model.sh"
cp "$SCRIPT_DIR/export_ben3.py" "$TOOLS_DIR/export_ben3.py"
cp "$SCRIPT_DIR/install-runtime-linux.sh" "$STAGING/install-runtime-linux.sh"
chmod 755 "$STAGING/install-runtime-linux.sh"

if [ "$WITH_RUNTIME" -eq 1 ]; then
    # The runtime libraries land beside the executables; the runtime
    # notices land in licenses/ together with the project notices.
    bash "$SCRIPT_DIR/install-runtime-linux.sh" --dest "$STAGING"
fi

mv "$STAGING" "$DEST"

if [ "$MAKE_TAR" -eq 1 ]; then
    TAR_PATH="${DEST}.tar.gz"
    TAR_PARTIAL="${TAR_PATH}.partial-$$"
    (
        cd "$(dirname "$DEST")"
        tar -czf "$(basename "$TAR_PARTIAL")" "$(basename "$DEST")"
    )
    mv "$TAR_PARTIAL" "$TAR_PATH"
    TAR_PARTIAL=''
    printf '%s  %s\n' "$(sha256_of "$TAR_PATH")" "$(basename "$TAR_PATH")" > "${DEST}.tar.gz.sha256"
fi

echo "$DEST"

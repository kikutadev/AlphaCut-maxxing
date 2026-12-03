#!/usr/bin/env bash
# Install the pinned ONNX Runtime native library for AlphaCut-maxxing on macOS.
#
# Downloads the pinned Microsoft.ML.OnnxRuntime NuGet package, verifies its
# SHA-256 checksum, extracts the osx-arm64 native library and installs it
# together with the license files that ship with the runtime.

set -euo pipefail

readonly RUNTIME_ID='microsoft.ml.onnxruntime'
readonly RUNTIME_VERSION='1.31.1'
readonly RUNTIME_SHA256='6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a'
readonly RUNTIME_URL='https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.31.1/microsoft.ml.onnxruntime.1.31.1.nupkg'
readonly RUNTIME_DYLIB='runtimes/osx-arm64/native/libonnxruntime.dylib'

usage() {
    cat <<'USAGE'
Usage: install-runtime-macos.sh [--dest <dir>] [--cache <dir>]

Download the pinned ONNX Runtime 1.31.1 native library (macOS arm64) for
AlphaCut-maxxing, verify its SHA-256 checksum, and install it with the ONNX
Runtime license files.

Options:
  --dest <dir>    Installation target directory.
                  Default: ${HOME}/Library/Application Support/AlphaCut-maxxing
  --cache <dir>   Download cache directory.
                  Default: ${HOME}/Library/Caches/AlphaCut-maxxing/runtime-cache
  -h, --help      Show this help.

The pinned NuGet package only ships the osx-arm64 library. On an Intel Mac,
install ONNX Runtime with Homebrew and point ALPHACUT_ORT at the library.
USAGE
}

die() {
    echo "install-runtime-macos.sh: $*" >&2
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

install_file() {
    local src=$1 target=$2 mode=$3
    if [ -e "$target" ]; then
        if [ "$(sha256_of "$src")" != "$(sha256_of "$target")" ]; then
            die "Another version already exists: $target"
        fi
        return 0
    fi
    cp "$src" "$target"
    chmod "$mode" "$target"
}

DEST=''
CACHE=''

while [ $# -gt 0 ]; do
    case "$1" in
        --dest)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            DEST=$2
            shift 2
            ;;
        --cache)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            CACHE=$2
            shift 2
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
    DEST="${HOME:-}"
    [ -n "$DEST" ] || die 'Cannot pick the default install destination: HOME is unset or empty; pass --dest explicitly'
    DEST="$DEST/Library/Application Support/AlphaCut-maxxing"
fi
if [ -z "$CACHE" ]; then
    CACHE="${HOME:-}"
    [ -n "$CACHE" ] || die 'Cannot pick the default download cache: HOME is unset or empty; pass --cache explicitly'
    CACHE="$CACHE/Library/Caches/AlphaCut-maxxing/runtime-cache"
fi

ARCH="$(uname -m)"
case "$ARCH" in
    arm64|aarch64)
        ;;
    x86_64)
        cat >&2 <<'INTEL'
install-runtime-macos.sh: Intel Macs are not covered by the pinned runtime.

The pinned NuGet package Microsoft.ML.OnnxRuntime 1.31.1 only ships the
macOS arm64 (osx-arm64) native library; it contains no osx-x64 build.

On an Intel Mac, install ONNX Runtime with Homebrew instead:

    brew install onnxruntime

Then point AlphaCut-maxxing at the Homebrew library. The library must expose
ONNX Runtime API 30 or later:

    export ALPHACUT_ORT=/usr/local/lib/libonnxruntime.dylib
INTEL
        exit 1
        ;;
    *)
        die "Unsupported architecture: $ARCH (arm64/aarch64 is required; Intel Macs need Homebrew ONNX Runtime)"
        ;;
esac

ARCHIVE="$CACHE/${RUNTIME_ID}.${RUNTIME_VERSION}.zip"
mkdir -p "$CACHE"
STAGING="$(mktemp -d "$CACHE/.install-runtime-XXXXXX")"
trap 'rm -rf "${STAGING:-}"' EXIT

if [ ! -f "$ARCHIVE" ]; then
    PARTIAL="$STAGING/download.part"
    curl --fail --location --silent --show-error --retry 2 --output "$PARTIAL" "$RUNTIME_URL"
    if [ "$(sha256_of "$PARTIAL")" != "$RUNTIME_SHA256" ]; then
        die 'Runtime checksum mismatch'
    fi
    mv "$PARTIAL" "$ARCHIVE"
fi
if [ "$(sha256_of "$ARCHIVE")" != "$RUNTIME_SHA256" ]; then
    die "Runtime checksum mismatch: $ARCHIVE (delete the cached archive and run this script again)"
fi

EXPANDED="$STAGING/expanded"
mkdir -p "$EXPANDED"
MEMBERS=('LICENSE' 'ThirdPartyNotices.txt' "$RUNTIME_DYLIB")
if command -v unzip >/dev/null 2>&1; then
    unzip -oq "$ARCHIVE" "${MEMBERS[@]}" -d "$EXPANDED"
else
    tar -xf "$ARCHIVE" -C "$EXPANDED" "${MEMBERS[@]}"
fi

mkdir -p "$DEST/licenses"
install_file "$EXPANDED/$RUNTIME_DYLIB" "$DEST/libonnxruntime.dylib" 755
install_file "$EXPANDED/LICENSE" "$DEST/licenses/ONNXRuntime-LICENSE.txt" 644
install_file "$EXPANDED/ThirdPartyNotices.txt" "$DEST/licenses/ONNXRuntime-ThirdPartyNotices.txt" 644

echo "$DEST"

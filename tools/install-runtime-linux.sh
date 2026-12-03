#!/usr/bin/env bash
# Install the pinned ONNX Runtime native libraries for AlphaCut-maxxing on Linux.
#
# Downloads the pinned Microsoft.ML.OnnxRuntime NuGet package, verifies its
# SHA-256 checksum, extracts the linux-x64 or linux-arm64 native libraries
# and installs them together with the license files that ship with the
# runtime. This is the CPU install path; for CUDA, install a CUDA build of
# ONNX Runtime yourself and point ALPHACUT_ORT at it.

set -euo pipefail

readonly RUNTIME_ID='microsoft.ml.onnxruntime'
readonly RUNTIME_VERSION='1.31.1'
readonly RUNTIME_SHA256='6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a'
readonly RUNTIME_URL='https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.31.1/microsoft.ml.onnxruntime.1.31.1.nupkg'

usage() {
    cat <<'USAGE'
Usage: install-runtime-linux.sh [--dest <dir>] [--cache <dir>] [--arch <x64|arm64>]

Download the pinned ONNX Runtime 1.31.1 native libraries (Linux x64 or
arm64) for AlphaCut-maxxing, verify their SHA-256 checksum, and install them
with the ONNX Runtime license files. This is the CPU install path: the
pinned MIT-licensed NuGet package ships CPU builds only.

Options:
  --dest <dir>        Installation target directory.
                      Default: ${XDG_DATA_HOME:-$HOME/.local/share}/alphacut-maxxing
  --cache <dir>       Download cache directory.
                      Default: ${XDG_CACHE_HOME:-$HOME/.cache}/alphacut-maxxing/runtime-cache
  --arch <x64|arm64>  Target architecture override. Default: auto-detected
                      from uname -m.
  -h, --help          Show this help.

Optional CUDA setup: the pinned package has no CUDA build. Install ONNX
Runtime with CUDA support yourself and point AlphaCut-maxxing at that library
with the ALPHACUT_ORT environment variable, for example:

    export ALPHACUT_ORT=/opt/onnxruntime/lib/libonnxruntime.so

The library must expose ONNX Runtime API 30 or later.
USAGE
}

die() {
    echo "install-runtime-linux.sh: $*" >&2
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
ARCH=''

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
        --arch)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            ARCH=$2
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
    if [ -n "${XDG_DATA_HOME:-}" ]; then
        DEST="$XDG_DATA_HOME/alphacut-maxxing"
    else
        [ -n "${HOME:-}" ] || die 'Cannot pick the default install destination: XDG_DATA_HOME and HOME are unset or empty; pass --dest explicitly'
        DEST="${HOME}/.local/share/alphacut-maxxing"
    fi
fi
if [ -z "$CACHE" ]; then
    if [ -n "${XDG_CACHE_HOME:-}" ]; then
        CACHE="$XDG_CACHE_HOME/alphacut-maxxing/runtime-cache"
    else
        [ -n "${HOME:-}" ] || die 'Cannot pick the default download cache: XDG_CACHE_HOME and HOME are unset or empty; pass --cache explicitly'
        CACHE="${HOME}/.cache/alphacut-maxxing/runtime-cache"
    fi
fi

if [ -n "$ARCH" ]; then
    case "$ARCH" in
        x64|arm64) ;;
        *) die "Unsupported --arch value: $ARCH (expected x64 or arm64)" ;;
    esac
else
    UNAME_ARCH="$(uname -m)"
    case "$UNAME_ARCH" in
        x86_64|amd64) ARCH='x64' ;;
        aarch64|arm64) ARCH='arm64' ;;
        *) die "Unsupported architecture: $UNAME_ARCH (x86_64/amd64 or aarch64/arm64 is required; pass --arch x64 or --arch arm64 explicitly)" ;;
    esac
fi
case "$ARCH" in
    x64) RID='linux-x64' ;;
    arm64) RID='linux-arm64' ;;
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
MEMBERS=(
    'LICENSE'
    'ThirdPartyNotices.txt'
    "runtimes/${RID}/native/libonnxruntime.so"
    "runtimes/${RID}/native/libonnxruntime_providers_shared.so"
)
if command -v unzip >/dev/null 2>&1; then
    unzip -oq "$ARCHIVE" "${MEMBERS[@]}" -d "$EXPANDED"
elif command -v bsdtar >/dev/null 2>&1; then
    bsdtar -xf "$ARCHIVE" -C "$EXPANDED" "${MEMBERS[@]}"
else
    tar -xf "$ARCHIVE" -C "$EXPANDED" "${MEMBERS[@]}"
fi
for MEMBER in "${MEMBERS[@]}"; do
    [ -f "$EXPANDED/$MEMBER" ] || die "Missing $MEMBER in the extracted runtime package"
done

mkdir -p "$DEST/licenses"
install_file "$EXPANDED/runtimes/${RID}/native/libonnxruntime.so" "$DEST/libonnxruntime.so" 755
install_file "$EXPANDED/runtimes/${RID}/native/libonnxruntime_providers_shared.so" "$DEST/libonnxruntime_providers_shared.so" 755
install_file "$EXPANDED/LICENSE" "$DEST/licenses/ONNXRuntime-LICENSE.txt" 644
install_file "$EXPANDED/ThirdPartyNotices.txt" "$DEST/licenses/ONNXRuntime-ThirdPartyNotices.txt" 644

echo "$DEST"

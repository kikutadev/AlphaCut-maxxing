#!/usr/bin/env bash
# Export the BEN3 ONNX graph for AlphaCut-maxxing (macOS/Linux host).
#
# Mirrors tools/prepare-model.ps1: downloads the pinned BEN3 checkpoint and
# the pinned ComfyUI-BEN3 reference implementation, prepares a uv-managed
# Python 3.13 environment with pinned export dependencies, and runs
# tools/export_ben3.py.

set -euo pipefail

readonly WEIGHTS_URL='https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/resolve/daa332318560b94800483f8670cbaf0c5dd1c4e9/ben3.safetensors'
readonly WEIGHTS_SHA256='c88a519487f0579d5c0a641209b2db73e9de8d7cc660b1b655c3962c44cbd01c'
readonly REFERENCE_URL='https://raw.githubusercontent.com/yebisu0529-ship-it/ComfyUI-BEN3/cfce04a13e61694af02745df5314a39ccf09498f/ben3_runtime.py'
readonly REFERENCE_SHA256='ffc9acd6d19d2808d25b26b4deaacaf936bf459a12904c33e6b9336d9b152120'
# torch==2.10.0 on PyPI pulls the ~2.5 GB CUDA build on Linux; the cpu wheel
# index ships a much smaller build. macOS and other OSes keep the plain PyPI
# wheel, which has no +cpu variant on the cpu index.
TORCH_SPEC='torch==2.10.0'
TORCH_INDEX_URL=''
case "$(uname -s)" in
    Linux)
        TORCH_SPEC='torch==2.10.0+cpu'
        TORCH_INDEX_URL='https://download.pytorch.org/whl/cpu'
        ;;
esac
readonly EXPORT_PACKAGES=(
    transformers==5.14.1
    onnx==1.23.2
    safetensors==0.8.0
    opencv-python-headless==4.14.0.94
    pillow==13.0.0
)

usage() {
    cat <<'USAGE'
Usage: prepare-model.sh [options]

Export the BEN3 generator to the ONNX graph that AlphaCut-maxxing loads. The
pinned BEN3 safetensors checkpoint and the pinned ComfyUI-BEN3 reference
implementation are downloaded and verified unless you supply your own.

Options:
  --weights <path>     BEN3 safetensors checkpoint to use instead of the
                       pinned download.
  --reference <path>   ComfyUI-BEN3 ben3_runtime.py to use instead of the
                       pinned download.
  --output <path>      ONNX graph to write.
                       Default: <repo root>/dist/model/ben3-<size>.onnx inside
                       a checkout (Cargo.toml present); otherwise the per-user
                       model directory that AlphaCut-maxxing already loads from.
  --size <n>           Fixed input size: 512, 768 or 1024. Default: 1024.
  --all-mask-heads     Export the original three-head graph instead of the
                       classifier-selected mask head.
  -h, --help           Show this help.
USAGE
}

die() {
    echo "prepare-model.sh: $*" >&2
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

get_pinned_file() {
    local url=$1 file=$2 expected=$3 partial
    if [ -e "$file" ]; then
        if [ "$(sha256_of "$file")" != "$expected" ]; then
            die "Checksum mismatch for $file"
        fi
        return 0
    fi
    partial="${file}.download-$$"
    curl --fail --location --silent --show-error --retry 2 --output "$partial" "$url" || {
        rm -f "$partial"
        die "Download failed: $url"
    }
    if [ "$(sha256_of "$partial")" != "$expected" ]; then
        rm -f "$partial"
        die "Checksum mismatch for $url"
    fi
    mv "$partial" "$file"
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"
MODEL_CACHE="$REPO_ROOT/dist/model-sources"
WEIGHTS=''
REFERENCE=''
OUTPUT=''
SIZE=1024
ALL_MASK_HEADS=0

while [ $# -gt 0 ]; do
    case "$1" in
        --weights)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            WEIGHTS=$2
            shift 2
            ;;
        --reference)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            REFERENCE=$2
            shift 2
            ;;
        --output)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            OUTPUT=$2
            shift 2
            ;;
        --size)
            [ $# -ge 2 ] || die "Option $1 requires an argument"
            SIZE=$2
            shift 2
            ;;
        --all-mask-heads)
            ALL_MASK_HEADS=1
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

case "$SIZE" in
    512|768|1024) ;;
    *) die "Invalid --size: $SIZE (expected 512, 768 or 1024)" ;;
esac

if [ -z "$OUTPUT" ]; then
    if [ -f "$REPO_ROOT/Cargo.toml" ]; then
        OUTPUT="$REPO_ROOT/dist/model/ben3-$SIZE.onnx"
    else
        # Extracted release ZIP: write to the per-user model directory the
        # engine already loads from, so signed .app bundles stay untouched.
        case "$(uname -s)" in
            Darwin)
                home_dir="${HOME:-}"
                [ -n "$home_dir" ] || die 'Cannot pick the default output: HOME is unset or empty; pass --output explicitly'
                OUTPUT="$home_dir/Library/Application Support/AlphaCut-maxxing/model/ben3-$SIZE.onnx"
                ;;
            *)
                if [ -n "${XDG_DATA_HOME:-}" ]; then
                    data_home=$XDG_DATA_HOME
                else
                    home_dir="${HOME:-}"
                    [ -n "$home_dir" ] || die 'Cannot pick the default output: HOME is unset or empty; pass --output explicitly'
                    data_home="$home_dir/.local/share"
                fi
                OUTPUT="$data_home/alphacut-maxxing/model/ben3-$SIZE.onnx"
                ;;
        esac
    fi
fi
if [ -e "$OUTPUT" ]; then
    die "Output already exists: $OUTPUT"
fi

mkdir -p "$MODEL_CACHE"
if [ -z "$WEIGHTS" ]; then
    WEIGHTS="$MODEL_CACHE/ben3.safetensors"
    get_pinned_file "$WEIGHTS_URL" "$WEIGHTS" "$WEIGHTS_SHA256"
fi
if [ -z "$REFERENCE" ]; then
    REFERENCE="$MODEL_CACHE/ben3_runtime.py"
    get_pinned_file "$REFERENCE_URL" "$REFERENCE" "$REFERENCE_SHA256"
fi

VENV="$REPO_ROOT/.export-venv"
EXPORT_PYTHON="$VENV/bin/python"
if [ ! -x "$EXPORT_PYTHON" ]; then
    if ! uv venv --python 3.13 "$VENV"; then
        die 'Could not create the model export environment'
    fi
fi
if [ ! -x "$EXPORT_PYTHON" ]; then
    die "Model export environment is missing $EXPORT_PYTHON"
fi

TORCH_INSTALL_ARGS=()
if [ -n "$TORCH_INDEX_URL" ]; then
    TORCH_INSTALL_ARGS+=(--extra-index-url "$TORCH_INDEX_URL")
fi
TORCH_INSTALL_ARGS+=("$TORCH_SPEC")
if ! uv pip install --python "$EXPORT_PYTHON" "${TORCH_INSTALL_ARGS[@]}" "${EXPORT_PACKAGES[@]}"; then
    die 'Could not install the model export tools'
fi

EXPORT_ARGS=(-X utf8 "$SCRIPT_DIR/export_ben3.py" --reference "$REFERENCE" --weights "$WEIGHTS" --output "$OUTPUT" --size "$SIZE")
if [ "$ALL_MASK_HEADS" -ne 1 ]; then
    EXPORT_ARGS+=(--selected-head)
fi

if ! "$EXPORT_PYTHON" "${EXPORT_ARGS[@]}"; then
    die 'BEN3 model export failed'
fi

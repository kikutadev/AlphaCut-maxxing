param(
    [string]$Weights,
    [string]$Reference,
    [string]$Output,
    [ValidateSet(512, 768, 1024)]
    [int]$Size = 1024,
    [switch]$AllMaskHeads
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$modelCache = Join-Path $root 'dist/model-sources'
if (!$Output) {
    if ((Test-Path -LiteralPath (Join-Path $root 'alphacut.exe') -PathType Leaf) -or (Test-Path -LiteralPath (Join-Path $root 'ben3-cutout.exe') -PathType Leaf)) {
        # Running inside an extracted GitHub Release ZIP: keep the model next
        # to the release layout instead of dist/.
        $Output = Join-Path $root "model/ben3-$Size.onnx"
    } else {
        $Output = Join-Path $root "dist/model/ben3-$Size.onnx"
    }
}

function Get-PinnedFile($Url, $File, $Sha256) {
    if (Test-Path -LiteralPath $File) {
        if ((Get-FileHash -LiteralPath $File).Hash -eq $Sha256) { return }
        throw "Checksum mismatch for $File"
    }
    # Include the PID so concurrent downloads of the same file never collide.
    $partial = "$File.download-$PID"
    try {
        curl.exe --fail --location --silent --show-error --retry 2 --output $partial $Url
        if ($LASTEXITCODE -ne 0) { throw "Download failed: $Url" }
        if ((Get-FileHash -LiteralPath $partial).Hash -ne $Sha256) { throw "Checksum mismatch for $Url" }
        Move-Item -LiteralPath $partial -Destination $File
    } finally {
        if (Test-Path -LiteralPath $partial) { Remove-Item -LiteralPath $partial -Force }
    }
}

if (Test-Path -LiteralPath $Output) { throw "Output already exists: $Output" }
New-Item -ItemType Directory -Path $modelCache -Force | Out-Null
if (!$Weights) {
    $Weights = Join-Path $modelCache 'ben3.safetensors'
    Get-PinnedFile 'https://huggingface.co/StudioYebisu-ship-it/BEN3-safetensors-ComfyUI/resolve/daa332318560b94800483f8670cbaf0c5dd1c4e9/ben3.safetensors' $Weights 'C88A519487F0579D5C0A641209B2DB73E9DE8D7CC660B1B655C3962C44CBD01C'
}
if (!$Reference) {
    $Reference = Join-Path $modelCache 'ben3_runtime.py'
    Get-PinnedFile 'https://raw.githubusercontent.com/yebisu0529-ship-it/ComfyUI-BEN3/cfce04a13e61694af02745df5314a39ccf09498f/ben3_runtime.py' $Reference 'FFC9ACD6D19D2808D25B26B4DEAACAF936BF459A12904C33E6B9336D9B152120'
}

$venv = Join-Path $root '.export-venv'
$exportPython = Join-Path $venv 'Scripts/python.exe'
if (!(Test-Path -LiteralPath $exportPython)) {
    uv venv --python 3.13 $venv
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the model export environment' }
}
$packages = @('torch==2.10.0+cpu', 'transformers==5.14.1', 'onnx==1.23.2', 'safetensors==0.8.0', 'opencv-python-headless==4.14.0.94', 'pillow==13.0.0')
uv pip install --python $exportPython --extra-index-url https://download.pytorch.org/whl/cpu @packages
if ($LASTEXITCODE -ne 0) { throw 'Could not install the model export tools' }

$exportArgs = @(
    '-X', 'utf8', (Join-Path $PSScriptRoot 'export_ben3.py'),
    '--reference', $Reference, '--weights', $Weights, '--output', $Output, '--size', $Size
)
if (!$AllMaskHeads) { $exportArgs += '--selected-head' }
& $exportPython @exportArgs
if ($LASTEXITCODE -ne 0) { throw 'BEN3 model export failed' }

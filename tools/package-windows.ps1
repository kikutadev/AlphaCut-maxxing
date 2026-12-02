param(
    [string]$Model,
    [string]$Destination = (Join-Path $PSScriptRoot '../dist/ben3-cutout-win-x64'),
    [string]$BuildDirectory = (Join-Path $PSScriptRoot '../target/x86_64-pc-windows-msvc/release'),
    [switch]$WithRuntime
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$binaries = @('ben3-cutout.exe', 'ben3-cutout-desktop.exe')
$Destination = [System.IO.Path]::GetFullPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "Package destination already exists: $Destination" }
foreach ($binary in $binaries) {
    if (!(Test-Path -LiteralPath (Join-Path $BuildDirectory $binary) -PathType Leaf)) {
        throw 'Build both binaries with cargo build --locked --release --target x86_64-pc-windows-msvc'
    }
}
if ($Model -and !(Test-Path -LiteralPath $Model -PathType Leaf)) { throw "Model not found: $Model" }

$staging = "$Destination.partial-$PID"
$modelDir = Join-Path $staging 'model'
New-Item -ItemType Directory -Path $staging, $modelDir -Force | Out-Null
foreach ($binary in $binaries) {
    Copy-Item -LiteralPath (Join-Path $BuildDirectory $binary) -Destination $staging
}
Copy-Item -LiteralPath (Join-Path $root 'README.md'), (Join-Path $root 'LICENSE') -Destination $staging
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-runtime.ps1') -Destination $staging
if ($WithRuntime) {
    & (Join-Path $PSScriptRoot 'install-runtime.ps1') -Destination $staging -Cache (Join-Path $root 'dist/nuget') | Out-Null
}
Copy-Item -LiteralPath (Join-Path $root 'licenses/BEN3-MIT.txt'), (Join-Path $root 'licenses/DINOv3.md') -Destination $modelDir
if ($Model) {
    Copy-Item -LiteralPath $Model -Destination (Join-Path $modelDir 'ben3-1024.onnx')
}
Move-Item -LiteralPath $staging -Destination $Destination
Write-Output $Destination

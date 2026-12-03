param(
    [string]$Model,
    [string]$Destination = (Join-Path $PSScriptRoot '../dist/alphacut-maxxing-win-x64'),
    [string]$BuildDirectory,
    [switch]$WithRuntime,
    [switch]$Zip
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$binaries = @('alphacut.exe', 'alphacut-desktop.exe')
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "Package destination already exists: $Destination" }
if ($Zip -and (Test-Path -LiteralPath "$Destination.zip")) { throw "Package destination already exists: $Destination.zip" }
if ($PSBoundParameters.ContainsKey('BuildDirectory')) {
    $BuildDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BuildDirectory)
} else {
    foreach ($candidate in @(
            (Join-Path $PSScriptRoot '../target/x86_64-pc-windows-msvc/release'),
            (Join-Path $PSScriptRoot '../target/release'))) {
        $missing = @($binaries | Where-Object { !(Test-Path -LiteralPath (Join-Path $candidate $_) -PathType Leaf) })
        if (!$missing) {
            $BuildDirectory = [System.IO.Path]::GetFullPath($candidate)
            break
        }
    }
}
foreach ($binary in $binaries) {
    if (!$BuildDirectory -or !(Test-Path -LiteralPath (Join-Path $BuildDirectory $binary) -PathType Leaf)) {
        throw 'Build both binaries with cargo build --locked --release --target x86_64-pc-windows-msvc'
    }
}
if ($Model) {
    $Model = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Model)
    if (!(Test-Path -LiteralPath $Model -PathType Leaf)) { throw "Model not found: $Model" }
}

$staging = "$Destination.partial-$PID"
$modelDir = Join-Path $staging 'model'
$flectDir = Join-Path $staging 'integrations/flect'
$licensesDir = Join-Path $staging 'licenses'
$toolsDir = Join-Path $staging 'tools'
try {
    New-Item -ItemType Directory -Path $staging, $modelDir, $flectDir, $licensesDir, $toolsDir -Force | Out-Null
    foreach ($binary in $binaries) {
        Copy-Item -LiteralPath (Join-Path $BuildDirectory $binary) -Destination $staging
    }
    Copy-Item -LiteralPath (Join-Path $root 'README.md'), (Join-Path $root 'README.ja.md'), (Join-Path $root 'LICENSE') -Destination $staging
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-runtime.ps1') -Destination $staging
    if ($WithRuntime) {
        & (Join-Path $PSScriptRoot 'install-runtime.ps1') -Destination $staging -Cache (Join-Path $root 'dist/nuget') | Out-Null
    }
    # integrations/flect/README.md links ../../licenses/Flect-Apache-2.0.txt, so the license
    # is staged as staging/licenses/Flect-Apache-2.0.txt to keep that relative link working.
    Copy-Item -LiteralPath (Join-Path $root 'integrations/flect/README.md'), (Join-Path $root 'integrations/flect/ben3-backend.patch') -Destination $flectDir
    Copy-Item -LiteralPath (Join-Path $root 'licenses/Flect-Apache-2.0.txt') -Destination $licensesDir
    Copy-Item -LiteralPath (Join-Path $root 'licenses/BEN3-MIT.txt'), (Join-Path $root 'licenses/DINOv3.md') -Destination $modelDir
    Copy-Item -LiteralPath (Join-Path $root 'licenses/BEN3-MIT.txt'), (Join-Path $root 'licenses/DINOv3.md') -Destination $licensesDir
    Copy-Item -LiteralPath (Join-Path $root 'licenses/fonts') -Destination $licensesDir -Recurse
    # Ship the model bootstrap scripts and the third-party notices so an
    # extracted GitHub Release ZIP is self-contained and can prepare the
    # model with tools/prepare-model.ps1 alone.
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'prepare-model.ps1') -Destination $toolsDir
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'export_ben3.py') -Destination $toolsDir
    Copy-Item -LiteralPath (Join-Path $root 'licenses/THIRD-PARTY-NOTICES.md') -Destination $licensesDir
    if ($Model) {
        Copy-Item -LiteralPath $Model -Destination (Join-Path $modelDir 'ben3-1024.onnx')
    }
    Move-Item -LiteralPath $staging -Destination $Destination
} finally {
    if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
}
if ($Zip) {
    $zipPath = "$Destination.zip"
    if (Test-Path -LiteralPath $zipPath) { throw "Package destination already exists: $zipPath" }
    $zipName = Split-Path -Leaf $zipPath
    $partialZip = Join-Path ([System.IO.Path]::GetDirectoryName($Destination)) "$zipName.partial-$PID.zip"
    try {
        Compress-Archive -LiteralPath $Destination -DestinationPath $partialZip
        Move-Item -LiteralPath $partialZip -Destination $zipPath
    } finally {
        if (Test-Path -LiteralPath $partialZip) { Remove-Item -LiteralPath $partialZip -Force }
    }
    $hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    [System.IO.File]::WriteAllText("$zipPath.sha256", "$hash *$zipName`n")
}
Write-Output $Destination

param(
    [string]$Destination = $PSScriptRoot,
    [string]$Cache = (Join-Path $env:LOCALAPPDATA 'AlphaCut-maxxing/runtime-cache')
)

$ErrorActionPreference = 'Stop'
$id = 'microsoft.windows.ai.machinelearning'
$version = '2.6.93'
$sha256 = '219BD7862A617F63F95E598C1C7E3B7C21C1E0FA28BF54FF9E6484D72FF6EBA6'
$native = 'runtimes/win-x64/native'
$items = @{
    "$native/onnxruntime.dll" = 'onnxruntime.dll'
    "$native/DirectML.dll" = 'DirectML.dll'
    'license.txt' = 'licenses/Windows-ML-LICENSE.txt'
    'ThirdPartyNotices.txt' = 'licenses/Windows-ML-ThirdPartyNotices.txt'
}

New-Item -ItemType Directory -Path $Cache -Force | Out-Null
$archive = Join-Path $Cache "$id.$version.zip"
if (!(Test-Path -LiteralPath $archive)) {
    $partial = "$archive.download-$PID"
    $url = "https://api.nuget.org/v3-flatcontainer/$id/$version/$id.$version.nupkg"
    curl.exe --fail --location --silent --show-error --retry 2 --output $partial $url
    if ($LASTEXITCODE -ne 0) { throw "Runtime download failed: $url" }
    if ((Get-FileHash -LiteralPath $partial).Hash -ne $sha256) { throw 'Runtime checksum mismatch' }
    Move-Item -LiteralPath $partial -Destination $archive
}
if ((Get-FileHash -LiteralPath $archive).Hash -ne $sha256) { throw "Runtime checksum mismatch: $archive" }

$expanded = Join-Path $Cache "$id.$version-$PID"
try {
    New-Item -ItemType Directory -Path $expanded, $Destination, (Join-Path $Destination 'licenses') -Force | Out-Null
    $files = [string[]]$items.Keys
    tar.exe -xf $archive -C $expanded @files
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract the Windows ML runtime' }
    foreach ($entry in $items.GetEnumerator()) {
        $source = Join-Path $expanded $entry.Key
        $target = Join-Path $Destination $entry.Value
        if (Test-Path -LiteralPath $target) {
            if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $target).Hash) {
                throw "Another version already exists: $target"
            }
        } else {
            Copy-Item -LiteralPath $source -Destination $target
        }
    }
} finally {
    if (Test-Path -LiteralPath $expanded) { Remove-Item -LiteralPath $expanded -Recurse -Force }
}
Write-Output $Destination

$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$target = "aarch64-linux-android"
$magiskDir = Join-Path $root "magisk"
$distDir = Join-Path $root "dist"
$stageRoot = Join-Path $root "build\staging"

Write-Host "Building Rust binary (target $target)..."
Push-Location $root
try {
    cargo build --release --target $target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$builtBin = Join-Path $root "target\$target\release\nvt"
if (-not (Test-Path $builtBin)) { throw "Built binary not found: $builtBin" }
$builtMerge = Join-Path $root "target\$target\release\touchmerge"
if (-not (Test-Path $builtMerge)) { throw "Built binary not found: $builtMerge" }

if (Test-Path $stageRoot) { Remove-Item -Recurse -Force $stageRoot }
New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null
New-Item -ItemType Directory -Path $distDir -Force | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem

$modules = Get-ChildItem -Path $magiskDir -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName "module.prop") }
if (-not $modules) { throw "No Magisk modules found under $magiskDir" }

$artifacts = @()
foreach ($mod in $modules) {
    $props = @{}
    Get-Content (Join-Path $mod.FullName "module.prop") | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { $props[$matches[1]] = $matches[2].Trim() }
    }
    $id = if ($props.ContainsKey("id")) { $props["id"] } else { $mod.Name }
    $version = if ($props.ContainsKey("version")) { $props["version"] } else { "unknown" }

    $staging = Join-Path $stageRoot $mod.Name
    New-Item -ItemType Directory -Path $staging -Force | Out-Null
    Copy-Item -Path (Join-Path $mod.FullName "*") -Destination $staging -Recurse -Force

    # Modules carrying the helper get the freshly built binary from Cargo.
    if (Test-Path (Join-Path $mod.FullName "nvt")) {
        Copy-Item -Force $builtBin (Join-Path $staging "nvt")
    }
    if (Test-Path (Join-Path $mod.FullName "touchmerge")) {
        Copy-Item -Force $builtMerge (Join-Path $staging "touchmerge")
    }

    $zipName = "$id-$version.zip"
    $zipPath = Join-Path $distDir $zipName
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }

    Write-Host "Packaging $id ($version) -> $zipPath"
    $archive = [System.IO.Compression.ZipFile]::Open($zipPath, "Create")
    try {
        Get-ChildItem -Recurse -File $staging | ForEach-Object {
            $entry = $_.FullName.Substring($staging.Length + 1) -replace '\\', '/'
            $null = [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $_.FullName, $entry)
        }
    } finally {
        $archive.Dispose()
    }
    $artifacts += $zipPath
}

Remove-Item -Recurse -Force $stageRoot

$sumLines = foreach ($zip in $artifacts) {
    $hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLower()
    "$hash  $(Split-Path -Leaf $zip)"
}
$sumFile = Join-Path $distDir "SHA256SUMS.txt"
Set-Content -Path $sumFile -Value $sumLines -Encoding ascii

Write-Host "Done:"
$artifacts | ForEach-Object { Write-Host "  $_" }
Write-Host "Checksums: $sumFile"

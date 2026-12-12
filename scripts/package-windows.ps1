<#
.SYNOPSIS
    Builds a portable Windows release bundle for CrabSpace (crabspace.exe + README + LICENSE + SHA-256).
#>
$ErrorActionPreference = "Stop"

Write-Host "==> Running tests..."
cargo test --workspace
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Building release binary (crabspace.exe)..."
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$version = "0.1.0"
$bundleName = "crabspace-$version-windows-x64"
$distRoot = Join-Path (Get-Location) "dist"
$bundleDir = Join-Path $distRoot $bundleName
$zipPath = Join-Path $distRoot "$bundleName.zip"

if (Test-Path $bundleDir) { Remove-Item -Recurse -Force $bundleDir }
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
New-Item -ItemType Directory -Force -Path $bundleDir | Out-Null

Copy-Item "target\release\crabspace.exe" (Join-Path $bundleDir "crabspace.exe")
Copy-Item "README.md" (Join-Path $bundleDir "README.md")
Copy-Item "LICENSE" (Join-Path $bundleDir "LICENSE")

Compress-Archive -Path "$bundleDir\*" -DestinationPath $zipPath -CompressionLevel Optimal
$hash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash
Set-Content -Path "$zipPath.sha256" -Value "$hash  $bundleName.zip"

Write-Host "==> Portable bundle ready:"
Write-Host "    $zipPath"
Write-Host "    SHA256: $hash"

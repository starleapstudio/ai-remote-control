# Build + zip Windows agent for machines without Rust.
# Usage (from repo root, on Windows):
#   powershell -File scripts/package_agent_win.ps1

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

Write-Host "Building iremote-agent (release)..."
cargo build -p iremote-agent --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$OutDir = Join-Path $Root "dist/iremote-agent-windows-x64"
$ZipPath = Join-Path $Root "dist/iremote-agent-windows-x64.zip"
$Exe = Join-Path $Root "target/release/iremote-agent.exe"
$Readme = Join-Path $Root "apps/agent-win/packaging/README.txt"

if (-not (Test-Path $Exe)) {
    throw "missing release binary: $Exe"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Copy-Item -Force $Exe (Join-Path $OutDir "iremote-agent.exe")
Copy-Item -Force $Readme (Join-Path $OutDir "README.txt")

if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path (Join-Path $OutDir "*") -DestinationPath $ZipPath -Force

Write-Host "Packaged: $ZipPath"
Get-ChildItem $OutDir | Format-Table Name, Length

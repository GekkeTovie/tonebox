# Builds Tonebox and its installer, and puts the installer in dist\ (ready for a GitHub release).
# Needs Rust (https://rustup.rs) with the MSVC toolchain. Run from this folder:
#   powershell -ExecutionPolicy Bypass -File build-installer.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

Write-Host "Building Tonebox $version..."
cargo build --release
if ($LASTEXITCODE) { throw "Tonebox didn't build." }

Write-Host "Building the installer..."
cargo build --release --manifest-path installer\Cargo.toml
if ($LASTEXITCODE) { throw "The installer didn't build." }

New-Item -ItemType Directory -Force dist | Out-Null
$out = "dist\Tonebox-Setup-$version.exe"
Copy-Item installer\target\release\tonebox-setup.exe $out -Force
$hash = (Get-FileHash $out -Algorithm SHA256).Hash
"$hash  Tonebox-Setup-$version.exe" | Set-Content "dist\Tonebox-Setup-$version.exe.sha256" -Encoding ascii
Write-Host "Done: $out"
Write-Host "SHA-256: $hash"

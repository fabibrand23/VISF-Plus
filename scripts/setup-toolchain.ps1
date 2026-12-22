# VISF+ - installs everything needed to build the mod on Windows 10/11:
#   * Git                       (winget: Git.Git)
#   * Rust (rustup, stable MSVC) (winget: Rustlang.Rustup)
#   * MSVC C++ Build Tools + Windows SDK (winget: Microsoft.VisualStudio.2022.BuildTools, VCTools workload)
# Safe to run repeatedly: anything already installed is skipped.
$ErrorActionPreference = 'Stop'

function Write-Step($msg) { Write-Host "`n==> $msg" -ForegroundColor Cyan }

function Update-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = "$machine;$user;$env:USERPROFILE\.cargo\bin"
}

function Test-Msvc {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) { return $false }
    $p = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    return [bool]$p
}

if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    throw 'winget not found. Install "App Installer" from the Microsoft Store, then run this again.'
}

Update-SessionPath

Write-Step 'Git'
if (Get-Command git -ErrorAction SilentlyContinue) {
    Write-Host 'Git already installed.'
} else {
    winget install --id Git.Git -e --silent --accept-package-agreements --accept-source-agreements
    Update-SessionPath
}

Write-Step 'Microsoft C++ Build Tools (MSVC linker + Windows SDK)'
if (Test-Msvc) {
    Write-Host 'MSVC Build Tools already installed.'
} else {
    Write-Host 'Installing Visual Studio 2022 Build Tools (C++ workload). This downloads ~2-3 GB and needs ONE admin (UAC) confirmation...' -ForegroundColor Yellow
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements `
        --override '--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    if (-not (Test-Msvc)) { throw 'MSVC Build Tools are still missing after install. Re-run this script, or install "Desktop development with C++" via the Visual Studio Installer.' }
}

Write-Step 'Rust (rustup, stable-x86_64-pc-windows-msvc)'
if (Get-Command rustup -ErrorAction SilentlyContinue) {
    Write-Host 'rustup already installed.'
} else {
    winget install --id Rustlang.Rustup -e --silent --accept-package-agreements --accept-source-agreements
    Update-SessionPath
}
if (-not (Get-Command rustup -ErrorAction SilentlyContinue)) { throw 'rustup not found after install. Open a NEW terminal and run this again.' }
rustup set profile minimal
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup default stable-x86_64-pc-windows-msvc
cargo --version
rustc --version

Write-Host "`nToolchain ready." -ForegroundColor Green

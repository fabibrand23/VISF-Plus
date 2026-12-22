# Builds the VISF+ exactly like the official BBC Mods universal release
# (same crates, same release profiles), runs the VISF unit tests, and packs dist\:
#   dist\VISF+.dll            the mod (Undress, Classic Mode, First Person, VISF + new features)
#   dist\bridge\bbc_mods.dll  goes to mods\intimacy: the other BBC plugins look for this name
#   dist\VISF+-<ver>.zip      release zip: one folder, mods\, to unpack beside vodka.exe
param([switch]$SkipTests)
. "$PSScriptRoot\common.ps1"
Assert-Toolchain

$env:CARGO_TARGET_DIR = Get-CargoTargetDir
$ver = Get-EditionVersion
Write-Host "VISF+ $ver  (build dir: $env:CARGO_TARGET_DIR)" -ForegroundColor Magenta
Push-Location $RepoRoot
try {
    if (-not $SkipTests) {
        Write-Step 'Testing VISF+ (intimacy) + payload'
        Invoke-Tool cargo test --lib --manifest-path mods/intimacy/Cargo.toml
        Invoke-Tool cargo test --lib --manifest-path payload/Cargo.toml
        Invoke-Tool cargo test --lib --manifest-path bridge/Cargo.toml
    }

    Write-Step 'Building VISF+.dll (release)'
    Invoke-Tool cargo build --release --manifest-path payload/Cargo.toml
    Invoke-Tool cargo build --release --manifest-path bridge/Cargo.toml


    Write-Step 'Packing dist\'
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
    $rel = Join-Path $env:CARGO_TARGET_DIR 'release'
    $bridgeDir = Join-Path $DistDir 'bridge'
    New-Item -ItemType Directory -Force -Path $bridgeDir | Out-Null
    Copy-Item -Force (Join-Path $rel 'visf_plus.dll') (Join-Path $DistDir 'VISF+.dll')
    Copy-Item -Force (Join-Path $rel 'bbc_mods.dll') (Join-Path $bridgeDir 'bbc_mods.dll')
    # (VODKA loads the mod itself: the xinput1_4.dll loader is no longer part of it.)
    Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $DistDir 'xinput1_4.dll'), (Join-Path $DistDir 'bbc_mods.dll')

    $stage = Join-Path $env:TEMP "visf-teleport-zip-$PID"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'mods\intimacy\settings') | Out-Null
    Copy-Item (Join-Path $DistDir 'VISF+.dll') (Join-Path $stage 'mods')
    Copy-Item (Join-Path $bridgeDir 'bbc_mods.dll') (Join-Path $stage 'mods\intimacy')
    $packsDst = Join-Path $stage 'mods\intimacy\packs'
    New-Item -ItemType Directory -Force -Path $packsDst | Out-Null
    Copy-Item -Recurse -Force (Join-Path $RepoRoot 'mods\intimacy\packs\*') $packsDst
    $voicesDst = Join-Path $stage 'mods\intimacy\voices'
    New-Item -ItemType Directory -Force -Path $voicesDst | Out-Null
    Copy-Item -Recurse -Force (Join-Path $RepoRoot 'mods\intimacy\voices\*') $voicesDst
    $soundsDst = Join-Path $stage 'mods\intimacy\sounds'
    New-Item -ItemType Directory -Force -Path $soundsDst | Out-Null
    Copy-Item -Recurse -Force (Join-Path $RepoRoot 'mods\intimacy\sounds\*') $soundsDst
    $soloDst = Join-Path $stage 'mods\intimacy\solo'
    New-Item -ItemType Directory -Force -Path $soloDst | Out-Null
    Copy-Item -Recurse -Force (Join-Path $RepoRoot 'mods\intimacy\solo\*') $soloDst
    Copy-Item -Force (Join-Path $RepoRoot 'mods\intimacy\README.txt') (Join-Path $stage 'mods\intimacy\README.txt')
    Copy-Item -Force (Join-Path $RepoRoot 'mods\intimacy\VISF-PLUS-GUIDE.txt') (Join-Path $stage 'mods\intimacy\VISF-PLUS-GUIDE.txt')
    # (An update must not overwrite an edited clothes list: whoever unpacks the zip by hand is asked
    # by Windows.)
    Copy-Item -Force (Join-Path $RepoRoot 'mods\intimacy\clothes\*.txt') (Join-Path $stage 'mods\intimacy\settings')
    Copy-Item (Join-Path $RepoRoot 'README.md') (Join-Path $stage 'mods\intimacy\README-VISF-Plus.md')
    $zip = Join-Path $DistDir "VISF+-$ver.zip"
    if (Test-Path $zip) { Remove-Item -Force $zip }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
    Remove-Item -Recurse -Force $stage

    $dll = Join-Path $DistDir 'VISF+.dll'
    Write-Ok "VISF+.dll     $((Get-Item $dll).Length) bytes  sha256 $(Get-Sha256 $dll)"
    Write-Ok "zip           $zip"
} finally { Pop-Location }

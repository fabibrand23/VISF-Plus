# Shared helpers for the VISF+ scripts (dot-sourced).
$ErrorActionPreference = 'Stop'

$script:RepoRoot = Split-Path -Parent $PSScriptRoot
$script:ConfigFile = Join-Path $RepoRoot 'install-target.txt'
$script:DistDir = Join-Path $RepoRoot 'dist'
$script:BackupDirName = 'mods\intimacy\backup'

function Write-Step($msg) { Write-Host "`n==> $msg" -ForegroundColor Cyan }
function Write-Ok($msg) { Write-Host "    $msg" -ForegroundColor Green }
function Write-Warn2($msg) { Write-Host "    $msg" -ForegroundColor Yellow }

function Update-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = "$machine;$user;$env:USERPROFILE\.cargo\bin"
}

function Assert-Toolchain {
    Update-SessionPath
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Rust (cargo) not found. Run VISF-Plus-Setup.bat first.'
    }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        throw 'Git not found. Run VISF-Plus-Setup.bat first.'
    }
}

# MSVC's linker fails on paths over 260 chars; keep the build folder short when the repo lives deep.
function Get-CargoTargetDir {
    if ($env:VISF_TARGET_DIR) { return $env:VISF_TARGET_DIR }
    $local = Join-Path $RepoRoot 'target'
    if ($local.Length -le 80) { return $local }
    return (Join-Path $env:TEMP 'visf-teleport-target')
}

function Get-EditionVersion {
    Push-Location $RepoRoot
    try {
        $tag = Get-ToolOutput git describe --tags --abbrev=0 | Select-Object -First 1
        if (-not $tag) { $tag = 'v0.0.0' }
        return "$($tag.TrimStart('v'))-plus"
    } finally { Pop-Location }
}

function Test-VodkaDir([string]$dir) {
    return $dir -and (Test-Path (Join-Path $dir 'vodka.exe'))
}

# Finds the VODKA folder (where vodka.exe lies).
function Get-VodkaDir([string]$override) {
    if ($override) {
        if (Test-VodkaDir $override) { return (Resolve-Path $override).Path }
        throw "No vodka.exe in '$override'."
    }
    if (Test-Path $ConfigFile) {
        $saved = (Get-Content $ConfigFile -Raw).Trim()
        if (Test-VodkaDir $saved) { return $saved }
    }
    $candidates = @()
    foreach ($drive in (Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Root -match '^[A-Z]:\\$' })) {
        foreach ($rel in 'Games\Grand Theft Auto VI\vodka-win64', 'Grand Theft Auto VI\vodka-win64',
            'SteamLibrary\steamapps\common\Grand Theft Auto VI\vodka-win64', 'Program Files\Grand Theft Auto VI\vodka-win64') {
            $candidates += (Join-Path $drive.Root $rel)
        }
    }
    foreach ($c in $candidates) {
        if (Test-VodkaDir $c) {
            Set-Content -Path $ConfigFile -Value $c -Encoding UTF8
            return $c
        }
    }
    $entered = Read-Host 'VODKA folder not found. Paste the folder that contains vodka.exe'
    $entered = $entered.Trim('"', ' ')
    if (-not (Test-VodkaDir $entered)) { throw "No vodka.exe in '$entered'." }
    Set-Content -Path $ConfigFile -Value $entered -Encoding UTF8
    return $entered
}

# Only the running game (vodka.exe) blocks an install; the VODKA launcher may stay open. As a final
# guard the DLL must be openable exclusively.
function Assert-GameClosed([string]$vodkaDir) {
    if ($env:VISF_SKIP_PROCESS_CHECK -eq "1") { return }  # only for testing against a copy of the folder
    if (Get-Process -Name 'vodka' -ErrorAction SilentlyContinue) {
        throw 'GTA 6 (vodka.exe) is running - close the game first. The VODKA launcher may stay open.'
    }
    foreach ($name in 'mods\VISF+.dll', 'mods\intimacy\bbc_mods.dll', 'mods\bbc_mods.dll', 'bbc_mods.dll') {
        $dll = Join-Path $vodkaDir $name
        if (-not (Test-Path $dll)) { continue }
        try { $fs = [IO.File]::Open($dll, 'Open', 'ReadWrite', 'None'); $fs.Close() }
        catch { throw "$dll is in use by another program - close GTA 6 first." }
    }
}

function Get-Sha256([string]$path) { (Get-FileHash -Algorithm SHA256 -Path $path).Hash.ToLowerInvariant() }

# Runs a native tool (cargo, git) without PowerShell 5.1 turning its stderr progress output into
# terminating errors; throws only on a non-zero exit code.
function Invoke-Tool {
    $Exe = $args[0]
    $ToolArgs = @($args | Select-Object -Skip 1)
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $Exe @ToolArgs 2>&1 | ForEach-Object {
            $line = if ($_ -is [System.Management.Automation.ErrorRecord]) { $_.Exception.Message } else { "$_" }
            if ($line.Trim()) { Write-Host "    $line" }
        }
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $old }
    if ($code -ne 0) { throw "$Exe $($ToolArgs -join ' ') failed (exit $code)." }
}

# Like Invoke-Tool but returns stdout lines and never throws (for queries such as git describe).
function Get-ToolOutput {
    $Exe = $args[0]
    $ToolArgs = @($args | Select-Object -Skip 1)
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { $out = & $Exe @ToolArgs 2>$null } finally { $ErrorActionPreference = $old }
    return $out
}

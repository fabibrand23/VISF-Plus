# Removes VISF+: mods\VISF+.dll goes to mods\intimacy\backup. Your settings, voices, packs and
# lists in mods\intimacy stay (delete that folder yourself if you want them gone, too).
# (To switch it off only for a while: the Mods page of VODKA's launcher.)
param([string]$GameDir)
. "$PSScriptRoot\common.ps1"

$vodka = Get-VodkaDir $GameDir
Assert-GameClosed $vodka
$backupRoot = Join-Path $vodka $BackupDirName
$found = $false
foreach ($name in 'VISF+.dll', 'VISF+.dll.disabled') {
    $dll = Join-Path $vodka "mods\$name"
    if (-not (Test-Path $dll)) { continue }
    $to = Join-Path $backupRoot 'uninstalled'
    New-Item -ItemType Directory -Force -Path $to | Out-Null
    Move-Item -Force $dll (Join-Path $to 'VISF+.dll')
    $found = $true
}
if (-not $found) { throw "VISF+ is not installed in $vodka\mods." }
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $backupRoot 'installed.json')
Write-Host 'VISF+ removed. Settings and voices are still in mods\intimacy.' -ForegroundColor Green

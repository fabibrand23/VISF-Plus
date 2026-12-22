# Installs VISF+ into a VODKA folder. Everything lies in VODKA's own mods folder (VISF+ 3.4.0):
#
#   mods\VISF+.dll                    the mod (VODKA loads it itself; switch it off in the launcher's Mods page)
#   mods\intimacy\bbc_mods.dll        the name under which the other BBC plugins find it
#   mods\intimacy\packs, voices, ...  animations, voices, sounds (your own replaced files are never overwritten)
#   mods\intimacy\settings\           mods.ini, intimacy-*.ini, intimacy-clothes*.txt, character-swap.ini
#   mods\intimacy\logs\               bbc-mods.log and the other logs of the mod
#   mods\intimacy\backup\             what was replaced, and lists of what this installer put there
#
# An older installation (bbc_mods.dll and xinput1_4.dll beside vodka.exe, settings there) is moved
# in. Never touches other mods (mods\*.dll / *.asi) or any game file.
param([string]$GameDir, [switch]$Build)
. "$PSScriptRoot\common.ps1"

if ($Build -or -not (Test-Path (Join-Path $DistDir 'VISF+.dll'))) {
    & "$PSScriptRoot\build.ps1"
}
$newDll = Join-Path $DistDir 'VISF+.dll'
$newBridge = Join-Path $DistDir 'bridge\bbc_mods.dll'
if (-not (Test-Path $newDll) -or -not (Test-Path $newBridge)) { throw 'dist\VISF+.dll missing. Run Install.bat again (it builds first).' }

$vodka = Get-VodkaDir $GameDir
Write-Step "Installing into $vodka\mods"
Assert-GameClosed $vodka

$modsDir = Join-Path $vodka 'mods'
$data = Join-Path $modsDir 'intimacy'
$settings = Join-Path $data 'settings'
$logs = Join-Path $data 'logs'
$backupRoot = Join-Path $vodka $BackupDirName
$stateFile = Join-Path $backupRoot 'installed.json'
foreach ($d in $settings, $logs, $backupRoot) { New-Item -ItemType Directory -Force -Path $d | Out-Null }

# 1) Move an older installation into the mods folder.
# Moves a file; a different file that is already there is kept as a backup first.
function Move-In([string]$from, [string]$toDir) {
    if (-not (Test-Path -LiteralPath $from -PathType Leaf)) { return $false }
    $to = Join-Path $toDir (Split-Path -Leaf $from)
    if ((Test-Path -LiteralPath $to) -and (Get-Sha256 $to) -ne (Get-Sha256 $from)) {
        $keep = Join-Path $backupRoot 'replaced'
        New-Item -ItemType Directory -Force -Path $keep | Out-Null
        Move-Item -Force -LiteralPath $to -Destination (Join-Path $keep ("{0:yyyyMMdd-HHmmss}-{1}" -f (Get-Date), (Split-Path -Leaf $to)))
    }
    Move-Item -Force -LiteralPath $from -Destination $to
    return $true
}
# a) the backup folder of earlier versions
$oldBackup = Join-Path $vodka 'visf-teleport-backup'
if (Test-Path $oldBackup) {
    foreach ($item in Get-ChildItem -Force $oldBackup) {
        $to = Join-Path $backupRoot $item.Name
        if (Test-Path -LiteralPath $to) { $to = Join-Path $backupRoot "old-$($item.Name)" }
        Move-Item -LiteralPath $item.FullName -Destination $to
    }
    Remove-Item -LiteralPath $oldBackup   # (empty now; stops if not)
    Write-Ok 'Backups moved to mods\intimacy\backup'
}
# b) the DLL beside vodka.exe, and the BBC loader that started it (VODKA starts it now). Only the
#    BBC loader: another program's xinput1_4.dll stays.
$oldPlace = Join-Path $backupRoot 'beside-vodka'
$loader = Join-Path $vodka 'xinput1_4.dll'
if (Test-Path $loader) {
    $isBbc = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($loader)).Contains('bbc_loader_active')
    if ($isBbc) {
        New-Item -ItemType Directory -Force -Path $oldPlace | Out-Null
        [void](Move-In $loader $oldPlace)
        Write-Ok 'xinput1_4.dll (BBC loader) is no longer needed: moved to the backup'
    } else { Write-Warn2 'xinput1_4.dll is not the BBC loader: left where it is' }
}
$oldDll = Join-Path $vodka 'bbc_mods.dll'
if (Test-Path $oldDll) {
    New-Item -ItemType Directory -Force -Path $oldPlace | Out-Null
    [void](Move-In $oldDll $oldPlace)
    Write-Ok 'bbc_mods.dll beside vodka.exe: moved to the backup'
}
# c) settings, lists and logs
$moved = 0
foreach ($name in 'mods.ini', 'character-swap.ini', 'wardrobe-pins.ini', 'intimacy-keys.ini', 'intimacy-voices.ini',
    'intimacy-clothes.txt', 'intimacy-clothes-catalog.txt', 'intimacy-clothes-saved.txt', 'intimacy-clothes-seen.txt',
    'intimacy-lucia-look.ini', 'intimacy-lucia-own.txt') {
    $from = Join-Path $vodka $name
    if (Test-Path $from) {
        $first = Join-Path $backupRoot 'settings-before-move'
        New-Item -ItemType Directory -Force -Path $first | Out-Null
        Copy-Item -Force -LiteralPath $from -Destination $first
        if (Move-In $from $settings) { $moved++ }
    }
}
if ($moved) { Write-Ok "$moved settings file(s) moved to mods\intimacy\settings" }
foreach ($name in 'bbc-mods.log', 'bbc-loader.log', 'character-swap.log', 'undress-log.txt') {
    [void](Move-In (Join-Path $vodka "logs\$name") $logs)
}

# 1a) The DLL's place. Switched off in VODKA's launcher it is called .dll.disabled: it stays off.
$target = Join-Path $modsDir 'VISF+.dll'
$disabled = "$target.disabled"
# Up to 3.4.0 (and in the official bundle) it was called bbc_mods.dll: that file goes to the backup.
$oldName = Join-Path $modsDir 'bbc_mods.dll'
foreach ($old in $oldName, "$oldName.disabled") {
    if (-not (Test-Path $old)) { continue }
    $wasOff = $old.EndsWith('.disabled') -and -not (Test-Path $oldName)
    New-Item -ItemType Directory -Force -Path $oldPlace | Out-Null
    [void](Move-In $old $oldPlace)
    if ($wasOff -and -not (Test-Path $target) -and -not (Test-Path $disabled)) { Copy-Item $newDll $disabled }
    Write-Ok 'mods\bbc_mods.dll is now called VISF+.dll: old file moved to the backup'
}
if ((Test-Path $disabled) -and -not (Test-Path $target)) {
    $target = $disabled
    Write-Warn2 'VISF+ is switched off in the VODKA launcher (Mods page): updated, and still off.'
}
$ini = Join-Path $settings 'intimacy-keys.ini'
if (Test-Path $ini) { Copy-Item -Force $ini (Join-Path $backupRoot 'intimacy-keys.ini.bak') }

# 1b) Controller: the orgasm is LB+R3 and speed-up is LB+D-Pad Up (next to speed-down on LB+D-Pad
#     Down). An earlier build of this edition had it the other way round and wrote
#     "pad_speed_up = LB+R3" into intimacy-keys.ini: that line moves back, together with an
#     explicit old "pad_orgasm = LB+DpadUp". Lines bound to anything else are left alone.
if (Test-Path $ini) {
    $utf8 = New-Object Text.UTF8Encoding($false)
    $text = [IO.File]::ReadAllText($ini, $utf8)
    $speedOld = '(?m)^(\s*pad_speed_up\s*=\s*)LB\+R3(\s*)$'
    $orgasmOld = '(?m)^(\s*pad_orgasm\s*=\s*)LB\+DpadUp(\s*)$'
    $hasOrgasm = $text -match '(?m)^\s*pad_orgasm\s*='
    if ($text -match $speedOld -and (-not $hasOrgasm -or $text -match $orgasmOld)) {
        Copy-Item -Force $ini (Join-Path $backupRoot 'intimacy-keys.ini.before-key-swap')
        $text = [regex]::Replace($text, $speedOld, '${1}LB+DpadUp${2}')
        $text = [regex]::Replace($text, $orgasmOld, '${1}LB+R3${2}')
        [IO.File]::WriteAllText($ini, $text, $utf8)
        Write-Ok 'intimacy-keys.ini: speed up is LB+D-Pad Up again, orgasm is LB+R3'
    }
    # Sound tempo: one plain key each now (Period / Comma) instead of Alt+PageUp / Alt+PageDown.
    # Only these exact old default lines move; a key you chose yourself stays.
    $text = [IO.File]::ReadAllText($ini, $utf8)
    $fasterOld = '(?m)^(\s*sound_faster\s*=\s*)Alt\+PageUp(\s*)$'
    $slowerOld = '(?m)^(\s*sound_slower\s*=\s*)Alt\+PageDown(\s*)$'
    if ($text -match $fasterOld -or $text -match $slowerOld) {
        Copy-Item -Force $ini (Join-Path $backupRoot 'intimacy-keys.ini.before-sound-keys')
        $text = [regex]::Replace($text, $fasterOld, '${1}Period${2}')
        $text = [regex]::Replace($text, $slowerOld, '${1}Comma${2}')
        [IO.File]::WriteAllText($ini, $text, $utf8)
        Write-Ok 'intimacy-keys.ini: sound tempo on . (faster) and , (slower)'
    }
    # Fine speed steps: plain letters (U / T) instead of the keys that are Ü / Ä on a German
    # keyboard, so controller-macro tools can send them. Only these exact old default lines move.
    $text = [IO.File]::ReadAllText($ini, $utf8)
    $fineUpOld = '(?m)^(\s*speed_fine_up\s*=\s*)Semicolon(\s*)$'
    $fineDownOld = '(?m)^(\s*speed_fine_down\s*=\s*)Quote(\s*)$'
    if ($text -match $fineUpOld -or $text -match $fineDownOld) {
        Copy-Item -Force $ini (Join-Path $backupRoot 'intimacy-keys.ini.before-fine-speed-keys')
        $text = [regex]::Replace($text, $fineUpOld, '${1}U${2}')
        $text = [regex]::Replace($text, $fineDownOld, '${1}T${2}')
        [IO.File]::WriteAllText($ini, $text, $utf8)
        Write-Ok 'intimacy-keys.ini: fine speed steps on U (faster) and T (slower)'
    }
}

# 2) Swap in the new universal bundle.
Copy-Item -Force $newDll $target
Copy-Item -Force $newBridge (Join-Path $data 'bbc_mods.dll')
Write-Ok 'mods\VISF+.dll written (VISF+ with Undress / Character Swap / Wardrobe and Mod Settings)'

# 3) Animations: the pair packs (mods\intimacy\packs\<pack>\) and the extra girls' solo loops
#    (mods\intimacy\solo\<folder>\*.panim). You can edit, delete and add files there:
#    - a file that is missing and was never installed before is added;
#    - a file you deleted stays deleted (the list of what was installed is kept in
#      mods\intimacy\backup\<name>-installed.txt);
#    - a file you changed is never overwritten;
#    - files this installer put there itself are updated when the edition changes them.
function Sync-AnimationFolder([string]$src, [string]$dst, [string]$manifestName, [bool]$updateOwn) {
    $manifestFile = Join-Path $backupRoot $manifestName
    $firstRun = -not (Test-Path $manifestFile)
    $old = @{}
    if (-not $firstRun) {
        Get-Content $manifestFile -Encoding UTF8 | ForEach-Object {
            $parts = $_ -split "`t", 2
            if ($parts.Count -eq 2 -and $parts[0] -match '^[0-9a-f]{64}$') { $old[$parts[1]] = $parts[0] }
        }
    }
    $new = @{}
    $r = @{ added = 0; updated = 0; keptDeleted = 0; keptOwn = 0; removed = 0 }
    Get-ChildItem -Recurse -File $src | ForEach-Object {
        $rel = $_.FullName.Substring($src.Length + 1)
        $target = Join-Path $dst $rel
        $srcHash = Get-Sha256 $_.FullName
        if (-not (Test-Path -LiteralPath $target)) {
            if ($old.ContainsKey($rel)) {
                $r.keptDeleted++                # you deleted it: it stays deleted
                $new[$rel] = $old[$rel]
            } else {
                New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
                Copy-Item -LiteralPath $_.FullName -Destination $target
                $r.added++
                $new[$rel] = $srcHash
            }
        } else {
            $dstHash = Get-Sha256 $target
            if ($dstHash -eq $srcHash) {
                $new[$rel] = $srcHash
            } elseif ($updateOwn -and $old.ContainsKey($rel) -and $old[$rel] -eq $dstHash) {
                Copy-Item -LiteralPath $_.FullName -Destination $target -Force
                $r.updated++
                $new[$rel] = $srcHash
            } else {
                $r.keptOwn++                    # your own version: left alone
                $new[$rel] = if ($old.ContainsKey($rel)) { $old[$rel] } else { $srcHash }
            }
        }
    }
    # Files the edition no longer ships: removed if they are still exactly what was installed.
    foreach ($rel in @($old.Keys)) {
        if ($new.ContainsKey($rel)) { continue }
        $target = Join-Path $dst $rel
        if ((Test-Path -LiteralPath $target) -and (Get-Sha256 $target) -eq $old[$rel]) {
            Remove-Item -LiteralPath $target -Force
            $r.removed++
        }
    }
    $lines = @($new.Keys | Sort-Object | ForEach-Object { "$($new[$_])`t$_" })
    [IO.File]::WriteAllLines($manifestFile, [string[]]$lines, (New-Object Text.UTF8Encoding($false)))
    return $r
}

$packsSrc = Join-Path $RepoRoot 'mods\intimacy\packs'
$packsDst = Join-Path $vodka 'mods\intimacy\packs'
$p = Sync-AnimationFolder $packsSrc $packsDst 'packs-installed.txt' $true
Write-Ok "Animation packs OK ($($p.added) missing file(s) added, $($p.updated) updated, $($p.keptDeleted) deleted by you left out, $($p.keptOwn) of your own kept)"

$soloSrc = Join-Path $RepoRoot 'mods\intimacy\solo'
$soloDst = Join-Path $vodka 'mods\intimacy\solo'
if (Test-Path $soloSrc) {
    New-Item -ItemType Directory -Force -Path $soloDst | Out-Null
    # The first version of the extra girl (2026-12-15) put five loops directly into solo\; they
    # now live in solo\standing\ (without the first one). Those five files are removed.
    foreach ($oldName in '01_standing_solo_soft', '02_standing_solo_slow', '03_standing_solo_belly', '04_standing_solo_behind', '05_standing_solo_wide') {
        $oldFile = Join-Path $soloDst "$oldName.panim"
        if (Test-Path -LiteralPath $oldFile) { Remove-Item -LiteralPath $oldFile -Force }
    }
    $s = Sync-AnimationFolder $soloSrc $soloDst 'solo-installed.txt' $true
    $soloCount = @(Get-ChildItem -Recurse -File $soloDst -Filter *.panim).Count
    Write-Ok "Solo loops OK: $soloCount loop(s) ($($s.added) added, $($s.updated) updated, $($s.removed) removed, $($s.keptDeleted) deleted by you left out, $($s.keptOwn) of your own kept) in mods\intimacy\solo"
}

# 3c) The folder guide (what is in which folder): always the current one.
$readmeSrc = Join-Path $RepoRoot 'mods\intimacy\README.txt'
if (Test-Path $readmeSrc) {
    Copy-Item -Force -LiteralPath $readmeSrc -Destination (Join-Path $vodka 'mods\intimacy\README.txt')
    Write-Ok 'Folder guide written: mods\intimacy\README.txt'
}
$guideSrc = Join-Path $RepoRoot 'mods\intimacy\VISF-PLUS-GUIDE.txt'
if (Test-Path $guideSrc) {
    Copy-Item -Force -LiteralPath $guideSrc -Destination (Join-Path $vodka 'mods\intimacy\VISF-PLUS-GUIDE.txt')
    Write-Ok 'Complete guide (English) written: mods\intimacy\VISF-PLUS-GUIDE.txt'
}

# 4) Voices: one folder per girl with moans\, phrases\, orgasm\ and chatter\ (plain WAV files you
#    can listen to and replace). Adds what is missing and updates clips this installer put there
#    itself; a clip you replaced with your own file is never overwritten.
$voicesSrc = Join-Path $RepoRoot 'mods\intimacy\voices'
$voicesDst = Join-Path $vodka 'mods\intimacy\voices'
# Voice packs that are no longer part of the edition are removed (only these exact folders).
foreach ($retired in 'Sarah (EN)', 'Laura (EN)', 'Secret Girl (EN)', 'Madison (EN)', 'Mia (EN)', 'Secret Girl (DE)') {
    $old = Join-Path $voicesDst $retired
    if (Test-Path -LiteralPath $old) {
        Remove-Item -LiteralPath $old -Recurse -Force
        Write-Ok "Removed retired voice pack: $retired"
    }
}
# What earlier builds shipped (voice-superseded.txt) and what the last install put there (manifest).
$superseded = @{}
$supersededFile = Join-Path $PSScriptRoot 'voice-superseded.txt'
if (Test-Path $supersededFile) {
    Get-Content $supersededFile | Where-Object { $_ -match '^[0-9a-fA-F]{64}$' } | ForEach-Object { $superseded[$_.ToLowerInvariant()] = $true }
}
$manifestFile = Join-Path $backupRoot 'voices-installed.txt'
$manifest = @{}
if (Test-Path $manifestFile) {
    Get-Content $manifestFile -Encoding UTF8 | ForEach-Object {
        $parts = $_ -split "`t", 2
        if ($parts.Count -eq 2 -and $parts[0] -match '^[0-9a-f]{64}$') { $manifest[$parts[1]] = $parts[0] }
    }
}
$newManifest = @{}
$addedVoices = 0; $updatedVoices = 0; $keptOwn = 0
Get-ChildItem -Recurse -File $voicesSrc | ForEach-Object {
    $rel = $_.FullName.Substring($voicesSrc.Length + 1)
    $dst = Join-Path $voicesDst $rel
    $srcHash = Get-Sha256 $_.FullName
    if (-not (Test-Path -LiteralPath $dst)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
        Copy-Item -LiteralPath $_.FullName -Destination $dst
        $addedVoices++
        $newManifest[$rel] = $srcHash
    } else {
        $dstHash = Get-Sha256 $dst
        if ($dstHash -eq $srcHash) {
            $newManifest[$rel] = $srcHash
        } elseif ($superseded.ContainsKey($dstHash) -or ($manifest.ContainsKey($rel) -and $manifest[$rel] -eq $dstHash)) {
            Copy-Item -LiteralPath $_.FullName -Destination $dst -Force
            $updatedVoices++
            $newManifest[$rel] = $srcHash
        } else {
            $keptOwn++   # your own clip: left alone
        }
    }
}
# Clips the last install put there that are no longer shipped (and that you did not change).
$staleVoices = 0
foreach ($rel in @($manifest.Keys)) {
    if ($newManifest.ContainsKey($rel)) { continue }
    $dst = Join-Path $voicesDst $rel
    if ((Test-Path -LiteralPath $dst) -and -not (Test-Path -LiteralPath (Join-Path $voicesSrc $rel)) -and (Get-Sha256 $dst) -eq $manifest[$rel]) {
        Remove-Item -LiteralPath $dst -Force
        $staleVoices++
    }
}
$manifestLines = @($newManifest.Keys | Sort-Object | ForEach-Object { "$($newManifest[$_])`t$_" })
[IO.File]::WriteAllLines($manifestFile, [string[]]$manifestLines, (New-Object Text.UTF8Encoding($false)))
$girls = @(Get-ChildItem -Directory $voicesDst | Select-Object -ExpandProperty Name)
$clips = @(Get-ChildItem -Recurse -File $voicesDst -Filter *.wav).Count
Write-Ok "Voices OK: $($girls.Count) girl folder(s), $clips clip(s) ($addedVoices added, $updatedVoices updated, $staleVoices removed, $keptOwn of your own kept) in mods\intimacy\voices"

# 4b) Scene sound loops (mouth sounds, clapping): mods\intimacy\sounds\<kind>\<tempo>\NN.wav, shared
#     by every voice. Same rule as for the voices: missing files are added, files this installer
#     put there are updated, a loop you replaced with your own file is left alone.
$soundsSrc = Join-Path $RepoRoot 'mods\intimacy\sounds'
$soundsDst = Join-Path $vodka 'mods\intimacy\sounds'
$soundManifestFile = Join-Path $backupRoot 'sounds-installed.txt'
$soundManifest = @{}
if (Test-Path $soundManifestFile) {
    Get-Content $soundManifestFile -Encoding UTF8 | ForEach-Object {
        $parts = $_ -split "`t", 2
        if ($parts.Count -eq 2 -and $parts[0] -match '^[0-9a-f]{64}$') { $soundManifest[$parts[1]] = $parts[0] }
    }
}
$newSoundManifest = @{}
$addedSounds = 0; $updatedSounds = 0; $keptOwnSounds = 0; $staleSounds = 0
if (Test-Path $soundsSrc) {
    Get-ChildItem -Recurse -File $soundsSrc -Filter *.wav | ForEach-Object {
        $rel = $_.FullName.Substring($soundsSrc.Length + 1)
        $dst = Join-Path $soundsDst $rel
        $srcHash = Get-Sha256 $_.FullName
        if (-not (Test-Path -LiteralPath $dst)) {
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
            Copy-Item -LiteralPath $_.FullName -Destination $dst
            $addedSounds++
            $newSoundManifest[$rel] = $srcHash
        } else {
            $dstHash = Get-Sha256 $dst
            if ($dstHash -eq $srcHash) {
                $newSoundManifest[$rel] = $srcHash
            } elseif ($soundManifest.ContainsKey($rel) -and $soundManifest[$rel] -eq $dstHash) {
                Copy-Item -LiteralPath $_.FullName -Destination $dst -Force
                $updatedSounds++
                $newSoundManifest[$rel] = $srcHash
            } else {
                $keptOwnSounds++   # your own loop: left alone
            }
        }
    }
    foreach ($rel in @($soundManifest.Keys)) {
        if ($newSoundManifest.ContainsKey($rel)) { continue }
        $dst = Join-Path $soundsDst $rel
        if ((Test-Path -LiteralPath $dst) -and -not (Test-Path -LiteralPath (Join-Path $soundsSrc $rel)) -and (Get-Sha256 $dst) -eq $soundManifest[$rel]) {
            Remove-Item -LiteralPath $dst -Force
            $staleSounds++
        }
    }
    $soundLines = @($newSoundManifest.Keys | Sort-Object | ForEach-Object { "$($newSoundManifest[$_])`t$_" })
    [IO.File]::WriteAllLines($soundManifestFile, [string[]]$soundLines, (New-Object Text.UTF8Encoding($false)))
    $loops = @(Get-ChildItem -Recurse -File $soundsDst -Filter *.wav).Count
    Write-Ok "Sounds OK: $loops loop(s) ($addedSounds added, $updatedSounds updated, $staleSounds removed, $keptOwnSounds of your own kept) in mods\intimacy\sounds"
}

# 4c) The clothes keys (VISF+ 3.1.0), in mods\intimacy\settings: your list intimacy-clothes.txt (only if
#     there is none: it is yours to edit) and the catalog to look IDs up in (always the current one).
$clothesSrc = Join-Path $RepoRoot 'mods\intimacy\clothes'
if (Test-Path $clothesSrc) {
    $clothesList = Join-Path $settings 'intimacy-clothes.txt'
    if (-not (Test-Path -LiteralPath $clothesList)) {
        Copy-Item -LiteralPath (Join-Path $clothesSrc 'intimacy-clothes.txt') -Destination $clothesList
        Write-Ok 'Clothes list written: intimacy-clothes.txt'
    } else {
        Write-Ok 'Clothes list kept: your intimacy-clothes.txt'
    }
    Copy-Item -Force -LiteralPath (Join-Path $clothesSrc 'intimacy-clothes-catalog.txt') -Destination (Join-Path $settings 'intimacy-clothes-catalog.txt')
    Write-Ok 'Clothes catalog written: intimacy-clothes-catalog.txt (names and IDs)'
}

# 5) Remember what we installed (Update/Uninstall use it).
$info = [ordered]@{
    edition   = Get-EditionVersion
    sha256    = Get-Sha256 $target
    installed = (Get-Date).ToString('s')
    repo      = $RepoRoot
}
$info | ConvertTo-Json | Set-Content -Path $stateFile -Encoding UTF8

Write-Host "`nVISF+ $($info.edition) installed." -ForegroundColor Green
Write-Host @'
  Free-roam, partner booked & waiting:  LB + D-Pad Down  (Alt+T)   -> teleport to her
                                        LB + D-Pad Right (Alt+C)   -> bring her to you ($150)
  In a woman's chat (Fappages, Pester): third reply "... with extra girls" -> she brings 1-3 girls ($350 in all)
  In Vicki's Fappages chat: fourth reply "Clear the club for us ($5000)" -> her club is emptied for the two of you
  Fappages: your 16 women plus Viper (story character), Lucia last and free. After a booking reply the phone puts itself away.
  As Lucia (VISF 0.1.11+):              T or LB + D-Pad Left       -> twerk on / off; at a pole: [Y/E] dance, [X/G] strip, [B] stop
                                        pole camera: right stick / mouse to turn, LT RT / wheel to zoom (VISF 0.1.17)
  In a scene (VISF 0.1.17):             RB + R3                    -> RB + sticks move: whole scene / one actor / the other
  As Jason (VISF 0.1.12+):              [Y/E] at a woman           -> flirt; Mod Settings -> VISF+: Dismiss All Followers
  As Jason at a stripper pole:          [Y/E] "Pole Dance: <name>" -> your date dances on it (again: stop)
  Extra girls:                          a free pole near the scene -> one of them dances on it (dressed) instead of the solo part
                                        keyboard 7 then takes turns: the scene's woman, the pole dancer, the scene's woman, ...
  Free roam, after any scene:           LB + D-Pad Up    (F8)      -> scene with the nearest NPC (within 25 m)
  In a scene:                           LB + R3          (Alt+O)   -> she comes (after 15 s in a position)
                                        LB + L3 held 0.7 s (Alt+L) -> long orgasm
                                        LB + D-Pad Up    (+)       -> speed up   (LB + D-Pad Down: slower)
                                        LB + A           (Alt+V)   -> her next voice
                                        LB + D-Pad Right (Alt+G)   -> next girl: only the woman you are with changes
                                        LB + D-Pad Left (2)        -> only the girls around the scene change
                                        RB + Y / A / X / B (5 6 Y Z) -> her next top / bottom / shoes / tattoos, by chance (intimacy-clothes.txt)
                                        RB + LT          (Delete)  -> delete that piece from intimacy-clothes.txt (press twice)
                                        keyboard 3 / 4             -> the woman becomes Lucia (story look) / Vicki (her voice)
                                        LB + View        (Alt+P)   -> dirty talk on/off
                                        keyboard Alt+S             -> mouth / clapping sound off, on
                                        keyboard . / ,             -> sound tempo faster / slower
                                        keyboard U / T             -> speed in fine steps of 0.1
                                        keyboard B                 -> 420 on: Jason smokes all the time, also next scenes (again: off)
                                        keyboard 1                 -> one more extra girl comes over (up to 5)
                                        keyboard 7                 -> her clothes back on (again: off); only the woman you are with
                                        keyboard 8                 -> flashlight from the camera: off / 30 / 60 / 100 %
                                        keyboard 9                 -> flashlight colour: neutral / warm / very warm / cool
                                        LB + right stick           -> Free Orbit camera: pan the view
                                        LB + left stick up / down  -> Free Orbit camera: wider / narrower field of view
  Mod Settings -> VISF+:  420: Screen Effects / Screen Colours / Wear-off Time (30-60 s)
                          Her Auto Orgasm (off, ~1/2/5/8 min), HUD Auto-Hide (off, 2/4/10 s; default 4 s)
  Everything is shown in the small VISF+ HUD at the bottom left.
  Voices:   mods\intimacy\voices\<Girl>\moans | phrases | orgasm  (WAV, replaceable)
  Sounds:   mods\intimacy\sounds\oral | clap\veryslow | slow | normal | fast (WAV loops, replaceable)
  Solo:     mods\intimacy\solo\standing | lying\*.panim  (the extra girls' loops; add or delete files freely)
  420:      mods\intimacy\sounds\420\exhales\*.wav  (the drag sounds; add or delete files freely)
  Folders:  mods\intimacy\README.txt  (what is in which folder)
  Guide:    mods\intimacy\VISF-PLUS-GUIDE.txt  (everything about the mod, in English)
  Settings: Pause Menu > Mod Settings > VISF+   (version: HUD title bar, "VISF+ v1.0.0")
'@

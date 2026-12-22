# VISF+ - voice pack generator (ElevenLabs eleven_v3).
#
# Generates every partner voice clip from lines.json, checks each one, and writes plain WAV files:
#
#   mods\intimacy\voices\<Girl>\moans\foreplay|oral|slow|normal|fast\NN.wav  (sex moans by speed)
#   mods\intimacy\voices\<Girl>\phrases\tease|sex|after\NN.wav               (after = when the scene ends)
#   mods\intimacy\voices\<Girl>\orgasm\NN.wav
#   mods\intimacy\voices\<Girl>\greeting\NN.wav                              (once, when she reaches you)
#   mods\intimacy\voices\<Girl>\chatter\general|car|pullover\NN.wav   (while she follows Jason)
#
# (22050 Hz mono G.711 mu-law WAV, trimmed + loudness-normalized; playable in any audio player.)
# The mod reads this folder at runtime, so clips can be replaced by hand: any 16-bit PCM or mu-law
# WAV works, and every sub-folder of voices\ is a voice. Folders starting with "Secret Girl" are
# only offered with the "Secret Girl Voice" mod setting.
#
# Existing clips are kept (no API call). Key: environment variable ELEVENLABS_API_KEY (Process or
# User); never written anywhere. Checks per clip: duration window per category, level, and
# ElevenLabs speech-to-text (no stage direction read out loud; phrases must be intelligible), up to
# 3 attempts. If the ElevenLabs quota runs out, generation stops cleanly.
param(
    [string[]]$Only,    # optional: only generate these voice keys
    [switch]$Regenerate # ignore existing clips and generate everything again
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http

$ToolDir = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $ToolDir)
$VoiceRoot = Join-Path $RepoRoot 'mods\intimacy\voices'
$LegacyRoot = Join-Path $RepoRoot 'mods\intimacy\assets\voices'
$ReportFile = Join-Path $RepoRoot 'dist\voice-report.txt'
$Rate = 22050

$Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'Process')
if (-not $Key) { $Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'User') }

$Lines = [IO.File]::ReadAllText((Join-Path $ToolDir 'lines.json'), [Text.Encoding]::UTF8) | ConvertFrom-Json

# Voice sets. 'folder' = folder name = name shown in the mod. 'lines' = set in lines.json, 'stt' =
# language for the speech-to-text check. 'share' = also copy clips of another set of the same
# voice, for the categories in 'shareCats'. 'prefix' = file name prefix of this set's own clips
# (so they sit next to copied ones). 'hear' = regex every clip's transcript must match (the name
# in the personal set).
# Optional: 'never' = regex no transcript may match (a name in a set without names), 'orgasm' =
# this voice's own duration window (s) for orgasm clips.
$Voices = @(
    # The English voice: a generic young American woman (ElevenLabs stock voice "Jessica").
    @{ key = 'jessica'; folder = 'Jessica (EN)'; id = 'cgSgspJ2msm6clMCkdW9'; lines = 'en'; stt = 'en'; share = $null; prefix = ''; hear = $null },
    # Roxy: English, a stripper booked for the night; a synthetic voice designed with
    # design-voice.ps1 ("VISF Roxy": slow, low, husky, sultry American dancer in her twenties).
    @{ key = 'roxy'; folder = 'Roxy (EN)'; id = 'nl6HW1W1tKxDl2j7UCV2'; lines = 'en_strip'; stt = 'en'; share = $null; prefix = ''; hear = $null }
)

# Category -> sub-folder, duration window (s), STT must recognise the words, minimum count, is a moan.
$Cats = [ordered]@{
    foreplay   = @{ dir = 'moans\foreplay'; min = 1.2; max = 10.0; words = $false; need = 5; moan = $true }
    oral       = @{ dir = 'moans\oral'; min = 1.2; max = 10.0; words = $false; need = 5; moan = $true }
    slow       = @{ dir = 'moans\slow'; min = 1.2; max = 10.0; words = $false; need = 5; moan = $true }
    # Sex positions at normal speed (0.8x .. 1.4x); slow below, fast above.
    normal     = @{ dir = 'moans\normal'; min = 1.2; max = 10.0; words = $false; need = 5; moan = $true }
    fast       = @{ dir = 'moans\fast'; min = 1.0; max = 10.0; words = $false; need = 5; moan = $true }
    talk_tease = @{ dir = 'phrases\tease'; min = 1.0; max = 12.0; words = $true; need = 3; moan = $false }
    talk_sex   = @{ dir = 'phrases\sex'; min = 1.0; max = 12.0; words = $true; need = 5; moan = $false }
    orgasm     = @{ dir = 'orgasm'; min = 8.0; max = 30.0; words = $false; need = 4; moan = $false }
    # "Long Orgasm" (LB + left stick held): build-up, climax and afterglow in one long clip. Only
    # the sets that have lines for it get the folder (need = 0: no set is incomplete without it).
    long_orgasm = @{ dir = 'longOrgasm'; min = 12.0; max = 60.0; words = $false; need = 0; moan = $false }
    # Said once when a booked woman gets within about 10 m, and when a scene ends.
    greeting   = @{ dir = 'greeting'; min = 0.6; max = 8.0; words = $true; need = 5; moan = $false }
    after      = @{ dir = 'phrases\after'; min = 0.8; max = 10.0; words = $true; need = 5; moan = $false }
    # Things she says while she follows Jason around (on foot / in a car / "pull over").
    chat_general  = @{ dir = 'chatter\general'; min = 1.0; max = 12.0; words = $true; need = 5; moan = $false }
    chat_car      = @{ dir = 'chatter\car'; min = 1.0; max = 12.0; words = $true; need = 5; moan = $false }
    chat_pullover = @{ dir = 'chatter\pullover'; min = 1.0; max = 12.0; words = $true; need = 5; moan = $false }
}

# Words that only appear inside [tags]: if speech-to-text hears them, a tag was read out loud.
$TagWords = 'moan|moans|moaning|whisper|whispers|giggle|giggles|panting|gasping|gasps|breathing|breathy|sigh|sighs|kissing|muffled|humming|hums|seductive|softly|breathless|intense|cries|crying|screams|trembling|shaky|exhales|inhales|catches|whimpering|confident|confidently|commanding|demanding|smirking|sultry|assured|chuckle|satisfied|teasing|contentedly|pleasure|louder|loudly|building|high-pitched|playful|seductively|breathless|happy|sugar coated'

function Invoke-Tts([string]$voiceId, [string]$text) {
    $body = @{ text = $text; model_id = 'eleven_v3'; voice_settings = @{ stability = 0.0; similarity_boost = 0.75 } } | ConvertTo-Json -Depth 4
    $c = New-Object Net.Http.HttpClient
    $c.Timeout = [TimeSpan]::FromSeconds(120)
    $c.DefaultRequestHeaders.Add('xi-api-key', $Key)
    $content = New-Object Net.Http.ByteArrayContent(, [Text.Encoding]::UTF8.GetBytes($body))
    $content.Headers.ContentType = [Net.Http.Headers.MediaTypeHeaderValue]::Parse('application/json; charset=utf-8')
    $r = $c.PostAsync("https://api.elevenlabs.io/v1/text-to-speech/$voiceId`?output_format=pcm_$Rate", $content).Result
    $bytes = $r.Content.ReadAsByteArrayAsync().Result
    if (-not $r.IsSuccessStatusCode) {
        $msg = [Text.Encoding]::UTF8.GetString($bytes)
        if ($msg -match 'quota|credits|insufficient') { throw "QUOTA: ElevenLabs quota exhausted: $msg" }
        throw "TTS HTTP $([int]$r.StatusCode): $msg"
    }
    return , $bytes
}

# 16-bit PCM WAV image (for speech-to-text).
function Get-PcmWav([byte[]]$pcm) {
    $ms = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter($ms)
    $w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $pcm.Length)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1); $w.Write([int]$Rate); $w.Write([int]($Rate * 2)); $w.Write([int16]2); $w.Write([int16]16)
    $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$pcm.Length); $w.Write($pcm); $w.Flush()
    return , $ms.ToArray()
}

# G.711 mu-law WAV image (format tag 7, mono, 8 bit) - the file format of the voice folder.
function Get-UlawWav([byte[]]$ulaw) {
    $n = $ulaw.Length
    $pad = $n % 2
    $ms = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter($ms)
    $w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](4 + 26 + 12 + 8 + $n + $pad)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $w.Write([int]18); $w.Write([int16]7); $w.Write([int16]1); $w.Write([int]$Rate); $w.Write([int]$Rate); $w.Write([int16]1); $w.Write([int16]8); $w.Write([int16]0)
    $w.Write([Text.Encoding]::ASCII.GetBytes('fact')); $w.Write([int]4); $w.Write([int]$n)
    $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$n); $w.Write($ulaw)
    if ($pad) { $w.Write([byte]0) }
    $w.Flush()
    return , $ms.ToArray()
}

function Invoke-Stt([byte[]]$wav, [string]$lang) {
    $c = New-Object Net.Http.HttpClient
    $c.Timeout = [TimeSpan]::FromSeconds(120)
    $c.DefaultRequestHeaders.Add('xi-api-key', $Key)
    $form = New-Object Net.Http.MultipartFormDataContent
    $form.Add((New-Object Net.Http.StringContent('scribe_v1')), 'model_id')
    $form.Add((New-Object Net.Http.StringContent('false')), 'tag_audio_events')
    $form.Add((New-Object Net.Http.StringContent($lang)), 'language_code')
    $fc = New-Object Net.Http.ByteArrayContent(, $wav)
    $fc.Headers.ContentType = [Net.Http.Headers.MediaTypeHeaderValue]::Parse('audio/wav')
    $form.Add($fc, 'file', 'clip.wav')
    $r = $c.PostAsync('https://api.elevenlabs.io/v1/speech-to-text', $form).Result
    $txt = $r.Content.ReadAsStringAsync().Result
    if (-not $r.IsSuccessStatusCode) {
        if ($txt -match 'quota|credits|insufficient') { throw "QUOTA: ElevenLabs quota exhausted: $txt" }
        throw "STT HTTP $([int]$r.StatusCode): $txt"
    }
    return ($txt | ConvertFrom-Json).text
}

# Trims leading/trailing near-silence (keeps 60 ms pad), normalizes to a common loudness
# (RMS target, peak ceiling -1.5 dBFS), adds 15 ms fades. Returns @{ pcm; secs; rms; peak }.
function Format-Clip([byte[]]$raw) {
    $n = [int]($raw.Length / 2)
    $s = New-Object 'int[]' $n
    for ($i = 0; $i -lt $n; $i++) { $s[$i] = [BitConverter]::ToInt16($raw, $i * 2) }
    $thr = 350; $win = [int]($Rate * 0.02)
    $first = 0; while ($first -lt $n -and [Math]::Abs($s[$first]) -lt $thr) { $first++ }
    $last = $n - 1; while ($last -gt $first -and [Math]::Abs($s[$last]) -lt $thr) { $last-- }
    $pad = [int]($Rate * 0.06)
    $a = [Math]::Max(0, $first - $pad); $b = [Math]::Min($n - 1, $last + $pad)
    $len = $b - $a + 1
    if ($len -lt $win) { return @{ pcm = $null; secs = 0; rms = 0; peak = 0 } }
    $sum = 0.0; $peak = 1
    for ($i = $a; $i -le $b; $i++) { $v = $s[$i]; $sum += [double]$v * $v; $av = [Math]::Abs($v); if ($av -gt $peak) { $peak = $av } }
    $rms = [Math]::Sqrt($sum / $len)
    $gain = [Math]::Min(4200.0 / [Math]::Max(1.0, $rms), 27500.0 / $peak)
    $fade = [int]($Rate * 0.015)
    $out = New-Object 'byte[]' ($len * 2)
    $sum2 = 0.0; $peak2 = 0
    for ($j = 0; $j -lt $len; $j++) {
        $g = $gain
        if ($j -lt $fade) { $g *= $j / $fade }
        if ($j -gt $len - 1 - $fade) { $g *= ($len - 1 - $j) / $fade }
        $v = [int][Math]::Round($s[$a + $j] * $g)
        if ($v -gt 32767) { $v = 32767 } elseif ($v -lt -32768) { $v = -32768 }
        $sum2 += [double]$v * $v; $av = [Math]::Abs($v); if ($av -gt $peak2) { $peak2 = $av }
        $bb = [BitConverter]::GetBytes([int16]$v); $out[2 * $j] = $bb[0]; $out[2 * $j + 1] = $bb[1]
    }
    return @{ pcm = $out; secs = $len / $Rate; rms = [Math]::Sqrt($sum2 / $len); peak = $peak2 }
}

# G.711 mu-law encoder (the mod's voice_pack::ulaw_decode is its inverse; tested there).
function ConvertTo-Ulaw([byte[]]$pcm) {
    $n = [int]($pcm.Length / 2)
    $out = New-Object 'byte[]' $n
    for ($i = 0; $i -lt $n; $i++) {
        $x = [int][BitConverter]::ToInt16($pcm, $i * 2)
        $sign = 0
        if ($x -lt 0) { $sign = 0x80; $x = -$x }
        if ($x -gt 32635) { $x = 32635 }
        $x += 0x84
        $exp = 7; $mask = 0x4000
        while ((($x -band $mask) -eq 0) -and $exp -gt 0) { $exp--; $mask = $mask -shr 1 }
        $mant = ($x -shr ($exp + 3)) -band 0x0F
        $out[$i] = [byte]((-bnot ($sign -bor ($exp -shl 4) -bor $mant)) -band 0xFF)
    }
    return , $out
}

function Get-Words([string]$t) {
    ($t.ToLowerInvariant() -replace "[^\p{L}' ]", ' ' -split '\s+') |
        Where-Object { $_.Length -gt 1 -and $_ -notmatch '^(m+h?|ah+|oh+|hm+|uh+|ooh+|mmhmm)$' }
}

function Test-Clip($cat, [string]$line, $clip, [string]$stt, $v) {
    $c = $Cats[$cat]
    $hear = $v.hear
    $min = $c.min; $max = $c.max
    if ($cat -eq 'orgasm' -and $v.orgasm) { $min = $v.orgasm[0]; $max = $v.orgasm[1] }
    if (-not $clip.pcm) { return 'empty after trim' }
    if ($clip.secs -lt $min) { return ('too short ({0:N1}s < {1}s)' -f $clip.secs, $min) }
    if ($clip.secs -gt $max) { return ('too long ({0:N1}s > {1}s)' -f $clip.secs, $max) }
    if ($clip.rms -lt 1500) { return ('too quiet (rms {0:N0})' -f $clip.rms) }
    if ($stt -match "(?i)\b($TagWords)\b") { return "stage direction read aloud: '$stt'" }
    if ($hear -and $stt -notmatch $hear) { return "name not audible: '$stt'" }
    if ($v.never -and $stt -match $v.never) { return "a name is audible: '$stt'" }
    if ($c.words) {
        $want = @(Get-Words ($line -replace '\[[^\]]*\]', ' '))
        $heard = @(Get-Words $stt)
        $hit = @($want | Where-Object { $heard -contains $_ }).Count
        if ($want.Count -gt 0 -and $hit / $want.Count -lt 0.6) { return "phrase not intelligible ($hit/$($want.Count) words): '$stt'" }
    }
    return $null
}

function Get-ClipPath($v, [string]$cat, [int]$i) {
    Join-Path (Join-Path (Join-Path $VoiceRoot $v.folder) $Cats[$cat].dir) ('{0}{1:D2}.wav' -f $v.prefix, $i)
}

$report = New-Object Collections.Generic.List[string]
$made = 0; $kept = 0; $failed = 0; $migrated = 0; $quotaStop = $null

# 1) One-time migration of the embedded-pack layout of earlier builds
#    (assets\voices\<key>\<cat>_NN.ulaw -> voices\<Girl>\<sub>\NN.wav). No API call.
if (Test-Path $LegacyRoot) {
    foreach ($v in $Voices) {
        foreach ($cat in $Cats.Keys) {
            Get-ChildItem (Join-Path $LegacyRoot $v.key) -Filter "$($cat)_*.ulaw" -ErrorAction SilentlyContinue | ForEach-Object {
                if ($_.BaseName -match "^$([regex]::Escape($cat))_(\d{2})$") {
                    $dst = Get-ClipPath $v $cat ([int]$Matches[1])
                    if (-not (Test-Path $dst)) {
                        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
                        [IO.File]::WriteAllBytes($dst, (Get-UlawWav ([IO.File]::ReadAllBytes($_.FullName))))
                        $migrated++
                    }
                }
            }
        }
    }
    Remove-Item -Recurse -Force $LegacyRoot
    $assets = Split-Path -Parent $LegacyRoot
    if ((Test-Path $assets) -and -not (Get-ChildItem $assets -Force)) { Remove-Item -Force $assets }
    Write-Host "migrated $migrated clip(s) into $VoiceRoot"
}

# 2) Generate missing clips.
try {
    foreach ($v in $Voices) {
        if ($Only -and ($Only -notcontains $v.key)) { continue }
        $langLines = $Lines.($v.lines)
        foreach ($cat in $Cats.Keys) {
            $list = @($langLines.$cat | Where-Object { $_ })
            if (-not $list.Count -and $Cats[$cat].moan -and -not $v.share -and -not $v.noFallback) { $list = @($Lines.en.$cat | Where-Object { $_ }) }
            for ($i = 1; $i -le $list.Count; $i++) {
                $line = $list[$i - 1]
                $path = Get-ClipPath $v $cat $i
                $name = "$($Cats[$cat].dir)\$('{0}{1:D2}' -f $v.prefix, $i)"
                if ((Test-Path $path) -and -not $Regenerate) { $kept++; continue }
                if (-not $Key) { throw 'Set ELEVENLABS_API_KEY to generate missing clips.' }
                $ok = $false; $why = ''
                for ($attempt = 1; $attempt -le 3 -and -not $ok; $attempt++) {
                    $clip = Format-Clip (Invoke-Tts $v.id $line)
                    $stt = if ($clip.pcm) { Invoke-Stt (Get-PcmWav $clip.pcm) $v.stt } else { '' }
                    $why = Test-Clip $cat $line $clip $stt $v
                    if (-not $why) {
                        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $path) | Out-Null
                        [IO.File]::WriteAllBytes($path, (Get-UlawWav (ConvertTo-Ulaw $clip.pcm)))
                        $ok = $true; $made++
                        $msg = '{0,-17} {1,-22} OK   {2,5:N1}s rms={3,5:N0} try={4}  stt="{5}"' -f $v.folder, $name, $clip.secs, $clip.rms, $attempt, $stt
                        Write-Host $msg; $report.Add($msg)
                    } else {
                        Write-Host ('{0,-17} {1,-18} retry {2}: {3}' -f $v.folder, $name, $attempt, $why) -ForegroundColor Yellow
                    }
                }
                if (-not $ok) {
                    $failed++
                    $msg = '{0,-17} {1,-18} FAILED: {2}' -f $v.folder, $name, $why
                    Write-Host $msg -ForegroundColor Red; $report.Add($msg)
                }
            }
        }
    }
} catch {
    if ($_.Exception.Message -notlike 'QUOTA:*') { throw }
    $quotaStop = $_.Exception.Message
    Write-Host "`nSTOPPED: $quotaStop" -ForegroundColor Red
    $report.Add("STOPPED: $quotaStop")
}

# 3) Shared clips: copy missing clips of the shared categories from the source set of the same voice.
foreach ($v in $Voices) {
    if (-not $v.share) { continue }
    $src = $Voices | Where-Object { $_.key -eq $v.share } | Select-Object -First 1
    foreach ($cat in $Cats.Keys) {
        if ($v.shareCats -notcontains $cat) { continue }
        $from = Join-Path (Join-Path $VoiceRoot $src.folder) $Cats[$cat].dir
        $to = Join-Path (Join-Path $VoiceRoot $v.folder) $Cats[$cat].dir
        if (-not (Test-Path $from)) { continue }
        New-Item -ItemType Directory -Force -Path $to | Out-Null
        Get-ChildItem $from -Filter *.wav | ForEach-Object {
            $dst = Join-Path $to $_.Name
            if (-not (Test-Path $dst)) { Copy-Item $_.FullName $dst }
        }
    }
}

# 3b) Merged packs: every clip of the source sets as "<tag>_<name>", without the clips that say a
#     name ("flo_*") and without content the pack already has.
foreach ($v in $Voices) {
    if (-not $v.merge) { continue }
    $merged = 0
    foreach ($cat in $Cats.Keys) {
        $to = Join-Path (Join-Path $VoiceRoot $v.folder) $Cats[$cat].dir
        New-Item -ItemType Directory -Force -Path $to | Out-Null
        $have = @{}
        Get-ChildItem $to -Filter *.wav | ForEach-Object { $have[(Get-FileHash -LiteralPath $_.FullName).Hash] = $true }
        foreach ($m in $v.merge) {
            $src = $Voices | Where-Object { $_.key -eq $m.key } | Select-Object -First 1
            $from = Join-Path (Join-Path $VoiceRoot $src.folder) $Cats[$cat].dir
            if (-not (Test-Path $from)) { continue }
            Get-ChildItem $from -Filter *.wav | Where-Object { $m.names -or $_.Name -notlike 'flo_*' } | Sort-Object Name | ForEach-Object {
                $h = (Get-FileHash -LiteralPath $_.FullName).Hash
                if ($have.ContainsKey($h)) { return }
                $dst = Join-Path $to $(if ($m.tag) { '{0}_{1}' -f $m.tag, $_.Name } else { $_.Name })
                if (-not (Test-Path -LiteralPath $dst)) { Copy-Item -LiteralPath $_.FullName -Destination $dst; $merged++ }
                $have[$h] = $true
            }
        }
    }
    Write-Host "$($v.folder): $merged clip(s) merged in"
}

# 4) Summary: clip counts per voice and category; a voice below a minimum is reported.
$incomplete = 0
foreach ($v in $Voices) {
    $counts = @(); $missing = @()
    foreach ($cat in $Cats.Keys) {
        $n = @(Get-ChildItem (Join-Path (Join-Path $VoiceRoot $v.folder) $Cats[$cat].dir) -Filter *.wav -ErrorAction SilentlyContinue).Count
        $counts += "$cat=$n"
        if ($n -lt $Cats[$cat].need) { $missing += "$cat $n/$($Cats[$cat].need)" }
    }
    $msg = '{0,-17} {1}' -f $v.folder, ($counts -join ' ')
    if ($missing.Count) { $msg += "   INCOMPLETE: $($missing -join ', ')"; $incomplete++ }
    Write-Host $msg -ForegroundColor $(if ($missing.Count) { 'Yellow' } else { 'Gray' })
    $report.Add($msg)
}
$total = @(Get-ChildItem $VoiceRoot -Recurse -Filter *.wav -ErrorAction SilentlyContinue).Count
$summary = "voice folder: $total clip(s) | new: $made, kept: $kept, migrated: $migrated, failed: $failed, incomplete voices: $incomplete"
Write-Host "`n$summary" -ForegroundColor Cyan
$report.Add($summary)
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ReportFile) | Out-Null
$report | Set-Content -Path $ReportFile -Encoding UTF8
if ($quotaStop) { exit 4 }
if ($failed -gt 0 -or $incomplete -gt 0) { exit 3 }

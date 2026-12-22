# VISF+ - the drag sounds of the "420" feature (ElevenLabs sound effects).
#
# Writes
#
#   mods\intimacy\sounds\420\exhales\NN.wav     someone takes a drag and slowly breathes out
#
# (22050 Hz mono 16-bit PCM WAV. The mod plays one of them, once, with every drag on the joint.
# Files can be replaced, added and deleted by hand: any 16-bit PCM or mu-law WAV.)
#
# How a clip is made:
#   1. A few seconds are generated per description (two takes each).
#   2. Each take is checked as far as a script can: ElevenLabs speech-to-text names the audio
#      events it hears; a take is used only if it hears breathing (inhale / exhale / sigh /
#      blowing / smoking) and no spoken word, and if it is neither nearly silent nor all noise.
#   3. Silence at both ends is cut off (60 ms kept), the level is set (peak about -6 dBFS),
#      20 ms fades.
#   4. The best takes (most of the clip is breath, not silence) become 01.wav .. NN.wav.
#
# The takes and verdicts are kept in tools\voice-gen\sfx-source\smoke_*.pcm / smoke-report.txt.
# Existing clips are kept unless -Regenerate is given.
# Key: environment variable ELEVENLABS_API_KEY (Process or User).
param(
    [int]$Count = 5,
    [int]$TakesPerPrompt = 2,
    [switch]$Regenerate
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$ToolDir = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $ToolDir)
$OutDir = Join-Path $RepoRoot 'mods\intimacy\sounds\420\exhales'
$CacheDir = Join-Path $ToolDir 'sfx-source'
$Rate = 22050

$Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'Process')
if (-not $Key) { $Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'User') }

$Prompts = @(
    'A man takes a long slow drag on a cigarette, the paper crackles softly, a short pause, then he slowly exhales the smoke through his mouth. Close microphone, dry room, no voice, no music.',
    'Close-up of someone inhaling deeply from a joint, holding the breath for a moment, then a long relaxed exhale of smoke. Dry, intimate, no talking, no music.',
    'A smoker pulls on a cigarette with a soft sizzle, then breathes the smoke out slowly in one long steady exhale. Close-up, quiet room, no voice, no music.',
    'Someone takes a drag from a cigarette and lets the smoke out in a slow, long, breathy exhale. Close microphone, dry, no words, no music.',
    'A deep inhale through a lit joint with a faint crackle, a pause, then a slow soft exhale through pursed lips. Close-up, dry, no voice, no music.'
)
$Hear = 'breath|inhal|exhal|sigh|blow|smok|puff|hiss|whoosh|wind|air'
$Seconds = 5.0

function Invoke-Sfx([string]$text, [double]$secs) {
    $body = @{ text = $text; duration_seconds = $secs; loop = $false; prompt_influence = 0.7; model_id = 'eleven_text_to_sound_v2' } | ConvertTo-Json
    $c = New-Object Net.Http.HttpClient
    $c.Timeout = [TimeSpan]::FromSeconds(180)
    $c.DefaultRequestHeaders.Add('xi-api-key', $Key)
    $content = New-Object Net.Http.ByteArrayContent(, [Text.Encoding]::UTF8.GetBytes($body))
    $content.Headers.ContentType = [Net.Http.Headers.MediaTypeHeaderValue]::Parse('application/json')
    $r = $c.PostAsync("https://api.elevenlabs.io/v1/sound-generation?output_format=pcm_$Rate", $content).Result
    $bytes = $r.Content.ReadAsByteArrayAsync().Result
    if (-not $r.IsSuccessStatusCode) { throw "SFX HTTP $([int]$r.StatusCode): $([Text.Encoding]::UTF8.GetString($bytes))" }
    return , $bytes
}

function Get-PcmWav([byte[]]$pcm) {
    $ms = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter($ms)
    $w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $pcm.Length)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1); $w.Write([int]$Rate); $w.Write([int]($Rate * 2)); $w.Write([int16]2); $w.Write([int16]16)
    $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$pcm.Length); $w.Write($pcm); $w.Flush()
    return , $ms.ToArray()
}

# What the recogniser hears in a take, e.g. "(exhales)".
function Get-Heard([byte[]]$pcm) {
    $c = New-Object Net.Http.HttpClient
    $c.Timeout = [TimeSpan]::FromSeconds(120)
    $c.DefaultRequestHeaders.Add('xi-api-key', $Key)
    $form = New-Object Net.Http.MultipartFormDataContent
    $form.Add((New-Object Net.Http.StringContent('scribe_v1')), 'model_id')
    $form.Add((New-Object Net.Http.StringContent('true')), 'tag_audio_events')
    $form.Add((New-Object Net.Http.StringContent('en')), 'language_code')
    $fc = New-Object Net.Http.ByteArrayContent(, (Get-PcmWav $pcm))
    $fc.Headers.ContentType = [Net.Http.Headers.MediaTypeHeaderValue]::Parse('audio/wav')
    $form.Add($fc, 'file', 'clip.wav')
    $r = $c.PostAsync('https://api.elevenlabs.io/v1/speech-to-text', $form).Result
    $txt = $r.Content.ReadAsStringAsync().Result
    if (-not $r.IsSuccessStatusCode) { throw "STT HTTP $([int]$r.StatusCode): $txt" }
    return (($txt | ConvertFrom-Json).text -replace '\s+', ' ').Trim()
}

# The sound-effect API answers in stereo (left and right sample by turns) whatever is asked
# for: a take of 5 s at 22050 Hz is 441000 bytes. Mixed down to mono here. (Read as mono it
# would play at half speed, an octave too low.)
function ConvertTo-Mono([byte[]]$stereo) {
    $frames = [int]($stereo.Length / 4)
    $out = New-Object 'byte[]' ($frames * 2)
    for ($i = 0; $i -lt $frames; $i++) {
        $v = [int](([int][BitConverter]::ToInt16($stereo, $i * 4) + [int][BitConverter]::ToInt16($stereo, $i * 4 + 2)) / 2)
        $b = [BitConverter]::GetBytes([int16]$v); $out[$i * 2] = $b[0]; $out[$i * 2 + 1] = $b[1]
    }
    return , $out
}

# Trims near-silence at both ends (60 ms kept), sets the peak to about -6 dBFS, 20 ms fades.
# Returns @{ pcm; secs; rms; active } ('active' = share of 50 ms windows that are not silent).
function Format-Take([byte[]]$pcm) {
    $n = [int]($pcm.Length / 2)
    $s = New-Object 'int[]' $n
    $peak = 1
    for ($i = 0; $i -lt $n; $i++) { $v = [int][BitConverter]::ToInt16($pcm, $i * 2); $s[$i] = $v; $a = [Math]::Abs($v); if ($a -gt $peak) { $peak = $a } }
    $thr = [Math]::Max(120, [int]($peak * 0.03))
    $a0 = 0; while ($a0 -lt $n -and [Math]::Abs($s[$a0]) -lt $thr) { $a0++ }
    $b0 = $n - 1; while ($b0 -gt $a0 -and [Math]::Abs($s[$b0]) -lt $thr) { $b0-- }
    $pad = [int]($Rate * 0.06)
    $a0 = [Math]::Max(0, $a0 - $pad); $b0 = [Math]::Min($n - 1, $b0 + $pad)
    $len = $b0 - $a0 + 1
    if ($len -lt $Rate) { return @{ pcm = $null; secs = 0; rms = 0; active = 0 } }
    $gain = 16000.0 / $peak
    $fade = [int]($Rate * 0.02)
    $out = New-Object 'byte[]' ($len * 2)
    $sum = 0.0
    $win = [int]($Rate * 0.05); $act = 0; $wins = 0; $wsum = 0.0; $wn = 0
    for ($j = 0; $j -lt $len; $j++) {
        $g = $gain
        if ($j -lt $fade) { $g *= $j / $fade }
        if ($j -gt $len - 1 - $fade) { $g *= ($len - 1 - $j) / $fade }
        $v = [int][Math]::Round($s[$a0 + $j] * $g)
        if ($v -gt 32767) { $v = 32767 } elseif ($v -lt -32768) { $v = -32768 }
        $bytes = [BitConverter]::GetBytes([int16]$v); $out[$j * 2] = $bytes[0]; $out[$j * 2 + 1] = $bytes[1]
        $sum += [double]$v * $v
        $wsum += [double]$v * $v; $wn++
        if ($wn -eq $win) { $wins++; if ([Math]::Sqrt($wsum / $wn) -gt 350) { $act++ }; $wsum = 0.0; $wn = 0 }
    }
    return @{ pcm = $out; secs = $len / $Rate; rms = [Math]::Sqrt($sum / $len); active = if ($wins) { $act / $wins } else { 0 } }
}

New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$existing = @(Get-ChildItem $OutDir -Filter *.wav -ErrorAction SilentlyContinue)
if ($existing.Count -ge $Count -and -not $Regenerate) {
    Write-Host "$($existing.Count) clip(s) already in $OutDir (use -Regenerate to make them again)"
    exit 0
}

$report = New-Object Collections.Generic.List[string]
$good = New-Object Collections.Generic.List[object]
$id = 0
foreach ($p in $Prompts) {
    for ($t = 1; $t -le $TakesPerPrompt; $t++) {
        $id++
        $cache = Join-Path $CacheDir ('smoke_{0:D2}.pcm' -f $id)
        if (Test-Path $cache) {
            $raw = [IO.File]::ReadAllBytes($cache)
        } else {
            if (-not $Key) { throw 'Set ELEVENLABS_API_KEY to generate the takes.' }
            $raw = Invoke-Sfx $p $Seconds
            [IO.File]::WriteAllBytes($cache, $raw)
        }
        # Stereo if the take is twice as long as asked for (see ConvertTo-Mono).
        if ($raw.Length -ge [int]($Seconds * $Rate * 2 * 1.8)) { $raw = ConvertTo-Mono $raw }
        $take = Format-Take $raw
        $why = $null
        $heard = ''
        if (-not $take.pcm) { $why = 'nearly silent' }
        elseif ($take.secs -lt 2.0) { $why = ('too short ({0:N1} s)' -f $take.secs) }
        elseif ($take.active -lt 0.35) { $why = ('mostly silence ({0:P0} active)' -f $take.active) }
        else {
            $heard = Get-Heard $take.pcm
            $events = ([regex]::Matches($heard, '[\(\[][^\)\]]*[\)\]]') | ForEach-Object { $_.Value }) -join ' '
            $words = ($heard -replace '[\(\[][^\)\]]*[\)\]]', ' ' -replace '[^\p{L} ]', ' ').Trim()
            if ($words -match '\p{L}{2,}') { $why = "a voice says something: '$heard'" }
            elseif ($events -notmatch "(?i)$Hear") { $why = "no breath heard: '$heard'" }
        }
        $line = 'smoke_{0:D2}  {1,4:N1} s  rms {2,5:N0}  active {3,4:P0}  {4}  heard "{5}"' -f $id, $take.secs, $take.rms, $take.active, $(if ($why) { "REJECTED: $why" } else { 'ok' }), $heard
        Write-Host $line; $report.Add($line)
        if (-not $why) { $good.Add(@{ id = $id; take = $take }) }
    }
}
[IO.File]::WriteAllLines((Join-Path $CacheDir 'smoke-report.txt'), $report)
if ($good.Count -lt $Count) { Write-Host "only $($good.Count) usable take(s) of $id (wanted $Count)" -ForegroundColor Yellow }
if ($good.Count -eq 0) { exit 1 }

# The takes with the most breath in them, in the order they were made.
$pick = @($good | Sort-Object { -$_.take.active } | Select-Object -First $Count | Sort-Object { $_.id })
Get-ChildItem $OutDir -Filter *.wav -ErrorAction SilentlyContinue | Remove-Item -Force
$n = 0
foreach ($g in $pick) {
    $n++
    $path = Join-Path $OutDir ('{0:D2}.wav' -f $n)
    [IO.File]::WriteAllBytes($path, (Get-PcmWav $g.take.pcm))
    Write-Host ('{0}  <- smoke_{1:D2}  {2:N1} s' -f $path, $g.id, $g.take.secs)
}
Write-Host "$n clip(s) written to $OutDir"

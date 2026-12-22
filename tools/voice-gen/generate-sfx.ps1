# VISF+ - scene sound loops (ElevenLabs sound effects).
#
# Writes the loops the mod plays under a scene, next to the voices:
#
#   mods\intimacy\sounds\oral\veryslow|slow|normal|fast|veryfast\NN.wav   wet mouth sounds (oral positions)
#   mods\intimacy\sounds\clap\veryslow|slow|normal|fast|veryfast\NN.wav   skin-on-skin clapping (sex positions)
#
# (22050 Hz mono G.711 mu-law WAV. Every file is a seamless loop; the mod picks one per position
# and tempo. Files can be replaced by hand: any 16-bit PCM or mu-law WAV that loops cleanly.)
#
# How a loop is made:
#   1. A few seconds of the real thing are generated (a row of slaps, a row of slurps).
#   2. Mouth sounds are checked by ear, as far as a script can: ElevenLabs speech-to-text names
#      the audio event it hears; only recordings it calls slurping / sucking ('hear') are used.
#      For slaps that check is useless (it calls even plain hand claps "laughs" or "clicking"),
#      so slaps are chosen by what can be measured ('decay', 'pitch'): a slap on skin rings for
#      30-130 ms and sits around 0.6-2.2 kHz; clicks and ticks are shorter and brighter.
#   3. The single sounds are cut out of the recordings.
#   4. They are laid out in an exact rhythm per tempo with small level and timing variations. So
#      the tempo of every loop is known, its length is a whole number of beats, and it repeats
#      without a seam. (Directly generated "looping" sounds had no reliable tempo and silent gaps.)
#
# The recordings and verdicts are kept in tools\voice-gen\sfx-source. Existing loops are kept.
# Key: environment variable ELEVENLABS_API_KEY (Process or User).
param(
    [string]$Only,       # optional regex on the relative path, e.g. 'oral\\slow\\02' or '^clap'
    [switch]$Regenerate, # build the loops again (the recordings are kept)
    [int]$Variations = 9
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$ToolDir = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $ToolDir)
$SoundRoot = Join-Path $RepoRoot 'mods\intimacy\sounds'
$CacheDir = Join-Path $ToolDir 'sfx-source'
$ReportFile = Join-Path $RepoRoot 'dist\sfx-report.txt'
Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $ToolDir 'SfxDsp.cs')))
$Rate = [SfxDsp]::Rate

$Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'Process')
if (-not $Key) { $Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'User') }

# Per kind: prompts for the recordings, what the recogniser must hear, how single sounds are cut
# out, and beats per second / beats per loop for each tempo.
$Kinds = [ordered]@{
    clap = @{
        prompts = @(
            'Two wet bodies slapping together rhythmically, fleshy smacking sounds, close-up, dry',
            'One person clapping their hands slowly, single hand claps one after another, close-up, dry room',
            'An open hand slapping a bare thigh repeatedly, dull fleshy slaps, close-up, dry room',
            'Repeated fleshy skin-on-skin smacking, thighs clapping together at a steady rhythm, close microphone, dry room, no voice, no music'
        )
        hear = $null; decay = @(30, 130); pitch = @(600, 2200); maxRecordings = 46
        minGapMs = 140; maxMs = 260; minMs = 40; onset = 0.3; preMs = 8; endFrac = 0.04; fadeMs = 30
        want = 56; perLoop = 6; jitter = 0.06; peak = 22000
        tempos = [ordered]@{ veryslow = @(1.0, 6); slow = @(1.5, 9); normal = @(2.3, 14); fast = @(3.3, 20); veryfast = @(4.4, 26) }
    }
    oral = @{
        prompts = @(
            'Close-up wet mouth sounds: sucking and slurping again and again with lip smacks and saliva, steady pace, dry, no voice, no music',
            'Sloppy wet slurping and sucking sounds, repeated at a steady pace, close microphone, dry, no voice, no music',
            'Wet lip smacking and sucking pops, repeated at a steady pace, close-up, dry, no voice, no music'
        )
        hear = 'slurp|suck|lick|kiss|smack|squelch|sip|saliva|wet|drink|gulp|chew|eating|munch|swallow'
        decay = $null; pitch = $null; maxRecordings = 32
        minGapMs = 220; maxMs = 520; minMs = 110; onset = 0.2; preMs = 15; endFrac = 0.06; fadeMs = 60
        want = 46; perLoop = 6; jitter = 0.10; peak = 20000
        tempos = [ordered]@{ veryslow = @(0.75, 7); slow = @(1.1, 10); normal = @(1.8, 16); fast = @(2.7, 24); veryfast = @(3.6, 32) }
    }
}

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

# G.711 mu-law WAV image (same layout as the voice clips).
function Get-UlawWav([byte[]]$ulaw) {
    $n = $ulaw.Length; $pad = $n % 2
    $ms = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter($ms)
    $w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](4 + 26 + 12 + 8 + $n + $pad)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $w.Write([int]18); $w.Write([int16]7); $w.Write([int16]1); $w.Write([int]$Rate); $w.Write([int]$Rate); $w.Write([int16]1); $w.Write([int16]8); $w.Write([int16]0)
    $w.Write([Text.Encoding]::ASCII.GetBytes('fact')); $w.Write([int]4); $w.Write([int]$n)
    $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$n); $w.Write($ulaw)
    if ($pad) { $w.Write([byte]0) }
    $w.Flush(); return , $ms.ToArray()
}

# What the recogniser hears in a recording, e.g. "[slapping]".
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

New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null
$VerdictFile = Join-Path $CacheDir 'verdicts.tsv'
$Verdicts = @{}
if (Test-Path $VerdictFile) {
    Get-Content $VerdictFile -Encoding UTF8 | ForEach-Object { $p = $_ -split "`t", 2; if ($p.Count -eq 2) { $Verdicts[$p[0]] = $p[1] } }
}

$report = New-Object Collections.Generic.List[string]
function Add-Line([string]$msg, [string]$color = 'Gray') { Write-Host $msg -ForegroundColor $color; $report.Add($msg) }
$made = 0

foreach ($kind in $Kinds.Keys) {
    $k = $Kinds[$kind]
    # Which loops of this kind are to be built?
    $todo = @()
    foreach ($tempo in $k.tempos.Keys) {
        for ($i = 1; $i -le $Variations; $i++) {
            $rel = '{0}\{1}\{2:D2}.wav' -f $kind, $tempo, $i
            if ($Only -and $rel -notmatch $Only) { continue }
            if ((Test-Path (Join-Path $SoundRoot $rel)) -and -not $Regenerate) { continue }
            $todo += @{ rel = $rel; tempo = $tempo; i = $i }
        }
    }
    if (-not $todo.Count) { continue }

    # 1-3) Recordings -> recognised -> single sounds.
    $hits = New-Object 'Collections.Generic.List[double[]]'
    $n = 0
    while ($hits.Count -lt $k.want -and $n -lt $k.maxRecordings) {
        $n++
        $name = '{0}_{1:D2}' -f $kind, $n
        $file = Join-Path $CacheDir "$name.pcm"
        if (-not (Test-Path $file)) {
            if (-not $Key) { throw 'Set ELEVENLABS_API_KEY to generate missing sounds.' }
            [IO.File]::WriteAllBytes($file, (Invoke-Sfx $k.prompts[($n - 1) % $k.prompts.Count] 5))
        }
        $pcm = [IO.File]::ReadAllBytes($file)
        $samples = [SfxDsp]::ToSamples($pcm)
        $secs = $samples.Length / $Rate
        $heard = '-'
        if ($k.hear) {
            if (-not $Verdicts.ContainsKey($name)) {
                if (-not $Key) { throw 'Set ELEVENLABS_API_KEY to check the sounds.' }
                $Verdicts[$name] = Get-Heard $pcm
                [IO.File]::WriteAllLines($VerdictFile, [string[]]@($Verdicts.Keys | Sort-Object | ForEach-Object { "$_`t$($Verdicts[$_])" }), (New-Object Text.UTF8Encoding($false)))
            }
            $heard = $Verdicts[$name]
            if ($heard -notmatch "(?i)$($k.hear)") { Add-Line ('{0}  {1,4:N1}s  heard: {2}  -> not used' -f $name, $secs, $heard) 'Yellow'; continue }
        }
        $cut = @([SfxDsp]::SliceHits($samples, $k.minGapMs, $k.maxMs, $k.minMs, $k.onset, $k.preMs, $k.endFrac, $k.fadeMs))
        $found = $cut.Count
        if ($k.decay) {
            # Measured choice: how long a hit rings and how bright it is.
            $cut = @($cut | Where-Object {
                    $d = [SfxDsp]::DecayMs($_); $z = [SfxDsp]::ZcFreq($_)
                    $d -ge $k.decay[0] -and $d -le $k.decay[1] -and $z -ge $k.pitch[0] -and $z -le $k.pitch[1] })
        }
        # The recordings are stereo (left and right sample by turns) and are sliced here as if
        # they were mono, so every figure above is in "half speed" time: the limits of 'decay',
        # 'pitch', 'minGapMs' ... were found that way and choose the same single sounds as ever.
        # Each chosen sound is then brought to its true speed (see SfxDsp.PairsToMono). Until
        # 2026-12-16 this step was missing and every loop played an octave too low.
        $cut = @($cut | ForEach-Object { , [SfxDsp]::PairsToMono($_) })
        foreach ($h in $cut) { $hits.Add($h) }
        $lens = @($cut | ForEach-Object { [int](1000.0 * $_.Length / $Rate) })
        Add-Line ('{0}  {1,4:N1}s  heard: {2}  -> {3} of {4} single sound(s) used ({5} ms)' -f $name, $secs, $heard, $cut.Count, $found, ($lens -join ', '))
    }
    if ($hits.Count -lt $k.perLoop + 3) { throw "Only $($hits.Count) usable $kind sounds from $n recordings." }
    $all = $hits.ToArray()
    Add-Line ("{0}: {1} single sounds chosen" -f $kind, $all.Length)

    # 4) The loops: each variation uses its own subset of the sounds and its own pattern.
    $step = [Math]::Max(1, [int][Math]::Floor($all.Length / $Variations))
    foreach ($t in $todo) {
        $bps = $k.tempos[$t.tempo][0]; $beats = [int]$k.tempos[$t.tempo][1]
        $set = New-Object 'double[][]' $k.perLoop
        for ($j = 0; $j -lt $k.perLoop; $j++) { $set[$j] = $all[(($t.i - 1) * $step + $j) % $all.Length] }
        $loop = [SfxDsp]::BuildBeatLoop($set, $beats, $bps, 1000 * $t.i + [int]($bps * 10), $k.jitter)
        # Peak-levelled only: single sounds stay crisp, a faster loop is naturally denser and louder.
        $pcmOut = [SfxDsp]::Normalize($loop, 1e9, $k.peak)
        $s = [SfxDsp]::ToSamples($pcmOut)
        $path = Join-Path $SoundRoot $t.rel
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $path) | Out-Null
        [IO.File]::WriteAllBytes($path, (Get-UlawWav ([SfxDsp]::ToUlaw($pcmOut))))
        $made++
        Add-Line ('{0,-22} OK  {1,5:N2}s  {2,2} beats at {3}/s  measured {4:N2} events/s  longest gap {5:N2}s  rms {6,5:N0}  peak {7,5:N0}' -f $t.rel, ($s.Length / $Rate), $beats, $bps, [SfxDsp]::EventRate($s, 150), [SfxDsp]::LongestQuiet($s, 0.2), [SfxDsp]::Rms($s), [SfxDsp]::Peak($s))
    }
}

$total = @(Get-ChildItem $SoundRoot -Recurse -Filter *.wav -ErrorAction SilentlyContinue).Count
Add-Line "sound folder: $total loop(s) | new: $made" 'Cyan'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ReportFile) | Out-Null
$report | Add-Content -Path $ReportFile -Encoding UTF8

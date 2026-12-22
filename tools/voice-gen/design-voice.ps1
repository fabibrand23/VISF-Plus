# Creates a new synthetic voice with ElevenLabs Voice Design and saves it to the account.
# Prints the new voice_id. Key: ELEVENLABS_API_KEY (Process or User).
param(
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][string]$Description
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'Process')
if (-not $Key) { $Key = [Environment]::GetEnvironmentVariable('ELEVENLABS_API_KEY', 'User') }
if (-not $Key) { throw 'Set ELEVENLABS_API_KEY first.' }

function Invoke-Json([string]$url, $body) {
    $c = New-Object Net.Http.HttpClient
    $c.Timeout = [TimeSpan]::FromSeconds(180)
    $c.DefaultRequestHeaders.Add('xi-api-key', $Key)
    $json = $body | ConvertTo-Json -Depth 5
    $content = New-Object Net.Http.ByteArrayContent(, [Text.Encoding]::UTF8.GetBytes($json))
    $content.Headers.ContentType = [Net.Http.Headers.MediaTypeHeaderValue]::Parse('application/json; charset=utf-8')
    $r = $c.PostAsync($url, $content).Result
    $txt = $r.Content.ReadAsStringAsync().Result
    if (-not $r.IsSuccessStatusCode) { throw "HTTP $([int]$r.StatusCode) $url : $($txt.Substring(0, [Math]::Min(400, $txt.Length)))" }
    return $txt | ConvertFrom-Json
}

$design = Invoke-Json 'https://api.elevenlabs.io/v1/text-to-voice/design' @{
    voice_description  = $Description
    model_id           = 'eleven_ttv_v3'
    auto_generate_text = $true
}
$preview = @($design.previews)[0]
if (-not $preview.generated_voice_id) { throw 'Voice Design returned no preview.' }
Write-Host "previews: $(@($design.previews).Count), using $($preview.generated_voice_id) ($([Math]::Round($preview.duration_secs, 1)) s)"
$saved = Invoke-Json 'https://api.elevenlabs.io/v1/text-to-voice' @{
    voice_name         = $Name
    voice_description  = $Description
    generated_voice_id = $preview.generated_voice_id
}
Write-Host "VOICE_ID=$($saved.voice_id)"

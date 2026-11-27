[CmdletBinding()]
param([string]$ClientId, [switch]$Poll)

$ErrorActionPreference = 'Stop'
$settings = Join-Path $env:LOCALAPPDATA 'Lightshow\spotify.json'
$tokenUri = 'https://accounts.spotify.com/api/token'

if ($Poll) {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $config = Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json
    $secret = ConvertTo-SecureString $config.refresh
    $refresh = [Net.NetworkCredential]::new('', $secret).Password
    $expires = [DateTime]::MinValue
    $track = ''
    $tempo = ''
    $featuresAvailable = $true
    while ($true) {
        $delay = 2
        try {
            if ([DateTime]::UtcNow -ge $expires) {
                $token = Invoke-RestMethod -Uri $tokenUri -Method Post -TimeoutSec 8 -Body @{
                    grant_type = 'refresh_token'; refresh_token = $refresh; client_id = $config.client_id
                }
                $expires = [DateTime]::UtcNow.AddSeconds($token.expires_in - 60)
                if ($token.refresh_token) {
                    $refresh = $token.refresh_token
                    $config.refresh = ConvertTo-SecureString $refresh -AsPlainText -Force | ConvertFrom-SecureString
                    $config | ConvertTo-Json -Compress | Set-Content -LiteralPath $settings -Encoding UTF8
                }
                $headers = @{ Authorization = "Bearer $($token.access_token)" }
            }
            $playing = Invoke-RestMethod -Uri 'https://api.spotify.com/v1/me/player/currently-playing' -Headers $headers -TimeoutSec 8
            if (!$playing.item) {
                [Console]::WriteLine('idle')
            } else {
                if ($playing.item.uri -ne $track) {
                    $track = $playing.item.uri
                    $tempo = ''
                    if ($featuresAvailable -and $playing.item.type -eq 'track' -and !$playing.item.is_local -and $playing.item.id -match '^[A-Za-z0-9]+$') {
                        try {
                            $features = Invoke-RestMethod -Uri "https://api.spotify.com/v1/audio-features/$($playing.item.id)" -Headers $headers -TimeoutSec 4
                            if ($features.tempo) { $tempo = ([double]$features.tempo).ToString([Globalization.CultureInfo]::InvariantCulture) }
                        } catch {
                            if ([int]$_.Exception.Response.StatusCode -eq 403) { $featuresAvailable = $false }
                        }
                    }
                }
                $state = if ($playing.is_playing) { 'playing' } else { 'paused' }
                $title = ($playing.item.name -replace '[\r\n\t]', ' ')
                [Console]::WriteLine("$state`t$track`t$tempo`t$title")
            }
        } catch {
            $status = [int]$_.Exception.Response.StatusCode
            if ($status -eq 401) { $expires = [DateTime]::MinValue }
            $delay = 10
            if ($status -eq 429) {
                $delay = [Math]::Max($delay, [int]$_.Exception.Response.Headers['Retry-After'])
            }
            [Console]::WriteLine('offline')
        }
        Start-Sleep -Seconds $delay
    }
}

if ($ClientId -notmatch '^[a-fA-F0-9]{32}$') { throw 'Pass your Spotify app Client ID with -ClientId.' }
$redirect = 'http://127.0.0.1:53682/callback/'
function ConvertTo-Base64Url([byte[]]$Bytes) {
    [Convert]::ToBase64String($Bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_')
}
function Receive-SpotifyAuthorization($Listener, [uri]$RedirectUri, [string]$ExpectedState, [TimeSpan]$Timeout) {
    $elapsed = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $remaining = $Timeout - $elapsed.Elapsed
        if ($remaining -le [TimeSpan]::Zero) { throw 'Spotify authorization timed out.' }
        $pending = $Listener.GetContextAsync()
        if (!$pending.Wait($remaining)) { throw 'Spotify authorization timed out.' }
        $context = $pending.GetAwaiter().GetResult()
        $request = $context.Request
        $matchesSession = $request.HttpMethod -ceq 'GET' -and
            $request.Url.AbsolutePath -ceq $RedirectUri.AbsolutePath -and
            [string]::Equals($request.QueryString['state'], $ExpectedState, [StringComparison]::Ordinal)
        $code = $request.QueryString['code']
        $denied = $matchesSession -and $request.QueryString['error']
        $accepted = $matchesSession -and !$denied -and $code
        $message = if ($accepted) { 'Authorization received. Return to PowerShell.' } else { 'Authorization was denied or invalid.' }
        try {
            $context.Response.StatusCode = if ($accepted) { 200 } else { 400 }
            $context.Response.Close([Text.Encoding]::UTF8.GetBytes($message), $true)
        } catch [Net.HttpListenerException], [IO.IOException], [ObjectDisposedException] {
            # A disconnected browser must not interrupt another pending callback.
        }
        if ($denied) { throw $message }
        if ($accepted) { return $code }
    }
}
$random = [Security.Cryptography.RandomNumberGenerator]::Create()
$bytes = [byte[]]::new(32)
$random.GetBytes($bytes)
$verifier = ConvertTo-Base64Url $bytes
$random.GetBytes($bytes)
$state = ConvertTo-Base64Url $bytes
$random.Dispose()
$sha = [Security.Cryptography.SHA256]::Create()
$challenge = ConvertTo-Base64Url ($sha.ComputeHash([Text.Encoding]::ASCII.GetBytes($verifier)))
$sha.Dispose()
$uri = "https://accounts.spotify.com/authorize?response_type=code&client_id=$ClientId&scope=user-read-currently-playing&redirect_uri=$([Uri]::EscapeDataString($redirect))&state=$state&code_challenge_method=S256&code_challenge=$challenge"
$listener = [Net.HttpListener]::new()
$listener.Prefixes.Add($redirect)
try {
    $listener.Start()
    Start-Process $uri
    $code = Receive-SpotifyAuthorization $listener $redirect $state ([TimeSpan]::FromMinutes(3))
} finally {
    $listener.Close()
}
$token = Invoke-RestMethod -Uri $tokenUri -Method Post -TimeoutSec 10 -Body @{
    grant_type = 'authorization_code'; client_id = $ClientId; code = $code
    redirect_uri = $redirect; code_verifier = $verifier
}
if (!$token.refresh_token) { throw 'Spotify did not return a refresh token.' }
New-Item -ItemType Directory -Force -Path (Split-Path $settings) | Out-Null
@{
    client_id = $ClientId
    refresh = ConvertTo-SecureString $token.refresh_token -AsPlainText -Force | ConvertFrom-SecureString
} | ConvertTo-Json -Compress | Set-Content -LiteralPath $settings -Encoding UTF8
Write-Output 'Spotify connected. Restart Lightshow and select Spotify.'

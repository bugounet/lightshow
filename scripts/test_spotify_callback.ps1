# Exercise the OAuth callback with queued requests and no network or account.
$ErrorActionPreference = 'Stop'
$tokens = $parseErrors = $null
$path = Join-Path $PSScriptRoot 'Connect-Spotify.ps1'
$ast = [Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw ($parseErrors -join [Environment]::NewLine) }
$receiver = $ast.Find({
    param($node)
    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Receive-SpotifyAuthorization'
}, $true)
. ([scriptblock]::Create($receiver.Extent.Text))

function New-TestCallback($method, [uri]$uri, $query) {
    $request = [pscustomobject]@{ HttpMethod = $method; Url = $uri; QueryString = $query }
    $response = [pscustomobject]@{ StatusCode = 0; WasClosed = $false }
    $response | Add-Member ScriptMethod Close { param($bytes, $blocking) $this.WasClosed = $true }
    [pscustomobject]@{ Request = $request; Response = $response }
}

function New-TestListener($items) {
    $listener = [pscustomobject]@{ Items = [Collections.Queue]::new([object[]]$items) }
    $listener | Add-Member ScriptMethod GetContextAsync {
        $source = [Threading.Tasks.TaskCompletionSource[object]]::new()
        if ($this.Items.Count) { $source.SetResult($this.Items.Dequeue()) }
        return $source.Task
    }
    return $listener
}

$callback = [uri]'http://127.0.0.1:53682/callback/'
$unrelated = @(
    (New-TestCallback GET $callback @{}),
    (New-TestCallback GET $callback @{ state = 'other-state'; error = 'access_denied' }),
    (New-TestCallback GET $callback @{ state = 'TEST-STATE'; code = 'sample' }),
    (New-TestCallback POST $callback @{ state = 'test-state'; code = 'sample' }),
    (New-TestCallback GET ([uri]::new($callback, 'other')) @{ state = 'test-state'; code = 'sample' })
)
$valid = New-TestCallback GET $callback @{ state = 'test-state'; code = 'sample' }
$listener = New-TestListener ($unrelated + $valid)
$result = Receive-SpotifyAuthorization $listener $callback 'test-state' ([TimeSpan]::FromSeconds(3))
if ($result -cne 'sample' -or $valid.Response.StatusCode -ne 200 -or !$valid.Response.WasClosed) {
    throw 'Expected the valid callback to complete authorization.'
}
foreach ($context in $unrelated) {
    if ($context.Response.StatusCode -ne 400 -or !$context.Response.WasClosed) { throw 'Invalid callback was not rejected.' }
}

$denial = New-TestCallback GET $callback @{ state = 'test-state'; error = 'access_denied' }
try {
    Receive-SpotifyAuthorization (New-TestListener @($denial)) $callback 'test-state' ([TimeSpan]::FromSeconds(2))
    throw 'Expected cancellation.'
} catch { if ($_.Exception.Message -cne 'Authorization was denied or invalid.') { throw } }
try {
    Receive-SpotifyAuthorization (New-TestListener @()) $callback 'test-state' ([TimeSpan]::FromMilliseconds(100))
    throw 'Expected timeout.'
} catch { if ($_.Exception.Message -cne 'Spotify authorization timed out.') { throw } }
Write-Output 'Spotify callback tests passed.'

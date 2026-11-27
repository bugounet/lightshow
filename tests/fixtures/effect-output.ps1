# Loopback fixture for the host integration test. Record acknowledged frames.
$ErrorActionPreference = 'Stop'
$fixtureName = 'Dimmer'
while ($line = [Console]::ReadLine()) {
    $call = $line | ConvertFrom-Json
    $reply = switch ($call.op) {
        hello {
            $record = $call.config.record
            @{ type = 'hello'; version = 1 }
        }
        inventory {
            @{ type = 'inventory'; fixtures = @(@{
                id = 'demo-0'; name = $fixtureName; capabilities = @{ dimmer = $true }
            }) }
        }
        setup {
            if ($call.command -eq 'exit') { exit 0 }
            if ($call.command -eq 'missing area') {
                @{ type = 'error'; error = @{ retryable = $true; message = 'Area unavailable' } }
            } elseif ($call.command.name) {
                $fixtureName = $call.command.name
                @{ type = 'setup'; info = @{ page = @{ restore = @{ name = $fixtureName } } } }
            } else {
                @{ type = 'setup'; info = @{ page = @{} } }
            }
        }
        start { @{ type = 'ok' } }
        write {
            [IO.File]::AppendAllText($record, $line + [Environment]::NewLine)
            @{ type = 'written'; errors = @() }
        }
        stop {
            [IO.File]::AppendAllText($record, $line + [Environment]::NewLine)
            @{ type = 'ok' }
        }
    }
    [Console]::WriteLine(($reply | ConvertTo-Json -Depth 6 -Compress))
}

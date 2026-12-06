$ErrorActionPreference = 'Stop'

try {
    $herdr = if ($env:HERDR_BIN_PATH) { $env:HERDR_BIN_PATH } else { 'herdr' }
    $paneArgs = @('plugin', 'pane', 'open', '--plugin', 'oryc', '--entrypoint', 'bridge', '--placement', 'tab', '--focus')
    if ($env:HERDR_WORKSPACE_ID) {
        $paneArgs += @('--workspace', $env:HERDR_WORKSPACE_ID)
    }
    & $herdr @paneArgs | Out-Null
    exit $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}

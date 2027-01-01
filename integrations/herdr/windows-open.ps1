$ErrorActionPreference = 'Stop'

try {
    $request = $env:HERDR_PLUGIN_CONTEXT_JSON | ConvertFrom-Json
    $sshHost = $null
    $root = $null

    if ($request.invocation_source -eq 'link_click') {
        $url = [string]$request.clicked_url
        if ($url -cnotmatch '^oryc://open\?([^#]+)$') {
            throw 'Expected an Oryc artifact link.'
        }
        $fields = @{}
        foreach ($pair in $Matches[1].Split('&')) {
            $key, $value = $pair -split '=', 2
            if ($key -cnotin @('host', 'path', 'root') -or
                [string]::IsNullOrEmpty($value) -or $fields.ContainsKey($key) -or
                $value -match '%(?![0-9a-f]{2})') {
                throw 'Invalid Oryc link parameters.'
            }
            $fields[$key] = [Uri]::UnescapeDataString($value)
        }
        $sshHost = $fields['host']
        $path = $fields['path']
        $root = $fields['root']
    } else {
        $path = ([string]$request.selected_text).Trim()
        if (!$path) {
            throw 'Select a full local path or an SSH path such as devbox:/work/chart.png.'
        }
        if ($path -match '^(["''`])(.+)\1$') {
            $path = $Matches[2]
        }
        if ($path -notmatch '^[a-z]:[/\\]' -and $path -match '^([^:]+):(/.+)$') {
            $sshHost = $Matches[1]
            $path = $Matches[2]
        }
    }

    if ($path -notmatch '\.(pdf|png|jpe?g|webp|svg|mmd|mermaid|md|markdown)$' -or $path -match '[\x00-\x1f"]') {
        throw 'Expected one PDF, PNG, JPEG, WebP, SVG, Mermaid, or Markdown path.'
    }
    if ($sshHost) {
        if ($sshHost -notmatch '^[a-z0-9_.@][a-z0-9_.@-]*$' -or $path -notmatch '^/[^/]') {
            throw 'Use an SSH alias and an absolute path.'
        }
        $openArgs = @('--remote', $sshHost, $path)
    } else {
        if ($path -notmatch '^[a-z]:[/\\]') {
            throw 'Use a full Windows path or include the SSH alias.'
        }
        $openArgs = @($path)
    }
    if ($root) {
        if ($path -notmatch '\.(md|markdown)$' -or $root -match '[\x00-\x1f"]' -or
            ($sshHost -and $root -notmatch '^/(?:[^/]|$)') -or
            (!$sshHost -and $root -notmatch '^[a-z]:[/\\]')) {
            throw 'Use an absolute Markdown root on the same host.'
        }
        $openArgs += @('--root', $root)
    }

    $launcher = Get-Command oryc.exe -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty Source
    if (!$launcher) {
        $launcher = Join-Path $env:LOCALAPPDATA 'Oryc\oryc.exe'
        if (!(Test-Path -LiteralPath $launcher -PathType Leaf)) {
            throw 'Install Oryc on this Windows machine or add oryc.exe to PATH.'
        }
    }

    & $launcher @openArgs
    exit $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}

# Claude Code invokes this status line with the documented session JSON on stdin.
$ErrorActionPreference = 'Stop'
try {
    $inputText = [Console]::In.ReadToEnd()
    if ($inputText.Length -gt 1048576) { return }
    $session = $inputText | ConvertFrom-Json
    $limits = [ordered]@{}
    foreach ($key in 'five_hour','seven_day') {
        $value = $session.rate_limits.$key
        if ($null -eq $value -or $null -eq $value.used_percentage) { continue }
        $used = $value.used_percentage
        if ($used -isnot [ValueType] -or $used -is [bool] -or $used -lt 0 -or $used -gt 100) { continue }
        $limits[$key] = @{ used_percentage = [double]$used; resets_at = $value.resets_at }
    }
    $parts = @($session.model.display_name)
    if ($limits.Contains('five_hour')) { $parts += '5h ' + $limits.five_hour.used_percentage + '%' }
    if ($limits.Contains('seven_day')) { $parts += '7d ' + $limits.seven_day.used_percentage + '%' }
    [Console]::WriteLine(($parts | Where-Object { $_ }) -join ' | ')
    if ($limits.Count -eq 0) { return }

    $exportPath = Join-Path $PSScriptRoot 'daozai-usage.json'
    $checkPath = Join-Path $PSScriptRoot 'daozai-statusline-check'
    $gate = [IO.File]::Open($checkPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    try {
        if ($gate.Length -gt 0 -and ([datetime]::UtcNow - [IO.File]::GetLastWriteTimeUtc($checkPath)).TotalSeconds -lt 60) { return }
        $gate.Position = 0
        $gate.WriteByte(1)
    } finally { $gate.Dispose() }
    $cli = Get-Command -Name 'claude.exe' -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$cli) { return }
    $identity = (& $cli.Source auth status 2>$null | Out-String) | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $identity.loggedIn -ne $true -or $identity.authMethod -ne 'claude.ai') { return }
    if (!$identity.email -or !$identity.orgId) { return }
    if ($identity.configDirectory -and ([IO.Path]::GetFullPath($identity.configDirectory) -ne [IO.Path]::GetFullPath($PSScriptRoot))) { return }
    $digest = [Security.Cryptography.SHA256]::Create()
    try {
        $principal = $identity.email.Trim().ToLowerInvariant() + [char]0 + $identity.orgId.Trim().ToLowerInvariant()
        $fingerprint = [BitConverter]::ToString($digest.ComputeHash([Text.Encoding]::UTF8.GetBytes($principal))).Replace('-','').ToLowerInvariant()
    } finally { $digest.Dispose() }
    $record = @{ version = 2; identity = $fingerprint; at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); rate_limits = $limits }
    $temporary = $exportPath + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    try {
        [IO.File]::WriteAllText($temporary, ($record | ConvertTo-Json -Depth 6 -Compress), [Text.UTF8Encoding]::new($false))
        if ([IO.File]::Exists($exportPath)) {
            [IO.File]::Replace($temporary, $exportPath, [System.Management.Automation.Language.NullString]::Value)
        } else { [IO.File]::Move($temporary, $exportPath) }
    } finally { if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) } }
} catch { exit 0 }

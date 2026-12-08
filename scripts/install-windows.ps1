#requires -Version 5.1
[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version,
    [switch]$VerifyOnly
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'Jino Island requires 64-bit Windows.'
}
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$project = 'XUAN-JI-01/jino-island'
$releasePath = if ($Version) { "tags/v$Version" } else { 'latest' }
$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$project/releases/$releasePath" -Headers @{ 'User-Agent' = 'Jino-Island-Installer' }
if ($release.draft -or $release.prerelease -or $release.tag_name -notmatch '^v(\d+\.\d+\.\d+)$') {
    throw 'Expected a public stable release.'
}
$tag = [string]$release.tag_name
$resolved = [version]$tag.Substring(1)
if ($Version -and $tag -ne "v$Version") { throw 'Unexpected release tag.' }
$filenameVersion = if ($resolved.Build -eq 0) { $resolved.ToString(2) } else { $resolved.ToString(3) }
$name = "Jino-Island-v$filenameVersion-windows-x64-Setup.exe"
$setupAsset = @($release.assets | Where-Object name -eq $name)
if ($setupAsset.Count -ne 1 -or 'SHA256SUMS.txt' -notin $release.assets.name) {
    throw 'The Windows installer or its checksum list is missing.'
}
$base = "https://github.com/$project/releases/download/$tag"
$sums = (Invoke-WebRequest "$base/SHA256SUMS.txt" -UseBasicParsing).Content
if ($sums -is [byte[]]) { $sums = [Text.Encoding]::ASCII.GetString($sums) }
$pattern = '(?mi)^([0-9a-f]{64})  ' + [regex]::Escape($name) + '\r?$'
$lines = [regex]::Matches($sums, $pattern)
if ($lines.Count -ne 1) { throw 'Missing or ambiguous installer checksum.' }
$expected = $lines[0].Groups[1].Value
if ($setupAsset[0].digest -and $setupAsset[0].digest -ne "sha256:$expected") { throw 'GitHub and manifest digests disagree.' }

$folder = Join-Path ([IO.Path]::GetTempPath()) ("JinoInstall-" + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($folder)
$installer = Join-Path $folder $name
try {
    Invoke-WebRequest "$base/$name" -OutFile $installer -UseBasicParsing
    $actual = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw 'Installer SHA-256 mismatch.' }
    Write-Output "Verified $tag SHA-256 $actual"
    if ($VerifyOnly) { return }
    $registryPath = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\JinoIsland'
    $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser','Registry32')
    try {
        $current = $hive.OpenSubKey($registryPath)
        if ($current) {
            try {
                $installed = $current.GetValue('DisplayVersion')
                $location = $current.GetValue('InstallLocation')
                $product = $current.GetValue('DisplayName')
                if ($installed -and $location -and $product -and ([version]$installed -ge $resolved) -and (Test-Path -LiteralPath (Join-Path $location "$product.exe") -PathType Leaf)) {
                    Write-Output "Already installed: $installed in $location"
                    return
                }
            } finally { $current.Dispose() }
        }
        $process = Start-Process -FilePath $installer -ArgumentList '/S' -PassThru -Wait
        if ($process.ExitCode -eq 3) { throw 'Exit Jino Island from the system tray, then retry.' }
        if ($process.ExitCode -ne 0) { throw "Installer exited with code $($process.ExitCode)." }
        $entry = $hive.OpenSubKey($registryPath)
        if (-not $entry) { throw 'Installer registration was not found.' }
        try {
            $location = $entry.GetValue('InstallLocation')
            $product = $entry.GetValue('DisplayName')
            $installed = $entry.GetValue('DisplayVersion')
            if ($installed -ne $resolved.ToString(3) -or -not (Test-Path -LiteralPath (Join-Path $location "$product.exe") -PathType Leaf)) {
                throw 'Installed version or executable could not be verified.'
            }
            Write-Output "Installed $installed in $location"
        } finally { $entry.Dispose() }
    } finally { $hive.Dispose() }
} finally {
    if (Test-Path -LiteralPath $installer) { Remove-Item -LiteralPath $installer -Force }
    if (Test-Path -LiteralPath $folder) { [IO.Directory]::Delete($folder) }
}

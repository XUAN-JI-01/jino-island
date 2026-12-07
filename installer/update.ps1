param(
    [Parameter(Mandatory=$true)][string]$WorkPath,
    [Parameter(Mandatory=$true)][string]$TargetExe,
    [int]$ParentProcessId
)
$ErrorActionPreference = 'Stop'
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
$product = 'Jino的小岛'
$mainName = "$product.exe"
$cache = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'JinoIsland\Updates')).TrimEnd('\')
$work = [IO.Path]::GetFullPath($WorkPath).TrimEnd('\')
$target = [IO.Path]::GetFullPath($TargetExe)
$targetDir = [IO.Path]::GetDirectoryName($target)
# Embedded at build time from the same file list that creates the portable ZIP.
$payload = @'
@DABAI_PAYLOAD@
'@ -split '\r?\n'
$stage = $null
$cacheValidated = $false
$parentExited = $false
$rollbackOk = $true
$mutex = $null
$ownsMutex = $false
$changed = [Collections.Generic.List[object]]::new()

function Assert-PlainPath([string]$PathToCheck) {
    $p = [IO.Path]::GetFullPath($PathToCheck)
    while ($p) {
        if ((Test-Path -LiteralPath $p) -and ((Get-Item -LiteralPath $p -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw '更新目录包含不受支持的目录链接。'
        }
        $parent = [IO.Directory]::GetParent($p)
        $p = if ($parent) { $parent.FullName } else { $null }
    }
}

function Move-AtomicFile([string]$From, [string]$To) {
    # Keep the old file in place during the bounded wait. Scanning an executable can temporarily
    # deny its replacement even after the parent exited and the file is readable and writable.
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $delay = 100
    while ($true) {
        if ([DabaiUpdateFiles]::MoveFileEx($From, $To, 9)) { return }
        $code = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        $remaining = 20000 - $clock.ElapsedMilliseconds
        if ($code -notin 5,32,33 -or $remaining -le 0) {
            $detail = [ComponentModel.Win32Exception]::new($code).Message
            $name = [IO.Path]::GetFileName($To)
            throw [ComponentModel.Win32Exception]::new($code, "无法替换 $name（Windows $code，$detail）。")
        }
        Start-Sleep -Milliseconds ([Math]::Min([long]$delay, $remaining))
        $delay = [Math]::Min(1000, $delay * 2)
    }
}

try {
    if (-not [string]::Equals([IO.Path]::GetDirectoryName($work), $cache, [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($work) -notmatch '^update-\d+-\d+$') { throw '更新缓存目录无效。' }
    Assert-PlainPath $work
    $cacheValidated = $true
    Assert-PlainPath $target
    $old = [Diagnostics.FileVersionInfo]::GetVersionInfo($target)
    if ($old.InternalName -cne 'JinoIsland' -or $old.ProductName -cne $product) { throw '目标不是Jino的小岛程序。' }
    $version = [IO.File]::ReadAllText((Join-Path $work 'version.txt')).Trim()
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or [version]"$version.0" -le [version]$old.FileVersion) { throw '更新版本号无效。' }
    $archive = Join-Path $work 'update.zip'
    $hash = [IO.File]::ReadAllText((Join-Path $work 'hash.txt')).Trim()
    if ($hash -notmatch '^[a-fA-F0-9]{64}$' -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $hash) { throw '更新包校验失败。' }
    $ownsMutex = $false
    $mutex = [Threading.Mutex]::new($false, 'Local\JinoIslandApplyUpdate')
    try { $ownsMutex = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $ownsMutex = $true }
    if (-not $ownsMutex) { throw '已在应用另一个更新。' }

    $stage = Join-Path $targetDir ('.dabai-update-' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($stage)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class DabaiUpdateFiles {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool MoveFileEx(string source, string destination, int flags);
}
'@
    $plan = [Collections.Generic.List[object]]::new()
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $files = @($zip.Entries | Where-Object { $_.Name -ne '' })
        if ($files.Count -ne $payload.Count) { throw '安装文件清单不匹配，请从发布页下载完整安装包。' }
        $total = 0L
        # The parent executable is the commit point. Update other owned files first.
        foreach ($name in @($payload | Where-Object { $_ -cne $mainName }) + @($mainName)) {
            $entry = @($files | Where-Object { $_.FullName -ceq "$product/$name" })
            if ($entry.Count -ne 1) { throw '安装包缺少对应的程序文件。' }
            $total += $entry[0].Length
            if ($total -gt 320MB -or $entry[0].Length -gt 200MB) { throw '安装包解压大小异常。' }
            $dest = if ($name -ceq $mainName) { $target } else { [IO.Path]::GetFullPath((Join-Path $targetDir $name)) }
            if (-not $dest.StartsWith($targetDir.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase) -or
                ($name -cne $mainName -and [string]::Equals($dest, $target, [StringComparison]::OrdinalIgnoreCase))) { throw '安装文件目标无效。' }
            Assert-PlainPath $dest
            if ([IO.Directory]::Exists($dest)) { throw '安装路径中存在同名目录。' }
            $new = Join-Path $stage ("new-" + $plan.Count)
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry[0], $new)
            if ($name.EndsWith('.exe')) {
                $meta = [Diagnostics.FileVersionInfo]::GetVersionInfo($new)
                if ($meta.FileVersion -ne "$version.0" -or $meta.ProductName -cne $product -or $meta.InternalName -cne 'JinoIsland') {
                    throw '安装包内程序的产品或版本不匹配。'
                }
            }
            $plan.Add([pscustomobject]@{Destination=$dest; New=$new; Backup=(Join-Path $stage ("old-" + $plan.Count)); HadOriginal=[IO.File]::Exists($dest)})
        }
    } finally { $zip.Dispose() }
    [IO.File]::WriteAllText((Join-Path $work 'ready'), 'ok')
    if ($ParentProcessId -gt 0) {
        $parent = Get-Process -Id $ParentProcessId -ErrorAction SilentlyContinue
        if ($parent -and -not $parent.WaitForExit(60000)) { throw 'Jino的小岛尚未退出。' }
    }
    $parentExited = $true
    # Take all backups before the first replacement. The manifest contains program files only.
    foreach ($file in $plan) {
        Assert-PlainPath $file.Destination
        if ($file.HadOriginal) { [IO.File]::Copy($file.Destination, $file.Backup) }
    }
    foreach ($file in $plan) {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file.Destination))
        Move-AtomicFile $file.New $file.Destination
        $changed.Add($file)
    }
    Start-Process -FilePath $target -WorkingDirectory $targetDir -WindowStyle Hidden -ErrorAction Stop
    # NSIS is 32-bit; a portable copy should never alter an unrelated install's registration.
    foreach ($view in [Microsoft.Win32.RegistryView]::Registry32, [Microsoft.Win32.RegistryView]::Registry64) {
        $hive = $null; $key = $null
        try {
            $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::CurrentUser, $view)
            $key = $hive.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\JinoIsland',$true)
            if ($key -and [string]::Equals(([string]$key.GetValue('InstallLocation')).TrimEnd('\'), $targetDir, [StringComparison]::OrdinalIgnoreCase)) {
                $key.SetValue('DisplayVersion',$version)
            }
        } catch { } finally { if ($key) { $key.Dispose() }; if ($hive) { $hive.Dispose() } }
    }
} catch {
    $message = $_.Exception.Message
    for ($i=$changed.Count-1; $i -ge 0; $i--) {
        try {
            $item = $changed[$i]
            if ($item.HadOriginal) { Move-AtomicFile $item.Backup $item.Destination } else { [IO.File]::Delete($item.Destination) }
        } catch { $rollbackOk = $false }
    }
    if ($cacheValidated) { [IO.File]::WriteAllText((Join-Path $work 'error.txt'), $message) }
    if ($parentExited) {
        if ($rollbackOk) {
            try { Start-Process -FilePath $target -WorkingDirectory $targetDir -WindowStyle Hidden } catch { }
        } else { $message += "。原程序的备份仍在 $stage" }
        Add-Type -AssemblyName System.Windows.Forms
        [void][Windows.Forms.MessageBox]::Show("更新未完成。$message", 'Jino的小岛更新')
    }
    exit 1
} finally {
    if ($stage -and $rollbackOk -and [IO.Directory]::Exists($stage) -and
        [IO.Path]::GetFileName($stage) -match '^\.dabai-update-[0-9a-f]{32}$' -and
        [string]::Equals([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($stage)), $targetDir, [StringComparison]::OrdinalIgnoreCase)) {
        # Staging is flat and contains only files produced by this update.
        try {
            foreach ($entry in [IO.Directory]::EnumerateFiles($stage)) {
                if ([IO.Path]::GetFileName($entry) -match '^(new|old)-\d+$') { [IO.File]::Delete($entry) }
            }
            [IO.Directory]::Delete($stage)
        } catch { }
    }
    if ($ownsMutex) { $mutex.ReleaseMutex() }
    if ($mutex) { $mutex.Dispose() }
}
# Clear only the fixed files in the already verified cache folder.
foreach ($item in 'apply.ps1','update.zip','ready','hash.txt','version.txt') {
    try { [IO.File]::Delete((Join-Path $work $item)) } catch { }
}
try { [IO.Directory]::Delete($work) } catch { }

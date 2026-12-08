param(
    [Parameter(Mandatory)][string]$CompiledDirectory,
    [string]$OutputDirectory,
    [string]$MakeNsis,
    [ValidatePattern('^[a-fA-F0-9]{40}$')][string]$CertificateThumbprint,
    [string]$SignTool='signtool.exe'
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!$OutputDirectory) { $OutputDirectory=Join-Path $root 'dist' }
$OutputDirectory=[IO.Path]::GetFullPath($OutputDirectory)
$version=[regex]::Match((Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw),'(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if (!$version) { throw 'Package version is missing.' }
$mainExe=Get-Item -LiteralPath (Join-Path $CompiledDirectory 'daozai.exe')
$resource=$mainExe.VersionInfo
if ($resource.FileVersion -ne "$version.0" -or !$resource.ProductVersion) {
    throw "Expected Windows file version $version.0. Rebuild the executable before packaging."
}
$adapter=Get-Item -LiteralPath (Join-Path $CompiledDirectory 'daozai-codex-adapter.exe')
if ($adapter.VersionInfo.FileVersion -ne $resource.FileVersion) {
    throw 'Rebuild the Codex adapter with the same version as the application.'
}
$product='Jino的小岛'
$payload=Join-Path $root "dist/$product"
$files = Get-Content -Encoding UTF8 -LiteralPath (Join-Path $root 'installer/payload.txt')
foreach ($file in $files) {
    $source=switch($file) {
        "$product.exe" {Join-Path $CompiledDirectory 'daozai.exe'}
        'daozai-codex-adapter.exe' {Join-Path $CompiledDirectory $file}
        default {Join-Path $root $file}
    }
    $dest=Join-Path $payload $file
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
    Copy-Item -LiteralPath $source -Destination $dest -Force
}
if ($CertificateThumbprint) { $SignTool=(Get-Command $SignTool -ErrorAction Stop).Source }
function Sign-ReleaseFile([string]$File) {
    & $SignTool sign /sha1 $CertificateThumbprint /fd SHA256 /td SHA256 /tr 'https://timestamp.digicert.com' $File
    if ($LASTEXITCODE -ne 0) { throw "Signing failed for $File" }
    & $SignTool verify /pa /tw $File
    if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $File" }
}
if ($CertificateThumbprint) {
    foreach ($file in $files | Where-Object { $_.EndsWith('.exe') }) { Sign-ReleaseFile (Join-Path $payload $file) }
}
[void][IO.Directory]::CreateDirectory($OutputDirectory)
$publicVersion=if (([version]$version).Build -eq 0) { ([version]$version).ToString(2) } else { $version }
$baseName="Jino-Island-v$publicVersion-windows-x64"
$archives=@()
if ($MakeNsis) {
    $interface = Join-Path $root "dist/JinoSetupUI.exe"
    & (Join-Path $root "installer/ui/build.ps1") -OutputFile $interface
    $setup=Join-Path $OutputDirectory "$baseName-Setup.exe"
    $opts=@('/V2','/INPUTCHARSET','UTF8',"/DPAYLOAD_DIR=$payload","/DOUTPUT_EXE=$setup","/DSETUP_UI=$interface",
        "/DFILE_VERSION=$($resource.FileVersion)","/DDISPLAY_VERSION=$($resource.ProductVersion)","/DPACKAGE_VERSION=$version")
    if ($CertificateThumbprint) { $opts+=@("/DSIGN_TOOL=$SignTool","/DSIGN_SHA1=$CertificateThumbprint") }
    & $MakeNsis @opts (Join-Path $root 'installer/setup.nsi')
    if ($LASTEXITCODE -ne 0) { throw 'Windows installer build failed.' }
    if ($CertificateThumbprint) { Sign-ReleaseFile $setup }
    $archives+=$setup
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=Join-Path $OutputDirectory "$baseName.zip"
$stream=[IO.File]::Open($zip,[IO.FileMode]::Create)
try {
    $archive=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create,$true,[Text.Encoding]::UTF8)
    try {
        foreach ($file in $files) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive,(Join-Path $payload $file),"$product/$file")
        }
    } finally { $archive.Dispose() }
} finally { $stream.Dispose() }
$archives+=$zip
# Existing installations look up the ZIP by the three-part release tag.
if ($version -ne $publicVersion) {
    $updateZip=Join-Path $OutputDirectory "Jino-Island-v$version-windows-x64.zip"
    Copy-Item -LiteralPath $zip -Destination $updateZip -Force
    $archives+=$updateZip
}
$checks=foreach ($file in $archives) {
    $digest=(Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($file))"
}
[IO.File]::WriteAllLines((Join-Path $OutputDirectory 'SHA256SUMS.txt'),[string[]]$checks,[Text.Encoding]::ASCII)
$archives

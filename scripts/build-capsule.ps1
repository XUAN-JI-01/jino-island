param([string]$Target='x86_64-pc-windows-msvc', [string]$MakeNsis, [string]$CertificateThumbprint, [string]$SignTool='signtool.exe')
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $root
try {
    & cargo build --locked --release --target $Target --features sdk-material --bin daozai --bin daozai-codex-adapter
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    $meta=(& cargo metadata --no-deps --format-version 1 | ConvertFrom-Json)
    $compiled=Join-Path $meta.target_directory "$Target/release"
    $opts=@{CompiledDirectory=$compiled}
    if ($MakeNsis) { $opts.MakeNsis=$MakeNsis }
    if ($CertificateThumbprint) { $opts.CertificateThumbprint=$CertificateThumbprint; $opts.SignTool=$SignTool }
    & (Join-Path $PSScriptRoot 'package-capsule.ps1') @opts
} finally {Pop-Location}

param([Parameter(Mandatory)][string]$OutputFile)
$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
[void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($OutputFile)))
$refs = @('System.dll','System.Core.dll','System.Windows.Forms.dll','System.Xaml.dll','WPF/PresentationFramework.dll','WPF/PresentationCore.dll','WPF/WindowsBase.dll')
$options = @('/nologo','/target:winexe','/platform:x64','/optimize+','/codepage:65001',"/out:$OutputFile",
    "/win32icon:$root/assets/jino.ico","/win32manifest:$PSScriptRoot/setup.manifest",
    "/resource:$PSScriptRoot/Setup.xaml,Setup.xaml","/resource:$root/assets/jino-mark.png,Mark.png")
foreach ($ref in $refs) { $options += "/reference:$(Join-Path $framework $ref)" }
& (Join-Path $framework 'csc.exe') @options (Join-Path $PSScriptRoot 'Setup.cs')
if ($LASTEXITCODE) { throw 'Could not build the Jino installer interface.' }

# Rebuild with the exact source archive or unpack, modify and rebuild FFmpeg
# separately, then pass -FFmpegRoot pointing at that configured build.
param([string]$FFmpegRoot, [string]$Output = "$PSScriptRoot/BitWave.Media.dll")
$ErrorActionPreference='Stop'
$vswhere=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) {throw 'Visual Studio C++ tools missing'}
Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64' | Out-Null
if (!$FFmpegRoot) { $FFmpegRoot = & "$PSScriptRoot/Build-FFmpeg.ps1" -Cache $PSScriptRoot }
& link.exe /nologo /dll "/out:$Output" "$PSScriptRoot/vpxmd.lib" "$PSScriptRoot/aom.lib" "$PSScriptRoot/dx12.obj" "$PSScriptRoot/packet.obj" "$FFmpegRoot/libavformat/avformat.lib" "$FFmpegRoot/libavcodec/avcodec.lib" "$FFmpegRoot/libavutil/avutil.lib" "$FFmpegRoot/dispatcher/vpl.lib" d3d11.lib d3d12.lib dxgi.lib dxguid.lib gdi32.lib user32.lib bcrypt.lib ole32.lib advapi32.lib
if ($LASTEXITCODE) {throw 'Relinking failed'}

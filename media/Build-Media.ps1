#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$Destination,
    [switch]$TestParser,
    [switch]$TestAdapter,
    [string]$AomCache = "$PSScriptRoot/../target/aom-0963",
    [string]$Cache = "$PSScriptRoot/../target/ffmpeg",
    [switch]$Rebuild
)
$ErrorActionPreference='Stop'
$out=(New-Item -ItemType Directory -Force -Path $Destination).FullName
$vswhere=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) {throw "Visual Studio C++ tools missing"}
Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64' | Out-Null
# Compile every HLSL variant once, then embed the resulting DXBC in the bridge.
# Only the standalone diagnostic build still needs D3DCompile at runtime.
& cl.exe /nologo /std:c++20 /EHsc /MD "$PSScriptRoot\compile_shaders.cpp" "/Fo$out\compile_shaders.obj" "/Fe$out\compile_shaders.exe" /link d3dcompiler.lib
if ($LASTEXITCODE) {throw "Shader compiler failed to build"}
& "$out\compile_shaders.exe" "$out\bitwave_compute.generated.h"
if ($LASTEXITCODE) {throw "Compute shaders failed to compile"}
$ff = & "$PSScriptRoot/Build-FFmpeg.ps1" -Cache $Cache -Rebuild:$Rebuild
$aom = & "$PSScriptRoot/Build-Aom.ps1" -Cache $AomCache
$vpx = & "$PSScriptRoot/Build-Vpx.ps1" -Cache $Cache -FFmpegRoot $ff -AomRoot $aom
& cl.exe /nologo /std:c17 /O2 /MD /utf-8 /D_ISOC11_SOURCE /D_CRT_SECURE_NO_WARNINGS "/I$ff" "/I$ff/compat/atomics/win32" /c "$PSScriptRoot/packet.c" "/Fo$out/packet.obj"
if ($LASTEXITCODE) {throw 'FFmpeg AV1 transport check failed to build'}
& cl.exe /nologo /std:c++20 /EHsc /LD /O2 /MD /utf-8 /DBITWAVE_EMBEDDED_CS "/I$out" "/I$ff" "/I$aom/libaom-3.13.1" "/I$vpx" "$PSScriptRoot/dx12.cpp" "/Fo$out/dx12.obj" "/Fe$out/BitWave.Media.dll" /link "$vpx/x64/Release/vpxmd.lib" "$aom/build-x64/aom.lib" "$out/packet.obj" "$ff/libavformat/avformat.lib" "$ff/libavcodec/avcodec.lib" "$ff/libavutil/avutil.lib" "$ff/dispatcher/vpl.lib" d3d11.lib d3d12.lib dxgi.lib dxguid.lib gdi32.lib user32.lib bcrypt.lib ole32.lib advapi32.lib "/IMPLIB:$out/BitWave.Media.lib"
if ($LASTEXITCODE) {throw 'FFmpeg AV1 bridge failed to build'}
if ($TestAdapter) {
    & cl.exe /nologo /std:c++20 /EHsc /MD "$PSScriptRoot/adapter_test.cpp" "/Fo$out/adapter_test.obj" "/Fe$out/adapter_test.exe" /link "$out/BitWave.Media.lib" d3d12.lib dxgi.lib
    if ($LASTEXITCODE) {throw 'DX12 binding test failed to build'}
    & "$out/adapter_test.exe"
    if ($LASTEXITCODE) {throw 'DX12 binding test failed'}
}
if ($TestParser) {
    & cl.exe /nologo /std:c17 /O2 /MD /D_ISOC11_SOURCE "/I$ff" "/I$ff/compat/atomics/win32" "$PSScriptRoot/av1_policy_test.c" "/Fo$out/av1_policy_test.obj" "/Fe$out/av1_policy_test.exe" /link "$ff/libavcodec/avcodec.lib" "$ff/libavutil/avutil.lib" "$ff/dispatcher/vpl.lib" d3d11.lib d3d12.lib dxgi.lib dxguid.lib user32.lib bcrypt.lib ole32.lib advapi32.lib
    if ($LASTEXITCODE) {throw 'AV1 capability test failed to build'}
    & "$out/av1_policy_test.exe"
    if ($LASTEXITCODE) {throw 'AV1 capability test failed'}
    & cl.exe /nologo /std:c17 /O2 /MD "/I$ff" "$PSScriptRoot/packet_test.c" "/Fo$out/packet_test.obj" "/Fe$out/packet_test.exe" /link "$out/packet.obj" "$ff/libavcodec/avcodec.lib" "$ff/libavutil/avutil.lib" "$ff/dispatcher/vpl.lib" d3d11.lib d3d12.lib dxgi.lib dxguid.lib user32.lib bcrypt.lib ole32.lib advapi32.lib
    if ($LASTEXITCODE) {throw 'FFmpeg packet test failed to build'}
    & "$out/packet_test.exe"
    if ($LASTEXITCODE) {throw 'FFmpeg packet tests failed'}
}
# The signed installation layout remains unchanged. Distribute this kit
# alongside the installer and portable ZIP. Store packages include it inside.
$kit = (New-Item -ItemType Directory -Force -Path "$out/relink").FullName
Copy-Item -LiteralPath "$Cache/nv.tar.gz","$Cache/amd.tar.gz","$Cache/vpl.tar.gz","$Cache/src.tar.gz","$ff/COPYING.LGPLv2.1","$PSScriptRoot/Build-FFmpeg.ps1","$PSScriptRoot/Relink.ps1","$PSScriptRoot/RELINK.md","$out/dx12.obj","$out/packet.obj" -Destination $kit
Copy-Item -LiteralPath "$vpx/x64/Release/vpxmd.lib","$PSScriptRoot/Build-Vpx.ps1","$aom/build-x64/aom.lib","$PSScriptRoot/Build-Aom.ps1" -Destination $kit
Get-Content -LiteralPath "$PSScriptRoot/NOTICE.md","$ff/libvpl-2.15.0/LICENSE","$vpx/LICENSE","$vpx/PATENTS","$aom/libaom-3.13.1/LICENSE","$aom/libaom-3.13.1/PATENTS","$ff/COPYING.LGPLv2.1" | Set-Content -LiteralPath "$out/NOTICE.md" -Encoding utf8NoBOM
Get-Content "$ff/nv-codec-headers-n12.2.72.0/include/ffnvcodec/nvEncodeAPI.h" -TotalCount 26 | Add-Content "$out/NOTICE.md"
Get-Content "$ff/amf-headers-v1.5.3/AMF/core/Version.h" -TotalCount 31 | Add-Content "$out/NOTICE.md"
Copy-Item -LiteralPath "$PSScriptRoot/bitwave-av1.patch","$PSScriptRoot/bw_av1_policy.h" -Destination $kit
$hash=(Get-FileHash -LiteralPath "$out/BitWave.Media.dll").Hash
$hash | Set-Content -LiteralPath "$kit/media.sha256" -Encoding ascii
& tar.exe -a -cf "$out/BitWave-FFmpeg.zip" -C $kit nv.tar.gz amd.tar.gz vpl.tar.gz src.tar.gz COPYING.LGPLv2.1 Build-FFmpeg.ps1 bitwave-av1.patch bw_av1_policy.h Relink.ps1 RELINK.md dx12.obj packet.obj media.sha256 aom.lib Build-Aom.ps1 vpxmd.lib Build-Vpx.ps1
if ($LASTEXITCODE) {throw 'Could not package FFmpeg sources'}

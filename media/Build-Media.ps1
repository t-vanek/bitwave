param([Parameter(Mandatory)][string]$Destination,[switch]$TestParser)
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
& cl.exe /nologo /std:c++20 /EHsc /LD /O2 /MD /DBITWAVE_EMBEDDED_CS "/I$out" "$PSScriptRoot\dx12.cpp" "/Fo$out\dx12.obj" "/Fe$out\BitWave.Media.dll" /link d3d12.lib dxgi.lib dxguid.lib gdi32.lib user32.lib "/IMPLIB:$out\BitWave.Media.lib"
if ($LASTEXITCODE) {throw "AV1 bridge failed to build"}
if ($TestParser) {
    & cl.exe /nologo /std:c++20 /EHsc /O2 /MD "$PSScriptRoot\parser_test.cpp" "/Fo$out\parser_test.obj" "/Fe$out\parser_test.exe"
    if ($LASTEXITCODE) {throw "AV1 parser tests failed to build"}
    & "$out\parser_test.exe"
    if ($LASTEXITCODE) {throw "AV1 parser tests failed"}
}

param([Parameter(Mandatory)][string]$Destination,[switch]$TestParser)
$ErrorActionPreference='Stop'
$out=(New-Item -ItemType Directory -Force -Path $Destination).FullName
$vswhere=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) {throw "Visual Studio C++ tools missing"}
Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64' | Out-Null
& cl.exe /nologo /std:c++20 /EHsc /LD /O2 /MD "$PSScriptRoot\dx12.cpp" "/Fo$out\dx12.obj" "/Fe$out\ozmedia.dll" /link d3dcompiler.lib d3d12.lib dxgi.lib dxguid.lib gdi32.lib user32.lib "/IMPLIB:$out\ozmedia.lib"
if ($LASTEXITCODE) {throw "AV1 bridge failed to build"}
if ($TestParser) {
    & cl.exe /nologo /std:c++20 /EHsc /O2 /MD "$PSScriptRoot\parser_test.cpp" "/Fo$out\parser_test.obj" "/Fe$out\parser_test.exe"
    if ($LASTEXITCODE) {throw "AV1 parser tests failed to build"}
    & "$out\parser_test.exe"
    if ($LASTEXITCODE) {throw "AV1 parser tests failed"}
}

#requires -Version 7.2
# Run after Build-FFmpeg and Build-Aom, using their verified Make and NASM.
param([Parameter(Mandatory)][string]$Cache, [string]$FFmpegRoot, [string]$AomRoot)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $Cache).Path
$archive="$root/vpx.tar.gz"
if (!(Test-Path -LiteralPath $archive)) {
    $tmp="$archive.$([guid]::NewGuid()).download"
    Invoke-WebRequest 'https://codeload.github.com/webmproject/libvpx/tar.gz/refs/tags/v1.15.2' -OutFile $tmp -MaximumRetryCount 2
    Move-Item -LiteralPath $tmp -Destination $archive
}
if ((Get-FileHash $archive).Hash -cne '26FCD3DB88045DEE380E581862A6EF106F49B74B6396EE95C2993A260B4636AA') {
    throw 'Unexpected libvpx archive hash'
}
$stamp="$env:VCToolsVersion $((Get-FileHash $PSCommandPath).Hash)"
$src="$root/libvpx-1.15.2"
$lib="$src/x64/Release/vpxmd.lib"
if ((Test-Path $lib) -and (Test-Path "$src/done") -and (Get-Content "$src/done") -ceq $stamp) {
    return $src
}
& tar.exe -xf $archive -C $root
if ($LASTEXITCODE) {throw 'Cannot unpack libvpx'}
$git=Split-Path (Split-Path (Get-Command git.exe).Source)
$previous=@($env:PATH,$env:MSYS2_PATH_TYPE)
Push-Location $src
try {
    $env:PATH="$FFmpegRoot\usr\bin;$AomRoot\nasm-2.16.03;$git\usr\bin;$env:PATH"
    $env:MSYS2_PATH_TYPE='inherit'
    & "$git/usr/bin/bash.exe" --noprofile --norc -c './configure --target=x86_64-win64-vs17 --as=nasm --disable-examples --disable-tools --disable-unit-tests --disable-docs --disable-vp8-decoder --disable-vp9-decoder --enable-realtime-only && make -j6 vpx.vcxproj' *> configure.log
    if ($LASTEXITCODE) {throw "See $src/configure.log"}
    $toolset=if ([int]($env:VisualStudioVersion.Split('.')[0]) -ge 18) {'v145'} else {'v143'}
    & msbuild.exe vpx.vcxproj /t:Rebuild /p:Configuration=Release /p:Platform=x64 "/p:PlatformToolset=$toolset" /verbosity:quiet *> build.log
    if ($LASTEXITCODE -or !(Test-Path $lib)) {throw "See $src/build.log"}
    Set-Content "$src/done" $stamp -Encoding ascii
} finally {
    Pop-Location
    $env:PATH,$env:MSYS2_PATH_TYPE=$previous
}
return $src

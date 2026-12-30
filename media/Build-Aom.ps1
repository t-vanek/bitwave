#requires -Version 7.2
# Run in the same x64 Visual Studio developer shell as Build-Media.
param([Parameter(Mandatory)][string]$Cache)
$ErrorActionPreference = 'Stop'
$root = (New-Item -ItemType Directory -Force -Path $Cache).FullName
function Get-AomDependency([string]$Url,[string]$File,[string]$Algorithm,[string]$Expected) {
    if (!(Test-Path -LiteralPath $File)) {
        Invoke-WebRequest -Uri $Url -OutFile $File -MaximumRetryCount 2
    }
    if ((Get-FileHash -LiteralPath $File -Algorithm $Algorithm).Hash -cne $Expected) {
        throw "Unexpected hash for $File"
    }
}
Get-AomDependency 'https://storage.googleapis.com/aom-releases/libaom-3.13.1.tar.gz' "$root/libaom-3.13.1.tar.gz" SHA256 '19E45A5A7192D690565229983DAD900E76B513A02306C12053FB9A262CBECA7D'
Get-AomDependency 'https://www.nasm.us/pub/nasm/releasebuilds/2.16.03/win64/nasm-2.16.03-win64.zip' "$root/nasm-2.16.03-win64.zip" SHA512 '22869CEB70EA0E6597FE06ABE205B5D5DD66B41FE54DDA73D338C488BA6EF13A39158F25B357616BF578752BB112869EF26AD897EB29352E85CF1ECC61A7C07A'
$src = "$root/libaom-3.13.1"
$build = "$root/build-x64"
$stamp = "$env:VCToolsVersion $((Get-FileHash -LiteralPath $PSCommandPath).Hash)"
if ((Test-Path "$build/aom.lib") -and (Test-Path "$build/done") -and (Get-Content "$build/done") -ceq $stamp) {
    return $root
}
& tar.exe -xf "$root/libaom-3.13.1.tar.gz" -C $root
if ($LASTEXITCODE) {throw 'Cannot unpack libaom'}
& tar.exe -xf "$root/nasm-2.16.03-win64.zip" -C $root nasm-2.16.03/nasm.exe
if ($LASTEXITCODE) {throw 'Cannot unpack NASM'}
$before=$env:PATH
try {
    $env:PATH = "$root/nasm-2.16.03;$env:VSINSTALLDIR\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;$env:VSINSTALLDIR\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;$before"
    $perl = Join-Path (Split-Path (Split-Path (Get-Command git.exe).Source)) "usr/bin/perl.exe"
    & cmake.exe -S $src -B $build -G Ninja -DCMAKE_BUILD_TYPE=Release '-DCMAKE_POLICY_VERSION_MINIMUM=3.10' "-DPERL_EXECUTABLE=$perl" -DENABLE_NASM=ON -DENABLE_DOCS=OFF -DENABLE_TOOLS=OFF -DENABLE_EXAMPLES=OFF -DENABLE_TESTS=OFF -DCONFIG_REALTIME_ONLY=1 -DCONFIG_SIZE_LIMIT=1 -DDECODE_WIDTH_LIMIT=4096 -DDECODE_HEIGHT_LIMIT=1088 -DCONFIG_AV1_HIGHBITDEPTH=0 *> "$root/configure.log"
    if ($LASTEXITCODE) {throw "See $root/configure.log"}
    & cmake.exe --build $build --target aom -j 10 *> "$root/build.log"
    if ($LASTEXITCODE -or !(Test-Path "$build/aom.lib")) {throw "See $root/build.log"}
    Set-Content -LiteralPath "$build/done" -Value $stamp -Encoding ascii
} finally { $env:PATH=$before }
return $root

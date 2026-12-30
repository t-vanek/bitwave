#requires -Version 7.2
# Sourced after initializing the x64 Visual Studio developer environment.
param([Parameter(Mandatory)][string]$Cache, [switch]$Rebuild)
$ErrorActionPreference = 'Stop'
$revision = '37c9f1878fb57eda6c5743f52d4bb2ced63cb603'
$srcHash = '021B9FA77DA6EABF3509F7CBED1147AC37E283D365FD79157B09992B39A29C74'
$makeHash = 'AF0BDBA17F06FE037F0194069ADAA31A8FE45F1A11381501896AEA1FAE37BD5D'
$dir = (New-Item -ItemType Directory -Force -Path $Cache).FullName
function Get-VerifiedArchive([string]$Uri,[string]$File,[string]$Hash) {
    if (!(Test-Path -LiteralPath $File)) {
        $tmp = "$File.$([guid]::NewGuid()).download"
        try {
            Invoke-WebRequest -Uri $Uri -OutFile $tmp -MaximumRetryCount 2
            if ((Get-FileHash -LiteralPath $tmp).Hash -cne $Hash) { throw "Invalid SHA256 for $File" }
            Move-Item -LiteralPath $tmp -Destination $File
        } finally {
            if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp }
        }
    }
    if ((Get-FileHash -LiteralPath $File).Hash -cne $Hash) { throw "Invalid SHA256 for $File" }
}
Get-VerifiedArchive "https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/$revision" "$dir/src.tar.gz" $srcHash
$configure = '--toolchain=msvc --arch=x86_64 --target-os=win64 --disable-autodetect --disable-x86asm --disable-all --disable-programs --disable-doc --disable-debug --disable-network --enable-avutil --enable-avcodec --enable-avformat --enable-muxer=matroska,mp4 --enable-bsf=extract_extradata --enable-encoder=aac --enable-d3d12va --enable-d3d11va --enable-amf --enable-ffnvcodec --enable-nvenc --enable-libvpl --enable-encoder=av1_nvenc,h264_nvenc,hevc_nvenc,av1_amf,h264_amf,hevc_amf,av1_qsv,h264_qsv,hevc_qsv,av1_d3d12va,h264_d3d12va,hevc_d3d12va --enable-decoder=av1,h264,hevc,vp8,vp9 --enable-hwaccel=av1_d3d12va,h264_d3d12va,hevc_d3d12va,vp9_d3d12va --enable-parser=av1,h264,hevc,vp8,vp9 --extra-cflags=-MD --extra-cflags=-Inv-codec-headers-n12.2.72.0/include --extra-cflags=-Iamf-headers-v1.5.3 --extra-cflags=-Ilibvpl-2.15.0/api --extra-cflags=-Ilibvpl-2.15.0/api/vpl'
$patch = Join-Path $PSScriptRoot 'bitwave-av1.patch'
$policy = Join-Path $PSScriptRoot 'bw_av1_policy.h'
$stamp = "4 $revision $configure $env:VCToolsVersion $env:WindowsSDKVersion $((Get-FileHash $patch).Hash) $((Get-FileHash $policy).Hash)"
$marker = "$dir/build.json"
if (!$Rebuild -and (Test-Path -LiteralPath $marker)) {
    $old = Get-Content -Raw -LiteralPath $marker | ConvertFrom-Json
    if ($old.stamp -ceq $stamp -and $old.path -match '^build-[a-f0-9]{32}$' -and
        (Test-Path -LiteralPath "$dir/$($old.path)/dispatcher/vpl.lib") -and
        (Test-Path -LiteralPath "$dir/$($old.path)/libavformat/avformat.lib") -and
        (Test-Path -LiteralPath "$dir/$($old.path)/libavcodec/avcodec.lib") -and
        (Test-Path -LiteralPath "$dir/$($old.path)/libavutil/avutil.lib")) {
        return "$dir/$($old.path)"
    }
}
Get-VerifiedArchive 'https://repo.msys2.org/msys/x86_64/make-4.4.1-3-x86_64.pkg.tar.zst' "$dir/make.pkg.tar.zst" $makeHash
$git = Split-Path (Split-Path (Get-Command git.exe).Source)
$bash = "$git/usr/bin/bash.exe"
if (!(Test-Path -LiteralPath $bash)) { throw 'Git for Windows with Bash is required.' }
$path = 'build-' + [guid]::NewGuid().ToString('N')
$build = (New-Item -ItemType Directory "$dir/$path").FullName
& tar.exe -xf "$dir/src.tar.gz" -C $build --strip-components=1
if ($LASTEXITCODE) {throw 'Cannot extract FFmpeg'}
& tar.exe -xf "$dir/make.pkg.tar.zst" -C $build usr/bin/make.exe
if ($LASTEXITCODE) {throw 'Cannot extract Make'}
$previous = @($env:PATH, $env:MSYS2_PATH_TYPE, $env:MSYS_NO_PATHCONV, $env:VSLANG)
Push-Location $build
try {
    # Use verified SDK headers and the static oneVPL dispatcher. The drivers
    # remain optional at runtime and are supplied by the adapter vendor.
    Get-VerifiedArchive 'https://codeload.github.com/FFmpeg/nv-codec-headers/tar.gz/refs/tags/n12.2.72.0' "$dir/nv.tar.gz" 'DBEAEC433D93B850714760282F1D0992B1254FC3B5A6CB7D76FC1340A1E47563'
    Get-VerifiedArchive 'https://github.com/GPUOpen-LibrariesAndSDKs/AMF/releases/download/v1.5.3/AMF-headers-v1.5.3.tar.gz' "$dir/amd.tar.gz" '0F521AD98041F8001147CDED4A660127F18B1C27A801A5CD691BDA1FA48381BE'
    Get-VerifiedArchive 'https://codeload.github.com/intel/libvpl/tar.gz/refs/tags/v2.15.0' "$dir/vpl.tar.gz" '7218C3B8206B123204C3827CE0CF7C008D5C693C1F58AB461958D05FE6F847B3'
    foreach ($sdk in 'nv','amd','vpl') {
        & tar.exe -xf "$dir/$sdk.tar.gz"
        if ($LASTEXITCODE) {throw "Cannot unpack $sdk"}
    }
    $env:PATH="$env:VSINSTALLDIR\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;$env:VSINSTALLDIR\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;$env:PATH"
    & cmake.exe -S libvpl-2.15.0 -B dispatcher -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DBUILD_EXPERIMENTAL=OFF *> dispatcher.log
    if ($LASTEXITCODE) {throw "See $build/dispatcher.log"}
    & cmake.exe --build dispatcher --target VPL -j 8 *>> dispatcher.log
    if ($LASTEXITCODE) {throw "See $build/dispatcher.log"}
    # MSVC has no pkg-config. Use FFmpeg's own compile/link probes with
    # the exact include paths and static library from this build.
    $cfg = [IO.File]::ReadAllText("$build/configure")
    $cfg = $cfg.Replace('check_pkg_config ffnvcodec "ffnvcodec >= 12.1.14.0" "$ffnv_hdr_list" ""', 'check_headers "$ffnv_hdr_list" && enable ffnvcodec')
    $cfg = $cfg.Replace('check_pkg_config libmfx "vpl >= 2.6" "mfxvideo.h mfxdispatcher.h" MFXLoad', 'check_lib libmfx "mfxvideo.h mfxdispatcher.h" MFXLoad dispatcher/vpl.lib -ladvapi32 -lole32 -luser32 -ldxgi')
    [IO.File]::WriteAllText("$build/configure",$cfg)
    # Apply only to the clean, verified source archive. Do not patch the cache in place.
    $lf = [IO.File]::ReadAllText($patch).Replace("`r`n", "`n").TrimEnd() + "`n"
    [IO.File]::WriteAllText("$build/bitwave-av1.patch", $lf)
    & git.exe apply --no-index --whitespace=nowarn bitwave-av1.patch
    if ($LASTEXITCODE) {throw 'Cannot apply the BitWave AV1 compatibility patch'}
    Copy-Item -LiteralPath $policy -Destination "$build/libavcodec/bw_av1_policy.h"
    if (!(Select-String -LiteralPath "$build/libavcodec/d3d12va_encode_av1.c" -SimpleMatch 'bw_av1_segments(' -Quiet)) { throw 'AV1 patch was not applied' }
    $env:PATH = "$build\usr\bin;$env:PATH;$git\usr\bin"
    $env:MSYS2_PATH_TYPE = 'inherit'
    $env:MSYS_NO_PATHCONV = '1'
    $env:VSLANG = '1033'
    Write-Host "Building FFmpeg AV1, H.264, HEVC, VP8 and VP9 at $build"
    # Avoid picking up BitWave's parent Git revision in av_version_info().
    "git-$revision" | Set-Content -LiteralPath FF_VERSION -Encoding ascii
    & $bash --noprofile --norc -c "./configure $configure > configure.log 2>&1 && make -j12 > make.log 2>&1"
    if ($LASTEXITCODE) { throw "Check $build/configure.log and make.log" }
    foreach ($flag in 'MATROSKA_MUXER','MP4_MUXER','EXTRACT_EXTRADATA_BSF','AAC_ENCODER','AV1_NVENC_ENCODER','AV1_AMF_ENCODER','AV1_QSV_ENCODER','H264_NVENC_ENCODER','H264_AMF_ENCODER','H264_QSV_ENCODER','HEVC_NVENC_ENCODER','HEVC_AMF_ENCODER','HEVC_QSV_ENCODER','AV1_D3D12VA_ENCODER','AV1_D3D12VA_HWACCEL','AV1_DECODER','H264_D3D12VA_ENCODER','H264_D3D12VA_HWACCEL','H264_DECODER','HEVC_D3D12VA_ENCODER','HEVC_D3D12VA_HWACCEL','HEVC_DECODER','VP8_DECODER','VP9_DECODER','VP9_D3D12VA_HWACCEL') {
        if (!(Select-String "^#define CONFIG_$flag 1$" config_components.h -Quiet)) { throw "Missing $flag" }
    }
    @{stamp=$stamp;path=$path} | ConvertTo-Json | Set-Content -LiteralPath $marker -Encoding utf8NoBOM
} finally {
    Pop-Location
    $env:PATH, $env:MSYS2_PATH_TYPE, $env:MSYS_NO_PATHCONV, $env:VSLANG = $previous
}
return $build

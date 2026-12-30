# BitWave Media and FFmpeg

This kit contains the exact FFmpeg sources (src.tar.gz), configuration script,
LGPL 2.1 text and the two x64 COFF object files needed to relink the video
module. The application executable does not link FFmpeg.
Build-FFmpeg.ps1 verifies the original source archive and applies
bitwave-av1.patch and bw_av1_policy.h for BitWave 0.96.3 (AV1 D3D12 configuration,
transform selection and segmentation metadata). The patch is part of the kit.
The CPU fallback is linked from the included aom.lib. Build-Aom.ps1 can reproduce
it from the official libaom 3.13.1 archive in an x64 Visual Studio developer shell.

The FFmpeg build uses the included nv.tar.gz, amd.tar.gz and vpl.tar.gz
archives. Build-FFmpeg.ps1 verifies them and replaces the pkg-config checks
with MSVC header and link tests. It builds the Intel oneVPL dispatcher
statically using Visual Studio's CMake and Ninja. A custom FFmpegRoot must
also provide dispatcher/vpl.lib. The GPU driver is supplied by the system.

The kit also includes vpxmd.lib for VP8 and VP9 encoding. Build-Vpx.ps1
reproduces it from libvpx 1.15.2 using the verified Make and NASM from the
FFmpeg and libaom build folders. Pass -Cache, -FFmpegRoot and -AomRoot.

On Windows x64 install Visual Studio C++ tools, a Windows 11 SDK (26100 or
later), Git for Windows and PowerShell 7.2 or newer. Run ./Relink.ps1 in a
writable copy of this folder to rebuild. The script downloads GNU Make from
MSYS2 with a pinned digest if it is not already in this folder.
To use your own compatible version, extract src.tar.gz, modify the sources,
build with the options from Build-FFmpeg.ps1, then run
`./Relink.ps1 -FFmpegRoot C:/path/to/modified/build`.
Keep the FFmpeg API and the internal av1_parse.h ABI compatible.

For local testing, copy the application executable and media folder to a
separate development directory and substitute the relinked media/BitWave.Media.dll.
Run the application executable directly. The signed update engine verifies
the original release, so keep the signed installation separate. Modification
for personal use and reverse engineering for debugging such changes is permitted.

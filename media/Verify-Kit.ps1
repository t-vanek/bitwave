# Verify the relinking kit belongs to the DLL we are packaging.
param([Parameter(Mandatory)][string]$Media)
$ErrorActionPreference = 'Stop'
$dir = Split-Path -LiteralPath (Resolve-Path -LiteralPath $Media).Path
$zip = [IO.Compression.ZipFile]::OpenRead("$dir/BitWave-FFmpeg.zip")
try {
    foreach ($name in 'nv.tar.gz','amd.tar.gz','vpl.tar.gz','vpxmd.lib','aom.lib','Build-Vpx.ps1','Build-Aom.ps1','dx12.obj','packet.obj','media.sha256','COPYING.LGPLv2.1','src.tar.gz','Build-FFmpeg.ps1','bitwave-av1.patch','bw_av1_policy.h','Relink.ps1','RELINK.md') {
        if (!$zip.GetEntry($name).Length) { throw "Missing $name in BitWave-FFmpeg.zip" }
    }
    foreach ($name in 'bitwave-av1.patch','bw_av1_policy.h','Build-FFmpeg.ps1','Build-Vpx.ps1','Build-Aom.ps1','Relink.ps1') {
        $entry = $zip.GetEntry($name).Open()
        try {
            if ((Get-FileHash -InputStream $entry).Hash -cne (Get-FileHash -LiteralPath "$PSScriptRoot/$name").Hash) {
                throw "Rebuild BitWave.Media.dll with current $name"
            }
        } finally { $entry.Dispose() }
    }
    $reader = [IO.StreamReader]::new($zip.GetEntry('media.sha256').Open())
    try { $expected = $reader.ReadToEnd().Trim() } finally { $reader.Dispose() }
    if ($expected -cne (Get-FileHash -LiteralPath $Media).Hash) { throw 'FFmpeg kit and media DLL differ' }
    $source = $zip.GetEntry('src.tar.gz').Open()
    try {
        $hash = (Get-FileHash -InputStream $source -Algorithm SHA256).Hash
        if ($hash -cne '021B9FA77DA6EABF3509F7CBED1147AC37E283D365FD79157B09992B39A29C74') { throw 'FFmpeg archive checksum mismatch' }
    } finally { $source.Dispose() }
    if (!(Select-String -LiteralPath "$dir/NOTICE.md" -SimpleMatch 'GNU LESSER GENERAL PUBLIC LICENSE' -Quiet)) {
        throw 'Missing FFmpeg license'
    }
} finally { $zip.Dispose() }

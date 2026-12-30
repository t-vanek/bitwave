# Portable desktop resolution inspector. Build without starting the BitWave client.
param([string]$Target = 'target', [string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --locked --release --bin bitwave-resolution --target-dir $Target
    if ($LASTEXITCODE) { throw 'Resolution inspector build failed.' }
    $release = (Resolve-Path (Join-Path $Target 'release')).Path
    & ./media/Verify-Kit.ps1 -Media "$release/media/BitWave.Media.dll"

    $out = if ($OutputDirectory) {
        (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
    } else {
        Join-Path (Resolve-Path $Target).Path 'diagnostics-resolution'
    }
    $folder = Join-Path $out 'BitWave-Resolution'
    New-Item -ItemType Directory -Force -Path "$folder/media" | Out-Null
    $files = [ordered]@{
        'BitWave-Resolution.exe' = "$release/bitwave-resolution.exe"
        'media/BitWave.Media.dll' = "$release/media/BitWave.Media.dll"
        'media/NOTICE.md' = "$release/media/NOTICE.md"
        'README.txt' = 'docs/Diagnostika-rozliseni.txt'
    }
    foreach ($item in $files.GetEnumerator()) {
        Copy-Item -LiteralPath $item.Value -Destination (Join-Path $folder $item.Key) -Force
    }
    Copy-Item -LiteralPath "$release/media/BitWave-FFmpeg.zip" -Destination $out -Force

    # Only pack the known files. Never distribute local reports or logs.
    $path = "$folder.zip"
    $stream = [IO.File]::Create($path)
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($name in $files.Keys) {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $archive, (Join-Path $folder $name), $name
                ) | Out-Null
            }
        } finally { $archive.Dispose() }
    } finally { $stream.Dispose() }
    Get-Item -LiteralPath "$folder/BitWave-Resolution.exe", $path | Select-Object FullName, Length
} finally {
    Pop-Location
}

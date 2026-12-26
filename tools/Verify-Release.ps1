#requires -Version 7.2
# Local post-build check. Use the test executable built from this checkout.
param(
    [Parameter(Mandatory)][string]$Release,
    [Parameter(Mandatory)][string]$Previous,
    [Parameter(Mandatory)][string]$TestBinary,
    [string]$Target = "$PSScriptRoot/../target"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Release).Path
$old = (Resolve-Path -LiteralPath $Previous).Path
$tests = (Resolve-Path -LiteralPath $TestBinary).Path
$build = (Resolve-Path -LiteralPath $Target).Path
$version = (Select-String '^version = "([^"]+)"' "$PSScriptRoot/../Cargo.toml").Matches[0].Groups[1].Value
$work = (New-Item -ItemType Directory -Path "$build/verify-$version-$([guid]::NewGuid())").FullName
Write-Host "Kontrolní soubory a protokoly v $work"

function Invoke-BitWaveReleaseTests([string]$Name, [string[]]$Cases) {
    $out = "$work/$Name-out.log"
    $err = "$work/$Name-err.log"
    $proc = Start-Process -FilePath $tests -WindowStyle Hidden -PassThru -RedirectStandardOutput $out -RedirectStandardError $err -ArgumentList ($Cases + @('--ignored','--exact','--nocapture','--test-threads=1'))
    if (!$proc.WaitForExit(300000)) {
        $proc.Kill()
        throw "Vypršel čas testu $Name"
    }
    $proc.WaitForExit()
    Get-Content -LiteralPath $out | Out-Host
    $expected = "test result: ok. $($Cases.Count) passed; 0 failed;"
    if ($proc.ExitCode -ne 0 -or !(Select-String -LiteralPath $out -SimpleMatch $expected -Quiet)) {
        Get-Content -LiteralPath $err | Out-Host
        throw "Selhala kontrola $Name"
    }
}

function Get-BitWaveEntryHash($Entry) {
    $stream = $Entry.Open()
    try { (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
    finally { $stream.Dispose() }
}

# The updater has already checked the signature and metadata before this comparison.
function Assert-BitWavePortable([string]$Update) {
    $package = "$root/Ozvena-$version-full.nupkg"
    $stream = [IO.File]::OpenRead($Update)
    try {
        $stream.Position = 64
        $length = [byte[]]::new(4)
        if ($stream.Read($length, 0, 4) -ne 4) { throw 'Chybí délka hlavičky.' }
        $stream.Position = 68 + [BitConverter]::ToUInt32($length, 0)
        if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $package).Hash) {
            throw 'Balíček Velopack neodpovídá podepsané aktualizaci.'
        }
    } finally { $stream.Dispose() }

    $signed = [IO.Compression.ZipFile]::OpenRead($package)
    try {
        $portable = [IO.Compression.ZipFile]::OpenRead("$root/BitWave-Windows-x64.zip")
        try {
            $files = @{}
            foreach ($entry in $signed.Entries) {
                if (!$entry.FullName.StartsWith('lib/app/')) { continue }
                $file = $entry.FullName.Substring(8)
                $path = switch -CaseSensitive ($file) {
                    'Squirrel.exe' { 'Update.exe' }
                    'BitWave_ExecutionStub.exe' { 'BitWave.exe' }
                    default { "current/$file" }
                }
                $files.Add($path, (Get-BitWaveEntryHash $entry))
            }
            foreach ($file in 'BitWave.exe','Update.exe','current/BitWave.exe','current/media/ozmedia.dll') {
                if (!$files.ContainsKey($file)) { throw "Chybí $file" }
            }
            foreach ($file in 'BitWave.exe','media/ozmedia.dll') {
                if ((Get-FileHash -LiteralPath "$build/release/$file").Hash -ne $files["current/$file"]) {
                    throw "Místní sestavení neodpovídá vydání $file"
                }
            }
            $marker = $false
            foreach ($entry in $portable.Entries) {
                $path = $entry.FullName
                if ($path -ceq '.portable' -and !$marker -and $entry.Length -eq 0) {
                    $marker = $true
                    continue
                }
                if (!$files.ContainsKey($path) -or $files[$path] -ne (Get-BitWaveEntryHash $entry)) {
                    throw "Obsah přenosné verze nesouhlasí s vydáním $path"
                }
                $files.Remove($path)
            }
            if (!$marker -or $files.Count) { throw 'Neúplná přenosná verze.' }
        } finally { $portable.Dispose() }
    } finally { $signed.Dispose() }
}

$names = 'OZ_TEST_PREVIOUS','OZ_TEST_RELEASE','OZ_TEST_PORTABLE','OZ_TEST_CACHE','BITWAVE_VERIFY_EXE'
$before = @{}
foreach ($key in $names) { $before[$key] = [Environment]::GetEnvironmentVariable($key) }
try {
    $env:OZ_TEST_PREVIOUS = "$old/BitWave.bwupdate"
    $env:OZ_TEST_RELEASE = "$root/BitWave.bwupdate"
    $env:OZ_TEST_PORTABLE = "$work/previous"
    $env:OZ_TEST_CACHE = "$work/received.bwupdate"
    Expand-Archive -LiteralPath "$old/BitWave-Windows-x64.zip" -DestinationPath $env:OZ_TEST_PORTABLE
    Invoke-BitWaveReleaseTests 'signature' @('updates::tests::check_signed_release')
    if ((Get-FileHash -LiteralPath $env:OZ_TEST_RELEASE).Hash -ne (Get-FileHash -LiteralPath "$root/BitWave.ozupdate").Hash) {
        throw 'Kopie pro starší klienty se liší.'
    }
    Assert-BitWavePortable $env:OZ_TEST_RELEASE
    Invoke-BitWaveReleaseTests 'transfer' @('network_tests::transfer_signed_update')
    $env:BITWAVE_VERIFY_EXE = "$build/release/bitwave.exe"
    Invoke-BitWaveReleaseTests 'restore' @('net::archive::backup::tests::verify_release_restore')
    Write-Host "Ověření vydání BitWave $version dokončeno."
} finally {
    foreach ($key in $names) { [Environment]::SetEnvironmentVariable($key, $before[$key]) }
}

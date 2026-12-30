#requires -Version 7.2
# Local post-build check. Use the test executable built from this checkout.
param(
    [Parameter(Mandatory)][string]$Release,
    [string]$Previous,
    [string]$EngineTestBinary,
    [Parameter(Mandatory)][string]$TestBinary,
    [string]$Target = "$PSScriptRoot/../target"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Release).Path
$tests = (Resolve-Path -LiteralPath $TestBinary).Path
$build = (Resolve-Path -LiteralPath $Target).Path
& "$PSScriptRoot/../media/Verify-Kit.ps1" -Media "$build/release/media/BitWave.Media.dll"
if ((Get-FileHash -LiteralPath "$root/BitWave-FFmpeg.zip").Hash -cne
    (Get-FileHash -LiteralPath "$build/release/media/BitWave-FFmpeg.zip").Hash) {
    throw 'FFmpeg relinking kit differs from build'
}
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

$names='OZ_TEST_RELEASE','OZ_TEST_PREVIOUS','OZ_TEST_CACHE','BITWAVE_VERIFY_EXE','LOCALAPPDATA'
$before=@{}
foreach($key in $names){$before[$key]=[Environment]::GetEnvironmentVariable($key)}
try {
    $env:LOCALAPPDATA=(New-Item -ItemType Directory -Path "$work/profile").FullName
    $env:OZ_TEST_RELEASE="$root/BitWave.bwupdate"
    $env:OZ_TEST_PREVIOUS=if($Previous){(Resolve-Path "$Previous/BitWave.bwupdate").Path}else{$null}
    $env:OZ_TEST_CACHE="$work/received.bwupdate"
    Invoke-BitWaveReleaseTests 'signature' @('updates::tests::check_signed_release')
# Verify the actual installer, including its launcher and the exact signed package.
$setup=[IO.File]::ReadAllBytes("$root/BitWave-win-Setup.exe")
$launcherLength=(Get-Item -LiteralPath "$build/release/bitwave-engine.exe").Length
$packageLength=(Get-Item -LiteralPath "$root/BitWave.bwupdate").Length
if ($setup.Length -ne $launcherLength + $packageLength + 48 -or
    [Text.Encoding]::ASCII.GetString($setup,$setup.Length-8,8) -cne 'BUESET02' -or
    [BitConverter]::ToInt64($setup,$setup.Length-48) -ne $packageLength) {throw 'Invalid installer footer'}
$hasher=[Security.Cryptography.SHA256]::Create()
try {
    $stub=[Convert]::ToHexString($hasher.ComputeHash($setup,0,$launcherLength))
    $embedded=[Convert]::ToHexString($hasher.ComputeHash($setup,$launcherLength,$packageLength))
    $footer=[Convert]::ToHexString($setup,$setup.Length-40,32)
    if ($stub -cne (Get-FileHash "$build/release/bitwave-engine.exe").Hash -or
        $embedded -cne $footer -or $embedded -cne (Get-FileHash "$root/BitWave.bwupdate").Hash) {
        throw 'Installer differs from verified release'
    }
} finally { $hasher.Dispose() }
$portable=[IO.Compression.ZipFile]::OpenRead("$root/BitWave-Windows-x64.zip")
try {
    $files=@('BitWave.exe','README.md','media/BitWave.Media.dll','media/CPAL-LICENSE.txt',
        'media/NOTICE.md','media/SpeexDSP-LICENSE.txt','media/nnnoiseless-COPYING.txt')
    $expected=@('BitWave.exe','current.json','BitWave.bwkeys','versions/') + @($files | ForEach-Object { "current/$_" })
    if (Compare-Object -CaseSensitive $expected @($portable.Entries.FullName)) {throw 'Unexpected portable files'}
    if ((Get-BitWaveEntryHash $portable.GetEntry('current/README.md')) -cne
        (Get-FileHash -LiteralPath "$PSScriptRoot/../README.md").Hash) {
        throw 'Portable README differs from this checkout'
    }
    if ((Get-BitWaveEntryHash $portable.GetEntry("current/media/NOTICE.md")) -cne
        (Get-FileHash -LiteralPath "$build/release/media/NOTICE.md").Hash) {
        throw 'Portable FFmpeg notice mismatch'
    }
    if ((Get-BitWaveEntryHash $portable.GetEntry('BitWave.bwkeys')) -cne (Get-FileHash "$root/BitWave.bwkeys").Hash) {
        throw 'Key document mismatch'
    }
    $manifest=[IO.StreamReader]::new($portable.GetEntry('current.json').Open())
    try { $state=$manifest.ReadToEnd() | ConvertFrom-Json } finally { $manifest.Dispose() }
    if ($state.layout -cne 'current' -or $state.current.version -cne $version -or $state.highest -cne $version -or $state.trial -or $state.previous -or
        $state.current.app -ne (Get-FileHash "$build/release/bitwave.exe").Hash -or
        $state.current.media -ne (Get-FileHash "$build/release/media/BitWave.Media.dll").Hash) {throw 'Invalid initial installation state'}
    $launcher=$portable.GetEntry("BitWave.exe")
    if (!$launcher -or (Get-BitWaveEntryHash $launcher) -ne (Get-FileHash "$build/release/bitwave-engine.exe").Hash){throw 'Launcher mismatch'}
    $file=[IO.File]::OpenRead("$root/BitWave.bwupdate")
    try{
        $reader=[IO.BinaryReader]::new($file)
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(8)) -cne "BUE2HYB`0") {throw 'Expected BUE2 magic'}
        $size=$reader.ReadUInt32()
        if ($size -gt 2MB) {throw 'Expected BUE header'}
        $meta=[Text.Encoding]::UTF8.GetString($reader.ReadBytes($size)) | ConvertFrom-Json
        if ($meta.version -ne $version -or $meta.format -ne 'BitWave/2'){throw 'Unexpected BUE version'}
        $doc=Get-Content -Raw -LiteralPath "$root/BitWave.bwkeys" | ConvertFrom-Json
        if (($doc | ConvertTo-Json -Compress -Depth 20) -cne ($meta.chain | ConvertTo-Json -Compress -Depth 20)) {
            throw 'Key document differs from signed chain'
        }
        $file.Position+=64+3309
        $data=[IO.MemoryStream]::new()
        $file.CopyTo($data)
        $data.Position=0
        $zip=[IO.Compression.ZipArchive]::new($data,[IO.Compression.ZipArchiveMode]::Read)
        try{
            if(Compare-Object -CaseSensitive $files @($zip.Entries.FullName)){throw 'Unexpected update files'}
            foreach ($entry in $zip.Entries) {
                $name=$entry.FullName
                $match=$portable.GetEntry("current/$name")
                if(!$match -or (Get-BitWaveEntryHash $match) -ne (Get-BitWaveEntryHash $entry)){throw "Mismatched file $name"}
            }
            foreach ($path in 'BitWave.exe','media/BitWave.Media.dll'){
                if ((Get-BitWaveEntryHash $zip.GetEntry($path)) -ne (Get-FileHash "$build/release/$path").Hash){throw "Build mismatch $path"}
            }
        }finally{$zip.Dispose();$data.Dispose()}
    }finally{$file.Dispose()}
}finally{$portable.Dispose()}
    if ($EngineTestBinary) {
        $clientTests=$tests
        try {
            $tests=(Resolve-Path -LiteralPath $EngineTestBinary).Path
            Invoke-BitWaveReleaseTests 'transition' @('tests::setup_release_transition_and_repair')
        } finally { $tests=$clientTests }
    }
    Invoke-BitWaveReleaseTests 'transfer' @('network_tests::transfer_signed_update')
    [IO.Compression.ZipFile]::ExtractToDirectory("$root/BitWave-Windows-x64.zip","$work/portable")
    $env:BITWAVE_VERIFY_EXE="$work/portable/BitWave.exe"
    Invoke-BitWaveReleaseTests 'restore' @('net::archive::backup::tests::verify_release_restore')
    Write-Host "Ověření vydání BitWave $version dokončeno."
} finally {
    foreach ($key in $names) { [Environment]::SetEnvironmentVariable($key, $before[$key]) }
}

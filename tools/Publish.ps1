#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$PrivateKey,
    [Parameter(Mandatory)][string]$KeyPolicy,
    [string]$LegacyPrivateKey,
    [Parameter(Mandatory)][string]$Target,
    [Parameter(Mandatory)][string]$Releases,
    [string]$Vpk='vpk',
    [switch]$LegacyBridge
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/..").Path
$version=(Select-String '^version = "([^"]+)"' "$root/Cargo.toml").Matches[0].Groups[1].Value
$targetDir=(Resolve-Path -LiteralPath $Target).Path
$out=(New-Item -ItemType Directory -Path $Releases).FullName
$stage=(New-Item -ItemType Directory -Path (Join-Path $targetDir ("stage-"+[guid]::NewGuid()))).FullName
$app=(New-Item -ItemType Directory -Path "$stage/versions/$version").FullName
$media=(New-Item -ItemType Directory -Path "$app/media").FullName
Copy-Item -LiteralPath "$targetDir/release/bitwave-engine.exe" -Destination "$stage/BitWave.exe"
Copy-Item -LiteralPath "$targetDir/release/bitwave.exe" -Destination "$app/BitWave.exe"
foreach ($path in "$stage/BitWave.exe","$app/BitWave.exe") {
    if ((Get-Item -LiteralPath $path).VersionInfo.ProductVersion -cne $version) { throw 'Build version mismatch.' }
}
$klipy = Start-Process -FilePath "$app/BitWave.exe" -ArgumentList '--verify-klipy' -WindowStyle Hidden -PassThru
if (!$klipy.WaitForExit(15000)) { throw 'Vypršel čas kontroly KLIPY. Ověř verzi klienta.' }
if ($klipy.ExitCode -ne 0) { throw 'Kontrola KLIPY selhala. Ověř aplikační klíč a sestav klienta znovu.' }
Copy-Item -LiteralPath "$root/README.md" -Destination $app
Copy-Item -LiteralPath "$targetDir/release/media/BitWave.Media.dll" -Destination $media
Copy-Item -LiteralPath "$root/vendor/speexdsp/COPYING" -Destination "$media/SpeexDSP-LICENSE.txt"
Copy-Item -LiteralPath "$root/vendor/cpal/LICENSE" -Destination "$media/CPAL-LICENSE.txt"
Copy-Item -LiteralPath "$root/docs/nnnoiseless-COPYING.txt","$root/media/NOTICE.md" -Destination $media
$slot=@{version=$version;app=(Get-FileHash "$app/BitWave.exe").Hash;media=(Get-FileHash "$media/BitWave.Media.dll").Hash}
@{current=$slot;previous=$null;trial=$false;highest=$version} | ConvertTo-Json -Compress | Set-Content "$stage/current.json" -Encoding utf8NoBOM

$payload="$out/BitWave-payload.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($app,$payload)
$signer="$targetDir/release/bitwave-publisher.exe"
$anchor="$root/src/bue_roots.json"
Copy-Item -LiteralPath $KeyPolicy -Destination "$stage/BitWave.bwkeys"
& $signer sign $anchor "$stage/BitWave.bwkeys" $PrivateKey $version $payload "$out/BitWave.bwupdate"
if($LASTEXITCODE){throw 'Hybrid signing failed.'}
Copy-Item -LiteralPath "$stage/BitWave.bwkeys" -Destination $out
[IO.Compression.ZipFile]::CreateFromDirectory($stage,"$out/BitWave-Windows-x64.zip")
$bytes=[IO.File]::ReadAllBytes("$out/BitWave.bwupdate")
if($bytes.Length -gt 154MB){throw 'Payload exceeds the installation limit.'}
$setup=[IO.File]::Open("$out/BitWave-win-Setup.exe",[IO.FileMode]::CreateNew)
try{
    $setup.Write([IO.File]::ReadAllBytes("$stage/BitWave.exe"))
    $setup.Write($bytes)
    $setup.Write([BitConverter]::GetBytes([long]$bytes.Length))
    $setup.Write([Security.Cryptography.SHA256]::HashData($bytes))
    $setup.Write([Text.Encoding]::ASCII.GetBytes('BUESET02'))
    $setup.Flush($true)
}finally{$setup.Dispose()}
if($LegacyBridge){
    if(!$LegacyPrivateKey){throw 'A signed transition requires the publisher key.'}
    $bridge=(New-Item -ItemType Directory -Path "$out/legacy").FullName
    & $Vpk pack --packId Ozvena --packVersion $version --packDir $stage --mainExe BitWave.exe --packTitle 'BitWave' --icon "$root/src/BitWave.ico" --packAuthors 'BitWave' --outputDir $bridge --runtime win-x64
    if($LASTEXITCODE){throw 'Velopack bridge failed.'}
    & "$PSScriptRoot/Sign-Release.ps1" -PrivateKey $LegacyPrivateKey -Releases $bridge -Version $version
    Copy-Item -LiteralPath "$bridge/BitWave.bwupdate" -Destination "$bridge/BitWave.ozupdate"
}

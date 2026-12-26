#requires -Version 7.2
param(
    [Parameter(Mandatory)][string]$PrivateKey,
    [Parameter(Mandatory)][string]$Target,
    [Parameter(Mandatory)][string]$Releases,
    [string]$Vpk='vpk'
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/..").Path
$version=(Select-String '^version = "([^"]+)"' "$root/Cargo.toml").Matches[0].Groups[1].Value
$targetDir=(Resolve-Path -LiteralPath $Target).Path
$out=(New-Item -ItemType Directory -Force -Path $Releases).FullName
$stage=(New-Item -ItemType Directory -Path (Join-Path $targetDir ("stage-"+[guid]::NewGuid()))).FullName
$media=(New-Item -ItemType Directory -Path "$stage/media").FullName
Copy-Item -LiteralPath "$targetDir/release/bitwave.exe" -Destination "$stage/BitWave.exe"
Copy-Item -LiteralPath "$root/README.md" -Destination $stage
Copy-Item -LiteralPath "$targetDir/release/media/ozmedia.dll" -Destination $media
Copy-Item -LiteralPath "$root/vendor/speexdsp/COPYING" -Destination "$media/SpeexDSP-LICENSE.txt"
Copy-Item -LiteralPath "$root/vendor/cpal/LICENSE" -Destination "$media/CPAL-LICENSE.txt"
Copy-Item -LiteralPath "$root/docs/nnnoiseless-COPYING.txt" -Destination $media
Copy-Item -LiteralPath "$root/media/NOTICE.md" -Destination $media
& $Vpk pack --packId Ozvena --packVersion $version --packDir $stage --mainExe BitWave.exe --packTitle 'BitWave' --icon "$root/src/BitWave.ico" --packAuthors 'BitWave' --outputDir $out --runtime win-x64
if($LASTEXITCODE){throw 'Velopack failed.'}
& "$PSScriptRoot/Sign-Release.ps1" -PrivateKey $PrivateKey -Releases $out -Version $version

# Keep the original Velopack package identity for upgrades.
Copy-Item -LiteralPath "$out/Ozvena-win-Setup.exe" -Destination "$out/BitWave-win-Setup.exe"
Copy-Item -LiteralPath "$out/Ozvena-win-Portable.zip" -Destination "$out/BitWave-Windows-x64.zip"
# Clients through 0.54.0 only accept .ozupdate on drop. Sign once.
Copy-Item -LiteralPath "$out/BitWave.bwupdate" -Destination "$out/BitWave.ozupdate"

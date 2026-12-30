#requires -Version 7.2
using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates
using namespace System.Drawing

[CmdletBinding(DefaultParameterSetName='Preview')]
param(
    [Parameter(Mandatory, ParameterSetName='Preview')][switch]$Preview,
    [Parameter(Mandatory, ParameterSetName='Store')][string]$IdentityFile,
    [Parameter(Mandatory)][string]$Output,
    [string]$Media = "$PSScriptRoot/../target/release/media/BitWave.Media.dll"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/..").Path
$target = Join-Path $root 'target/store-build'
$mediaFile = (Resolve-Path -LiteralPath $Media).Path
& "$root/media/Verify-Kit.ps1" -Media $mediaFile
$mediaFolder = Split-Path -LiteralPath $mediaFile
$sdk = Get-ChildItem (Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin/*/x64/makeappx.exe') |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$sdk) { throw 'Windows SDK with MakeAppx.exe is required.' }
$makeappx = $sdk.FullName
$signTool = Join-Path $sdk.DirectoryName 'signtool.exe'
if (Test-Path -LiteralPath $Output) { throw 'Use a new output directory.' }
if ($PSCmdlet.ParameterSetName -eq 'Preview' -and !$Preview) { throw 'Specify -Preview or -IdentityFile.' }

[xml]$manifest = Get-Content -LiteralPath "$PSScriptRoot/msix/AppxManifest.xml" -Raw
$identity = $manifest.Package.Identity
if (!$Preview) {
    $id = Get-Content -LiteralPath $IdentityFile -Raw | ConvertFrom-Json
    foreach ($key in 'Name','Publisher','PublisherDisplayName','DisplayName') {
        if ($id.$key -isnot [string] -or [string]::IsNullOrWhiteSpace($id.$key) -or $id.$key -ne $id.$key.Trim()) {
            throw "Missing or invalid Product identity value $key"
        }
    }
    if ($id.Name -notmatch '^[A-Za-z0-9.-]{3,50}$' -or $id.Publisher -notmatch '^CN=.+' -or
        $id.Name -eq $identity.Name -or $id.Publisher -eq $identity.Publisher) {
        throw 'Use the actual Name and Publisher from Partner Center, not the local preview identity.'
    }
    $identity.Name = $id.Name
    $identity.Publisher = $id.Publisher
    $manifest.Package.Properties.DisplayName = $id.DisplayName
    $manifest.Package.Properties.PublisherDisplayName = $id.PublisherDisplayName
    $manifest.Package.Applications.Application.VisualElements.DisplayName = $id.DisplayName
    $manifest.Package.Applications.Application.Extensions.Extension.StartupTask.DisplayName = $id.DisplayName
}
$version = (Select-String '^version = "([^"]+)"' "$root/Cargo.toml").Matches[0].Groups[1].Value
$v = [Version]$version
if ($v.Major -ge 65535 -or $v.Minor -gt 65535 -or $v.Build -gt 65535 -or $v.Build -lt 0 -or $v.Revision -ne -1) {
    throw 'Expected a three-part Cargo version in MSIX range.'
}
# Major must be positive, revision is reserved for the Store.
$identity.Version = "$($v.Major + 1).$($v.Minor).$($v.Build).0"
$channel = if ($Preview) { 'Test' } else { 'Store' }
$baseName = "BitWave-$channel-$version-x64"
Push-Location $root
try {
    & cargo build --release --locked --offline --target-dir $target --bin bitwave --features microsoft-store
    if ($LASTEXITCODE) { throw 'MSIX build failed.' }
} finally { Pop-Location }

$work = (New-Item -ItemType Directory -Path "$target/package-$([guid]::NewGuid())").FullName
$stage = (New-Item -ItemType Directory -Path "$work/stage").FullName
$assets = (New-Item -ItemType Directory -Path "$stage/Assets").FullName
$bridge = (New-Item -ItemType Directory -Path "$stage/media").FullName
$manifest.Save("$stage/AppxManifest.xml")
Copy-Item -LiteralPath "$target/release/bitwave.exe" -Destination "$stage/BitWave.exe"
if ((Get-Item "$stage/BitWave.exe").VersionInfo.ProductVersion -cne $version) { throw 'Build version mismatch.' }
Copy-Item -LiteralPath $mediaFile -Destination "$bridge/BitWave.Media.dll"
Copy-Item -LiteralPath "$root/vendor/speexdsp/COPYING" -Destination "$bridge/SpeexDSP-LICENSE.txt"
Copy-Item -LiteralPath "$root/vendor/cpal/LICENSE" -Destination "$bridge/CPAL-LICENSE.txt"
Copy-Item -LiteralPath "$root/docs/nnnoiseless-COPYING.txt","$mediaFolder/NOTICE.md","$mediaFolder/BitWave-FFmpeg.zip" -Destination $bridge

# Render the existing application icon at the exact sizes used by the shell.
$ico = [Icon]::new("$root/src/BitWave.ico", 256, 256)
$original = $ico.ToBitmap()
try {
    foreach ($item in @(@('StoreLogo',50),@('Square44x44Logo',44),@('Square150x150Logo',150))) {
        $size = $item[1]
        $image = [Bitmap]::new($size,$size)
        $graphics = [Graphics]::FromImage($image)
        try {
            $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.DrawImage($original, 0, 0, $size, $size)
            $image.Save("$assets/$($item[0]).png", [System.Drawing.Imaging.ImageFormat]::Png)
        } finally { $graphics.Dispose(); $image.Dispose() }
    }
} finally { $original.Dispose(); $ico.Dispose() }

$package = "$work/$baseName.msix"
& $makeappx pack /d $stage /p $package /h SHA256 /no
if ($LASTEXITCODE) { throw 'MSIX validation or packing failed.' }

if ($Preview) {
    # A disposable, non-CA certificate. Neither the key nor the certificate is
    # installed into any personal or trusted Windows certificate store.
    $rsa = [RSA]::Create(3072)
    $pfx = Join-Path $work 'ephemeral-test-key.pfx'
    $public = "$work/$baseName.cer"
    try {
        $request = [CertificateRequest]::new([string]$identity.Publisher, $rsa, [HashAlgorithmName]::SHA256, [RSASignaturePadding]::Pkcs1)
        $usage = [OidCollection]::new()
        [void]$usage.Add([Oid]::new('1.3.6.1.5.5.7.3.3'))
        $request.CertificateExtensions.Add([X509EnhancedKeyUsageExtension]::new($usage,$true))
        $request.CertificateExtensions.Add([X509KeyUsageExtension]::new([X509KeyUsageFlags]::DigitalSignature,$true))
        $request.CertificateExtensions.Add([X509BasicConstraintsExtension]::new($false,$false,0,$true))
        $now = [DateTimeOffset]::UtcNow
        $certificate = $request.CreateSelfSigned($now.AddMinutes(-5), $now.AddDays(30))
        $secret = [Convert]::ToHexString([RandomNumberGenerator]::GetBytes(32))
        [IO.File]::WriteAllBytes($public, $certificate.Export([X509ContentType]::Cert))
        [IO.File]::WriteAllBytes($pfx, $certificate.Export([X509ContentType]::Pfx, $secret))
        & $signTool sign /fd SHA256 /f $pfx /p $secret $package
        if ($LASTEXITCODE) { throw 'Preview signing failed.' }
    } finally {
        if (Test-Path -LiteralPath $pfx) { Remove-Item -LiteralPath $pfx -Force }
        $secret = $null
        if ($certificate) { $certificate.Dispose() }
        $rsa.Dispose()
    }
}

# Check the actual package before making it available for distribution.
$unpacked = Join-Path $work 'unpacked'
& $makeappx unpack /p $package /d $unpacked /no
if ($LASTEXITCODE) { throw 'MSIX unpack failed.' }
$expected = @(Get-ChildItem -LiteralPath $stage -Recurse -File | ForEach-Object {
    [IO.Path]::GetRelativePath($stage, $_.FullName).Replace('\','/')
})
$zip = [IO.Compression.ZipFile]::OpenRead($package)
try {
    $metadata = @('AppxBlockMap.xml', '[Content_Types].xml')
    if ($Preview) { $metadata += 'AppxSignature.p7x','AppxMetadata/CodeIntegrity.cat' }
    $entries = @($zip.Entries | ForEach-Object { $_.FullName.Replace('\','/') })
    $diff = Compare-Object -CaseSensitive ($expected + $metadata) $entries
    if ($diff) { throw "Unexpected MSIX contents $($diff.InputObject -join ', ')" }
    if ($Preview) {
        $stream = $zip.GetEntry('AppxSignature.p7x').Open()
        $memory = [IO.MemoryStream]::new()
        try {
            $stream.CopyTo($memory)
            $bytes = $memory.ToArray()
            if ([Text.Encoding]::ASCII.GetString($bytes,0,4) -cne 'PKCX') { throw 'Missing MSIX signature.' }
            $cms = [System.Security.Cryptography.Pkcs.SignedCms]::new()
            $cms.Decode([byte[]]$bytes[4..($bytes.Length-1)])
            # Verify cryptographic integrity only. Test trust is never asserted.
            $cms.CheckSignature($true)
            if ($cms.SignerInfos.Count -ne 1 -or $cms.SignerInfos[0].Certificate.Subject -cne $identity.Publisher -or
                $cms.SignerInfos[0].Certificate.GetCertHashString([HashAlgorithmName]::SHA256) -cne (Get-FileHash -LiteralPath $public).Hash) {
                throw 'Unexpected test signer.'
            }
        } finally { $memory.Dispose(); $stream.Dispose() }
    }
} finally { $zip.Dispose() }
foreach ($name in $expected) {
    if ((Get-FileHash -LiteralPath "$stage/$name").Hash -cne (Get-FileHash -LiteralPath "$unpacked/$name").Hash) {
        throw "Unpacked MSIX payload differs from the original build ($name)."
    }
}
$check = Start-Process -FilePath "$unpacked/BitWave.exe" -WindowStyle Hidden -PassThru -ArgumentList '--verify-msix'
if (!$check.WaitForExit(30000) -or $check.ExitCode -ne 0) { throw 'Store client or media bridge verification failed.' }
$out = (New-Item -ItemType Directory -Path $Output).FullName
$files = @($package)
if ($Preview) { $files += $public }
$lines = foreach ($file in $files) {
    $name = Split-Path $file -Leaf
    Copy-Item -LiteralPath $file -Destination $out
    $digest = (Get-FileHash -LiteralPath "$out/$name").Hash
    if ($digest -cne (Get-FileHash -LiteralPath $file).Hash) { throw 'Output hash mismatch.' }
    "$($digest.ToLowerInvariant())  $name"
}
$lines | Set-Content -LiteralPath "$out/SHA256SUMS.txt" -Encoding ascii
Write-Host "Verified $channel MSIX $($identity.Version) in $out"

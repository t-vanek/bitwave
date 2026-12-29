#requires -Version 7.2
param([Parameter(Mandatory)][string]$PrivateKey,[Parameter(Mandatory)][string]$Releases,[Parameter(Mandatory)][string]$Version)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $Releases).Path
# Only the pre-BUE Velopack transition is signed by this script.
$feed=Get-Content -LiteralPath (Join-Path $root 'releases.win.json') -Raw | ConvertFrom-Json
$assets=@($feed.Assets | Where-Object { $_.Version -eq $Version -and $_.Type -eq 'Full' -and $_.PackageId -eq 'Ozvena' })
if ($assets.Count -ne 1 -or $assets[0].FileName -cne "Ozvena-$Version-full.nupkg"){throw 'Expected one full BitWave release.'}
$pkg=Join-Path $root $assets[0].FileName
if ((Get-FileHash -LiteralPath $pkg -Algorithm SHA256).Hash -ne $assets[0].SHA256){throw 'Package mismatch.'}
$header=[Text.Encoding]::UTF8.GetBytes((@{Assets=$assets} | ConvertTo-Json -Compress -Depth 10))
$issuer=[Security.Cryptography.ECDsa]::Create()
try{
    $sealed=[IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $PrivateKey).Path)
    $secret=[Security.Cryptography.ProtectedData]::Unprotect($sealed,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
    $read=0
    $issuer.ImportPkcs8PrivateKey($secret,[ref]$read)
    [Array]::Clear($secret)
    $q=$issuer.ExportParameters($false).Q
    $expected=[IO.File]::ReadAllBytes((Join-Path $PSScriptRoot '../src/publisher.bin'))
    if ([Convert]::ToBase64String([byte[]](@(4)+$q.X+$q.Y)) -cne [Convert]::ToBase64String($expected)){throw 'Publisher key mismatch.'}
    $file=Join-Path $root 'BitWave.bwupdate'
    $output=[IO.File]::Open($file,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite)
    try{
        $output.Position=64
        $output.Write([BitConverter]::GetBytes([int]$header.Length))
        $output.Write($header)
        $inputFile=[IO.File]::OpenRead($pkg)
        try{$inputFile.CopyTo($output)}finally{$inputFile.Dispose()}
        if ($output.Length -gt 160MB){throw 'Release exceeds the peer download limit.'}
        $output.Position=64
        $sig=$issuer.SignData($output,[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation)
        $output.Position=0
        $output.Write($sig)
    }finally{$output.Dispose()}
}finally{$issuer.Dispose()}

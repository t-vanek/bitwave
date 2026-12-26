#requires -Version 7.2
param([Parameter(Mandatory)][string]$PrivateKey)
$ErrorActionPreference='Stop'
$public=Join-Path $PSScriptRoot '../src/publisher.bin'
if ((Test-Path -LiteralPath $PrivateKey) -or (Test-Path -LiteralPath $public)) {throw 'Publisher already initialized. Refusing to overwrite an existing key.'}
$issuer=[Security.Cryptography.ECDsa]::Create([Security.Cryptography.ECCurve+NamedCurves]::nistP256)
try {
    $secret=$issuer.ExportPkcs8PrivateKey()
    $sealed=[Security.Cryptography.ProtectedData]::Protect($secret,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
    [Array]::Clear($secret)
    $q=$issuer.ExportParameters($false).Q
    [IO.File]::WriteAllBytes([IO.Path]::GetFullPath($PrivateKey),$sealed)
    [IO.File]::WriteAllBytes($public,[byte[]](@(4)+$q.X+$q.Y))
} finally {$issuer.Dispose()}

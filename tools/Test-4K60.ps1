#requires -Version 7.2
# Runs only the local synthetic 4K tests. Do not mix results from different
# binaries or load the media DLL from a different build.
param(
    [Parameter(Mandatory)][string]$TestBinary,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateSet('h264','hevc','av1')][string[]]$Codecs = @('h264','hevc','av1'),
    [ValidateRange(0, 2147483647)][int]$AdapterIndex,
    [switch]$RequireStable
)
$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $TestBinary
$dll = Get-Item -LiteralPath (Join-Path $exe.DirectoryName 'media/BitWave.Media.dll')
$dir = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$report = $env:BITWAVE_TEST_REPORT
$stack = $env:RUST_MIN_STACK
$previousAdapter = $env:BITWAVE_TEST_ADAPTER
$selected = $PSBoundParameters.ContainsKey('AdapterIndex')
$verified = $null
$failed = @()
$rows = @()
try {
    $env:RUST_MIN_STACK = '16777216'
    $env:BITWAVE_TEST_ADAPTER = if ($selected) { "$AdapterIndex" } else { $null }
    foreach ($codec in $Codecs) {
        $name = "av1::benchmark::tests::hardware_${codec}_minute"
        $base = Join-Path $dir $codec
        $env:BITWAVE_TEST_REPORT = "$base.json"
        if (Test-Path -LiteralPath "$base.json") { throw "Choose a new report directory. Already exists: $base.json" }
        $proc = Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -WindowStyle Hidden -Wait -PassThru `
            -ArgumentList "$name --exact --ignored --nocapture --test-threads=1" `
            -RedirectStandardOutput "$base.log" -RedirectStandardError "$base.err"
        Get-Content -LiteralPath "$base.log"
        if ($selected) {
            $log = Get-Content -LiteralPath "$base.log" -Raw
            $luid = [regex]::Match($log, 'LUID ([0-9A-F]{8}:[0-9A-F]{8})').Groups[1].Value
            $driver = [regex]::Match($log, 'Ovladač DXGI · ([0-9.]+)').Groups[1].Value
            if (!$luid -or ($verified -and $verified -ne "$luid/$driver")) {
                throw 'Requested GPU unavailable or adapter/driver changed during benchmark. Results cannot be combined.'
            }
            $verified = "$luid/$driver"
        }
        if ($proc.ExitCode -ne 0 -or !(Test-Path -LiteralPath "$base.json")) {
            $failed += $codec
            continue
        }
        $data = Get-Content -LiteralPath "$base.json" -Raw | ConvertFrom-Json
        $expected = if ($codec -eq 'h264') { 'Sdr8' } else { 'Sdr8,Hdr10' }
        if ($data.status -ne 'finished' -or $data.codec -ne $codec -or
            $data.target_fps -ne 60 -or $data.measurement_seconds_per_mode -ne 60 -or
            ($data.runs.color -join ',') -ne $expected) {
            $failed += $codec
            continue
        }
        foreach ($run in $data.runs) {
            $s = $run.scores
            $steady = $s.submitted -eq 3600 -and $s.decoded -eq 3600 -and
                $s.seconds.Count -eq 60 -and $s.min_fps -eq 60 -and $s.max_fps -eq 60 -and
                $s.gaps_over_25_ms -eq 0
            $rows += [pscustomobject]@{
                AdapterLuid=$(if ($selected) { $luid }); Driver=$(if ($selected) { $driver })
                Codec=$data.codec; Color=$run.color; Submitted=$s.submitted; Decoded=$s.decoded
                FPS=[Math]::Round($s.fps, 3); MinFPS=$s.min_fps; MaxFPS=$s.max_fps
                LatencyP95Ms=$s.latency_p95_ms; GapP99Ms=$s.interval_p99_ms
                MaxGapMs=$s.interval_max_ms; GapsOver25Ms=$s.gaps_over_25_ms; Stable=$steady
            }
        }
    }
    $rows | Export-Csv -LiteralPath (Join-Path $dir 'summary.csv')
    Get-FileHash -LiteralPath $exe.FullName,$dll.FullName | Select-Object Hash,Path |
        Export-Csv -LiteralPath (Join-Path $dir 'build.csv')
    $rows | Format-Table Codec,Color,FPS,MinFPS,MaxFPS,GapsOver25Ms,Stable
    if ($failed) { throw "Incomplete tests: $failed" }
    if ($RequireStable -and ($rows.Stable -contains $false)) { throw '4K60 stability target missed' }
} finally {
    $env:BITWAVE_TEST_REPORT = $report
    $env:RUST_MIN_STACK = $stack
    $env:BITWAVE_TEST_ADAPTER = $previousAdapter
}

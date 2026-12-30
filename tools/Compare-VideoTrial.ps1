#requires -Version 7.2
# Local, read-only comparison. Inputs are never uploaded.
param([Parameter(Mandatory)][string]$Sender, [Parameter(Mandatory)][string]$Viewer)
$ErrorActionPreference = 'Stop'
function Measure-BitWaveStream([string]$Path, [string]$Role) {
    $rows = @(Import-Csv -LiteralPath $Path -Delimiter ',')
    if (!$rows.Count -or $rows.Count -gt 1800) {throw "Neplatná délka záznamu $Role"}
    $names = 'second','duration_ms','frames','bytes','max_gap_us','gaps_ge_250ms','width','height','target_kbps','max_pipeline_us','rtt_ms','peak_paced_ticks','economy_viewers','peak_video_upload_kbps','terminal_silence_ms'
    if (($rows[0].PSObject.Properties.Name -join ',') -ne ($names -join ',')) {throw "Neznámý formát CSV $Role"}
    $ms = $frames = $bytes = $stalls = $peak = $blank = $uhd = 0L
    for ($i=0; $i -lt $rows.Count; $i++){
        $r = $rows[$i]
        foreach ($field in $names) {
            if ($field -eq 'rtt_ms' -and !$r.$field) {continue}
            if ($r.$field -notmatch '^[0-9]{1,14}$') {throw "Neplatné číslo $Role $field"}
        }
        if ([long]$r.second -ne $i -or [long]$r.duration_ms -gt 1000 -or ($i -lt $rows.Count-1 -and $r.duration_ms -ne '1000')) {
            throw "Neplatná časová osa $Role"
        }
        $ms += [long]$r.duration_ms
        $frames += [long]$r.frames
        $bytes += [long]$r.bytes
        $stalls += [long]$r.gaps_ge_250ms
        $peak = [Math]::Max([long]$peak, [long]$r.max_gap_us)
        if ($r.frames -eq '0') {$blank += [long]$r.duration_ms}
        if ($r.width -eq '3840' -and $r.height -eq '2160') {$uhd += [long]$r.duration_ms}
    }
    if ($ms -le 0) {throw "Prázdné měření $Role"}
    [pscustomobject]@{
        Role = $Role
        Seconds = $ms/1000
        Complete30min = ($ms -eq 1800000)
        FPS = [Math]::Round($frames*1000.0/$ms,2)
        Mbps = [Math]::Round($bytes*0.008/$ms,3)
        PeakVideoUploadMbps = ($rows | Measure-Object -Property peak_video_upload_kbps -Maximum).Maximum / 1000
        PeakGapMs = $peak/1000
        GapsAtLeast250ms = $stalls
        TerminalSilenceMs = [long]$rows[-1].terminal_silence_ms
        SecondsInEmptyBuckets = $blank/1000
        SecondsEndingInUHD = $uhd/1000
    }
}
Measure-BitWaveStream $Sender 'Odesílatel'
Measure-BitWaveStream $Viewer 'Divák'

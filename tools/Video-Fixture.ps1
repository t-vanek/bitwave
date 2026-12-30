#requires -Version 7.2
# Run from the project directory after building the release tests and media DLL.
# ./tools/Video-Fixture.ps1 -Uhd
# ./tools/Video-Fixture.ps1 -DeviceLoss
# ./tools/Video-Fixture.ps1 -Resize [-Hdr]
# ./tools/Video-Fixture.ps1
# ./tools/Video-Fixture.ps1 -Hdr -Strict60
# ./tools/Video-Fixture.ps1 -Strict60 -CpuWorkers 6
# Add -ProbeCapture for 30 seconds of WGC-only timing before the full pipeline.
param([switch]$Uhd,[switch]$Window,[switch]$Hdr,[switch]$Resize,[switch]$Strict60,[switch]$ProbeCapture,[switch]$DeviceLoss,
      [ValidateRange(0,8)][int]$CpuWorkers=0,
      [ValidateRange(0,3600)][int]$RunSeconds=0)
if($RunSeconds -and !$Window){throw 'Use -RunSeconds only with -Window.'}
if($CpuWorkers -gt [Math]::Max(1,[Math]::Floor([Environment]::ProcessorCount/2))){
    throw 'Use at most half the logical processors for this test.'
}
if($Resize -and ($Uhd -or $DeviceLoss -or $ProbeCapture -or $Strict60)){
    throw 'Resize requires the 1920x1080 fixture and can be combined with -Hdr.'
}
if(!$Resize -and ($Hdr -or $Strict60 -or $ProbeCapture -or $DeviceLoss)){$Uhd=$true}
$ErrorActionPreference='Stop'
if(!$Window){
    $test=if($Resize){'capture_resizing_window'}elseif($DeviceLoss){'hardware_av1_window_loss'}elseif($Uhd){'capture_uhd_window'}else{'capture_test_window_and_its_audio'}
    cargo test --release --locked --no-run
    if($LASTEXITCODE){throw 'Test build failed.'}
    $opts=@('-NoProfile','-STA','-File',('"' + $PSCommandPath + '"'),'-Window')
    $opts+=@('-CpuWorkers',"$CpuWorkers")
    if($Uhd){$opts+='-Uhd'}
    if($Strict60){$opts+='-Strict60'}
    $fixture=Start-Process -FilePath (Get-Process -Id $PID).Path -WindowStyle Hidden -ArgumentList $opts -PassThru
    $oldHdr=$env:OZ_TEST_HDR
    $oldStrict=$env:OZ_TEST_STRICT_60
    $oldProbe=$env:OZ_TEST_CAPTURE_PROBE
    $previous=$env:OZ_FIXTURE_PID
    $oldProfile=$env:LOCALAPPDATA
    $oldLoss=$env:BITWAVE_TEST_WINDOW_LOSS
    try {
        if ($DeviceLoss) {
            $profilePath=Join-Path $PSScriptRoot "../target/test-window-$([guid]::NewGuid())"
            $env:LOCALAPPDATA=(New-Item -ItemType Directory -Path $profilePath).FullName
            $env:BITWAVE_TEST_WINDOW_LOSS='1'
        }
        $env:OZ_TEST_HDR=if($Hdr){"1"}else{$null}
        $env:OZ_TEST_STRICT_60=if($Strict60){"1"}else{$null}
        $env:OZ_TEST_CAPTURE_PROBE=if($ProbeCapture){"1"}else{$null}
        $env:OZ_FIXTURE_PID=$fixture.Id
        Start-Sleep -Seconds 2
        cargo test --release --locked $test -- --ignored --nocapture
        if($LASTEXITCODE){throw 'Live test failed.'}
    } finally {
        $env:OZ_TEST_HDR=$oldHdr
        $env:OZ_TEST_STRICT_60=$oldStrict
        $env:OZ_TEST_CAPTURE_PROBE=$oldProbe
        $env:OZ_FIXTURE_PID=$previous
        $env:LOCALAPPDATA=$oldProfile
        $env:BITWAVE_TEST_WINDOW_LOSS=$oldLoss
        if (!$fixture.HasExited) { $fixture.CloseMainWindow() | Out-Null }
        $fixture.WaitForExit(20000) | Out-Null
    }
    return
}
Add-Type -AssemblyName System.Windows.Forms
$form=[Windows.Forms.Form]::new()
$form.Text="BitWave controlled media fixture"
$form.FormBorderStyle='None'
$width=if($Uhd){3840}else{1920}
$height=if($Uhd){2160}else{1080}
$form.MaximumSize=[Drawing.Size]::new($width,$height)
$form.ClientSize=[Drawing.Size]::new($width,$height)
$form.ShowInTaskbar=$true
$form.StartPosition='Manual'
$form.Location=[Drawing.Point]::new(80,80)
$form.BackColor=[Drawing.Color]::FromArgb(19,22,44)
$anim=[Windows.Forms.Label]::new()
$anim.Text="BitWave   |     Test přenosu AV1     ·     ${width} × ${height}"
$anim.Font=[Drawing.Font]::new("Segoe UI",25)
$anim.ForeColor=[Drawing.Color]::Aquamarine
$anim.AutoSize=$true
$form.Controls.Add($anim)
$audio=[System.IO.MemoryStream]::new()
$writer=[System.IO.BinaryWriter]::new($audio)
$writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
$writer.Write([int]192036)
$writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
$writer.Write([int]16)
$writer.Write([int16]1)
$writer.Write([int16]2)
$writer.Write([int]48000)
$writer.Write([int]192000)
$writer.Write([int16]4)
$writer.Write([int16]16)
$writer.Write([Text.Encoding]::ASCII.GetBytes('data'))
$writer.Write([int]192000)
$writer.Write([byte[]]::new(192000))
$audio.Position=0
$player=[Media.SoundPlayer]::new($audio)
if(!$RunSeconds){$player.PlayLooping()}
$watch=[Diagnostics.Stopwatch]::StartNew()
$form.Show()
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class WindowSize { [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd,IntPtr other,int x,int y,int w,int h,uint flags); }'
[WindowSize]::SetWindowPos($form.Handle,[IntPtr]::Zero,0,0,$width,$height,22) | Out-Null

# Keep the original coarse-clock workload for ordinary comparisons.
# For the strict test, animate the source with a local high-resolution timer.
# A late Sleep(4) alone can otherwise span an entire 60 Hz refresh.
$timer=$null
if($Strict60){
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class FixtureTimer {
    [DllImport("kernel32.dll", ExactSpelling=true, SetLastError=true)]
    static extern SafeWaitHandle CreateWaitableTimerExW(IntPtr attrs, IntPtr name, uint flags, uint access);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetWaitableTimer(SafeWaitHandle timer, ref long due, int period, IntPtr cb, IntPtr arg, bool resume);
    [DllImport("kernel32.dll")]
    static extern uint WaitForSingleObject(SafeWaitHandle timer, uint milliseconds);
    public static SafeWaitHandle Open() {
        const uint HighResolution = 2, Synchronize = 0x100000, ModifyState = 2;
        var timer = CreateWaitableTimerExW(IntPtr.Zero, IntPtr.Zero, HighResolution, Synchronize | ModifyState);
        if (timer.IsInvalid) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return timer;
    }
    public static void Pause(SafeWaitHandle timer) {
        long due = -40000; // relative 4 ms
        if (!SetWaitableTimer(timer, ref due, 0, IntPtr.Zero, IntPtr.Zero, false))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        if (WaitForSingleObject(timer, 1000) != 0) throw new TimeoutException("Fixture timer failed.");
    }
}
"@
    $timer=[FixtureTimer]::Open()
}
# Optional bounded compute load in the fixture, independent of the media process.
# Use the same workload with an unmodified test binary for comparisons.
$load=$null
if($CpuWorkers){
    Add-Type -TypeDefinition @"
using System;
using System.Threading;
public sealed class FixtureLoad : IDisposable {
    readonly CancellationTokenSource stop = new CancellationTokenSource();
    readonly Thread[] threads;
    public FixtureLoad(int count) {
        stop.CancelAfter(90000);
        threads = new Thread[count];
        for (int i = 0; i < count; ++i) {
            threads[i] = new Thread(Compute) { IsBackground = true };
            threads[i].Start();
        }
    }
    void Compute() {
        double value = 1;
        while (!stop.IsCancellationRequested) {
            for (int i = 0; i < 8192; ++i) value = Math.Sqrt(value + i);
        }
        GC.KeepAlive(value);
    }
    public void Dispose() {
        stop.Cancel();
        foreach (var t in threads) t.Join();
        stop.Dispose();
    }
}
"@
    $load=[FixtureLoad]::new($CpuWorkers)
}
Write-Output "CPU workers $CpuWorkers of $([Environment]::ProcessorCount), strict timer $Strict60"
$frames=0
$lastUpdate=0
$overBudget=0
$maxInterval=0
try {
    while($form.Visible -and $watch.Elapsed.TotalSeconds -lt $(if($RunSeconds){$RunSeconds}elseif($Uhd){90}else{45})){
      $anim.Location=[Drawing.Point]::new(340+[int](310*[Math]::Sin($watch.Elapsed.TotalSeconds*2)),350+[int](260*[Math]::Cos($watch.Elapsed.TotalSeconds*3)))
      $form.Update()
      [Windows.Forms.Application]::DoEvents()
      $now=$watch.Elapsed.TotalMilliseconds
      if ($frames -gt 0) {
          $interval=$now-$lastUpdate
          if ($interval -gt 1000/60) { $overBudget++ }
          if ($interval -gt $maxInterval) { $maxInterval=$interval }
      }
      $lastUpdate=$now
      $frames++
      if ($timer) { [FixtureTimer]::Pause($timer) }
      else { [System.Threading.Thread]::Sleep(4) }
    }
} finally {
    if ($load) { $load.Dispose() }
    if ($timer) { $timer.Dispose() }
}

Write-Output ("Fixture updates {0}, intervals above 16.67 ms {1}, maximum {2:F2} ms" -f $frames,$overBudget,$maxInterval)
$player.Stop()
$player.Dispose()

$form.Dispose()

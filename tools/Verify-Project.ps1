#requires -Version 7.2
[CmdletBinding()]
param(
    [ValidateSet('Changed','Full','Release')][string]$Scope = 'Changed',
    [switch]$PlanOnly,
    [string[]]$Paths,
    [string]$Release, [string]$Previous, [string]$TestBinary, [string]$EngineTestBinary
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
. "$PSScriptRoot/Project-Common.ps1"
if ($PSBoundParameters.ContainsKey('Paths') -and (!$PlanOnly -or $Scope -ne 'Changed')) {
    throw '-Paths slouží jen k simulaci s -Scope Changed -PlanOnly.'
}
if (($Release -or $TestBinary -or $EngineTestBinary -or $Previous) -and
    !($Scope -eq 'Release' -and $Release -and $TestBinary -and $EngineTestBinary)) {
    throw 'Ověření balíčku vyžaduje -Scope Release, -Release, -TestBinary a -EngineTestBinary.'
}

function Invoke-BitWaveCargo([string]$Command) {
    # Commands come exclusively from the plan below. Never evaluate path or Git input.
    $arguments = ($Command -split ' ') | Select-Object -Skip 1
    $passed = 0
    $tail = [Collections.Generic.Queue[string]]::new()
    & cargo @arguments 2>&1 | ForEach-Object {
        $line = "$_"
        if ($line -match '^test result: ok\. (\d+) passed;') {
            $passed += [int]$Matches[1]
            Write-Host $line
        } elseif ($line -match '^(test .* \.\.\. FAILED|test result: FAILED|error: test failed|thread .* panicked at|---- .* stdout ----)') {
            # Later targets can push a failed test out of the diagnostic tail.
            Write-Host $line
        }
        $tail.Enqueue($line)
        if ($tail.Count -gt 24) { $null = $tail.Dequeue() }
    }
    if ($LASTEXITCODE) {
        $tail | ForEach-Object { Write-Host $_ }
        throw "Cargo skončilo s kódem $LASTEXITCODE."
    }
    if ($Command.StartsWith('cargo test ') -and !$passed) { throw 'Žádný test neproběhl.' }
}

Push-Location "$PSScriptRoot/.."
try {
    $full = $Scope -ne 'Changed'
    $names = @()
    if (!$full) {
        if (!$PSBoundParameters.ContainsKey('Paths')) { $Paths = @(Get-BitWaveChanges) }
        foreach ($file in $Paths) {
            $file = $file.Replace('\','/') -replace '^\./',''
            if ($file -match '^(docs/|tasks/|\.codex/agents/|tools/(Verify-Docs|Get-ProjectContext|Verify-Project|Project-Common|Test-Workflow|Update-Tasks)\.ps1$|tools/(test_)?project_docs\.py$)' -or
                ($file -match '\.md$' -and $file -notmatch '^(vendor/|src/|media/NOTICE\.md)')) { continue }
            $matched = @(Get-BitWaveModules $file)
            if (!$matched) { $full = $true; break }
            $names += $matched
        }
    }
    $names = @($BitWaveModules.Keys | Where-Object { $full -or $_ -in $names })
    $desktop = @($names | Where-Object { $_ -ne 'web' }).Count -gt 0
    $checks = @('./tools/Verify-Docs.ps1','./tools/Test-Workflow.ps1','python -B -X utf8 tools/test_project_docs.py')
    if ($desktop) {
        $checks += 'cargo fmt --check','cargo check --release --locked --all-targets'
    }
    if ('web' -in $names) {
        $checks += 'cargo fmt --manifest-path web/Cargo.toml --check',
            'cargo check --locked --manifest-path web/Cargo.toml --all-targets'
    }
    $checks += @(Get-BitWaveTestCommand $names -Full:$full)
    if ($desktop) { $checks += 'cargo clippy --release --locked --all-targets -- -D warnings' }
    if ('web' -in $names) { $checks += 'cargo clippy --locked --manifest-path web/Cargo.toml --all-targets -- -D warnings' }
    if ($Scope -eq 'Release') {
        $checks += 'cargo build --release --locked --bins','./media/Verify-Kit.ps1'
        if ($Release) { $checks += './tools/Verify-Release.ps1' }
    }
    if ($PlanOnly) {
        return [pscustomobject]@{ Scope=$Scope; Modules=$names; Checks=$checks }
    }

    $failed = @()
    foreach ($check in $checks) {
        Write-Host ">> $check"
        try {
            switch -Wildcard ($check) {
                'cargo test *' {
                    $profilePath = $env:LOCALAPPDATA
                    try {
                        $env:LOCALAPPDATA = (New-Item -ItemType Directory -Force -Path "target/workflow-tests/$([guid]::NewGuid())").FullName
                        Invoke-BitWaveCargo $check
                    } finally { $env:LOCALAPPDATA = $profilePath }
                    continue
                }
                'cargo *' { Invoke-BitWaveCargo $check }
                'python *' {
                    & python -B -X utf8 tools/test_project_docs.py
                    if ($LASTEXITCODE) { throw 'Testy dokumentace selhaly.' }
                }
                './media/Verify-Kit.ps1' { & $check -Media target/release/media/BitWave.Media.dll }
                './tools/Verify-Release.ps1' {
                    if ($failed) { throw 'Balíček přeskočen kvůli předchozím chybám.' }
                    & $check -Release $Release -Previous $Previous -TestBinary $TestBinary -EngineTestBinary $EngineTestBinary
                }
                default { & $check }
            }
        } catch {
            $failed += $check
            Write-Warning $_.Exception.Message
        }
    }
    if ($failed) { throw "Neúspěšné kontroly ($($failed.Count)) — $($failed -join ', ')" }
    Write-Host "Dokončeno ($Scope), kontrol prošlo $($checks.Count)."
    if ($Scope -eq 'Release' -and !$Release) { Write-Host 'Pouze příprava. Balíček nebyl zadán.' }
} finally { Pop-Location }

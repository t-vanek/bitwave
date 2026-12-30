#requires -Version 7.2
[CmdletBinding()]
param(
    [string]$Module,
    [ValidateRange(1,100)][int]$Limit = 12,
    [switch]$AsJson
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/Project-Common.ps1"
Push-Location "$PSScriptRoot/.."
try {
    if ($Module -and !$BitWaveModules.Contains($Module)) {
        throw "Neznámý modul. Možnosti jsou $($BitWaveModules.Keys -join ', ')."
    }
    $names = @($BitWaveModules.Keys | Where-Object { !$Module -or $_ -eq $Module })
    $files = @(Get-BitWaveChanges | Where-Object {
        !$Module -or (Get-BitWaveModules $_) -contains $Module -or
        $_ -match '^(Cargo\.(lock|toml)|build\.rs|src/(lib|main)\.rs)$'
    })
    $tasks = @(foreach ($task in Get-ChildItem tasks/active/*/Task.md -File -ErrorAction SilentlyContinue) {
        $body = Get-Content -LiteralPath $task.FullName
        if (!$Module -or $body -match "^Modul: .*\b$Module\b") {
            "$($body[0].TrimStart('#',' ')) — tasks/active/$($task.Directory.Name)/Handoff.md"
        }
    })
    $branch = git rev-parse --abbrev-ref HEAD
    if ($LASTEXITCODE) { throw 'Git nemá výchozí revizi.' }
    $revision = git rev-parse --short HEAD
    $version = (Select-String '^version\s*=\s*"([^"]+)"' Cargo.toml).Matches[0].Groups[1].Value
    $docs = @('Project-state.md','Tasks.md','Architecture.md')
    $docs += @($names | ForEach-Object { "docs/modules/$_.md" })
    $result = [ordered]@{
        Version=$version; Branch=$branch; Revision=$revision; Modules=$names
        Changes=@($files | Select-Object -First $Limit); TotalChanges=$files.Count
        Tasks=@($tasks | Select-Object -First $Limit); TotalTasks=$tasks.Count
        Docs=$docs; Tests=@(Get-BitWaveTestCommand $names)
    }
    if ($AsJson) { $result | ConvertTo-Json -Depth 4 -Compress }
    else {
        "BitWave $version · $branch ($revision) · $($names -join ', ')"
        foreach ($key in 'Changes','Tasks','Docs','Tests') {
            "$key ($($result[$key].Count))"
            $result[$key] | ForEach-Object { "  $_" }
        }
        if ($files.Count -gt $Limit -or $tasks.Count -gt $Limit) {
            "Celkem $($files.Count) změn a $($tasks.Count) aktivních úkolů. Výpis omezuje -Limit."
        }
    }
} finally { Pop-Location }

#requires -Version 7.2
[CmdletBinding()]
param([switch]$IncludeHistory)
$ErrorActionPreference = 'Stop'
$flags = @(if ($IncludeHistory) { '--history' })
& python -B -X utf8 "$PSScriptRoot/project_docs.py" @flags
if ($LASTEXITCODE) { throw 'Kontrola dokumentace selhala. Vyžaduje Python 3.11+.' }

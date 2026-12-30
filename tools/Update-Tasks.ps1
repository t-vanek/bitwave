#requires -Version 7.2
$ErrorActionPreference = 'Stop'
& python -B -X utf8 "$PSScriptRoot/project_docs.py" --sync-tasks
if ($LASTEXITCODE) { throw 'Index úkolů se nepodařilo obnovit.' }

#requires -Version 7.2
# Exercise only the planner and context reader. No builds, hardware tests or signing.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/..").Path

function Assert-WorkflowResult([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw "Test workflow selhal. $Message" }
}

function Invoke-FixtureGit {
    & git -c core.hooksPath=.no-hooks -c commit.gpgSign=false -c core.autocrlf=false @args
    if ($LASTEXITCODE -ne 0) { throw "Selhala příprava testovacího repozitáře. git $args" }
}

foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1' -File) {
    $errors = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$null, [ref]$errors)
    if ($errors) { throw "$($file.Name) — $errors" }
}

if ($env:GIT_DIR -or $env:GIT_WORK_TREE -or $env:GIT_INDEX_FILE -or $env:GIT_OBJECT_DIRECTORY) {
    throw 'Test vyžaduje samostatný Git bez přesměrování pracovního stromu, indexu nebo objektů.'
}
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path
$name = 'BitWave-workflow-' + [guid]::NewGuid().ToString('N')
$fixture = (New-Item -ItemType Directory -Path (Join-Path $tempRoot $name)).FullName
try {
    foreach ($directory in 'tools','src/net','src/video','web/src','docs/modules') {
        $null = New-Item -ItemType Directory -Path "$fixture/$directory" -Force
    }
    Copy-Item -Path "$root/*.md","$root/Cargo.toml" -Destination $fixture
    Copy-Item -Path "$root/web/Cargo.toml" -Destination "$fixture/web"
    Get-ChildItem -LiteralPath $PSScriptRoot -File |
        Where-Object Extension -In '.ps1','.psd1','.psm1' |
        Copy-Item -Destination "$fixture/tools"
    if (Test-Path -LiteralPath "$root/docs/modules") {
        Copy-Item -Path "$root/docs/modules/*.md" -Destination "$fixture/docs/modules"
    }
    foreach ($sample in 'active/BW-01','active/BW-02','completed/BW-03') {
        $card = New-Item -ItemType Directory -Path "$fixture/tasks/$sample" -Force
        $module = if ($card.Name -eq 'BW-02') { 'video' } else { 'audio' }
        Set-Content -LiteralPath "$card/Task.md" -Value "# $($card.Name) – Test`n`nModul: $module"
        Set-Content -LiteralPath "$card/Handoff.md" -Value '# Test'
    }
    Push-Location -LiteralPath $fixture
    try {
        Invoke-FixtureGit init -q -b workflow-test
        foreach ($file in 'src/audio.rs','src/net/mesh.rs','src/room.rs') {
            Set-Content -LiteralPath $file -Value '// initial'
        }
        Invoke-FixtureGit add -f -- .
        Invoke-FixtureGit -c user.name=BitWaveTest -c user.email=test@example.invalid commit -qm fixture

        Add-Content -LiteralPath 'src/audio.rs' -Value '// staged'
        Invoke-FixtureGit add -- src/audio.rs
        Add-Content -LiteralPath 'src/room.rs' -Value '// unstaged'
        Remove-Item -LiteralPath "$fixture/src/net/mesh.rs"
        Set-Content -LiteralPath 'src/video/Živé okno.rs' -Value '// untracked'
        $before = @(Invoke-FixtureGit status --porcelain -uall)
        $summary = ./tools/Get-ProjectContext.ps1 -Limit 1 -AsJson | ConvertFrom-Json
        Assert-WorkflowResult ($summary.TotalChanges -eq 4 -and $summary.Changes.Count -eq 1) 'Neplatný limit výpisu změn.'
        Assert-WorkflowResult ($summary.TotalTasks -eq 2 -and $summary.Tasks.Count -eq 1) 'Neplatný limit výpisu úkolů.'
        $video = ./tools/Get-ProjectContext.ps1 -Module Video -AsJson | ConvertFrom-Json
        Assert-WorkflowResult ('src/video/Živé okno.rs' -cin $video.Changes) 'Změněná cesta s diakritikou nebo mezerou.'
        $context = ./tools/Get-ProjectContext.ps1 -Module Audio -AsJson | ConvertFrom-Json
        foreach ($field in 'Version','Branch','Modules','Changes','Tasks','Tests','Docs') {
            Assert-WorkflowResult ($field -in $context.PSObject.Properties.Name) "Kontext postrádá pole $field."
        }
        Assert-WorkflowResult ($context.Branch -eq 'workflow-test') 'Kontext čte nesprávnou větev.'
        Assert-WorkflowResult ('audio' -in $context.Modules) 'V kontextu chybí zvuk.'
        Assert-WorkflowResult ($context.Tasks.Count -eq 1 -and $context.Tasks[0] -match 'BW-01/Handoff.md') 'Chybná filtrace aktivních úkolů.'
        Assert-WorkflowResult ($context.Tests -join ' ' -match 'cargo test .*audio::') 'Chybí doporučení cíleného testu.'
        $changes = $context.Changes | ConvertTo-Json -Depth 6
        Assert-WorkflowResult ($changes -match 'src/audio\.rs' -and $changes -notmatch 'src/(video|net)/') 'Chybná filtrace modulu Audio.'
        Assert-WorkflowResult ($context.Docs -join ' ' -match 'audio\.md') 'Chybí odkaz na návod pro zvuk.'

        $plan = ./tools/Verify-Project.ps1 -Scope Changed -PlanOnly -Paths @('docs/README.md','Tasks.md')
        Assert-WorkflowResult ($plan.Checks -join ' ' -match 'Verify-Docs\.ps1') 'Chybí kontrola dokumentace.'
        Assert-WorkflowResult ($plan.Checks -join ' ' -notmatch '\bcargo\b') 'Čistě textová změna spouští Cargo.'
        $examples = @{
            audio='src/audio.rs'; video='src/video/adapt.rs'; networking='src/net/mesh.rs'
            rooms='src/room.rs'; storage='src/vault.rs'; updates='src/updates.rs'
            ui='src/app/home.rs'; web='web/src/page.rs'
        }
        foreach ($module in $examples.Keys) {
            $plan = ./tools/Verify-Project.ps1 -Scope Changed -PlanOnly -Paths @($examples[$module])
            Assert-WorkflowResult ($module -in $plan.Modules) "Chybné přiřazení modulu $module."
            Assert-WorkflowResult ($plan.Checks -join ' ' -match 'cargo test') "Pro $module chybí testy."
        }
        foreach ($file in 'src/net/member_gate.rs','src/net/moderation_gate.rs','src/net/durable.rs') {
            $local = if ($file -match 'durable') { 'storage' } else { 'rooms' }
            $plan = ./tools/Verify-Project.ps1 -PlanOnly -Paths @($file)
            Assert-WorkflowResult ($local -in $plan.Modules -and 'networking' -in $plan.Modules) "Přesah $file."
        }
        foreach ($scope in 'Full','Release') {
            $plan = ./tools/Verify-Project.ps1 -Scope $scope -PlanOnly
            $commands = $plan.Checks -join ' '
            foreach ($action in 'fmt','check','test','clippy') {
                Assert-WorkflowResult ($commands -match "cargo $action\b") "V rozsahu $scope chybí cargo $action."
            }
            Assert-WorkflowResult ($commands -match 'web/Cargo.toml') "V rozsahu $scope chybí web."
            Assert-WorkflowResult ($commands -notmatch '(Publish|Sign-Release)\.ps1') 'Kontrola by podepisovala nebo publikovala.'
            if ($scope -eq 'Release') {
                Assert-WorkflowResult ($commands -match 'Verify-Kit\.ps1') 'Chybí kontrola knihovny videa.'
            }
        }

        $plan = ./tools/Verify-Project.ps1 -Scope Changed -PlanOnly
        foreach ($module in 'audio','rooms','networking','video') {
            Assert-WorkflowResult ($module -in $plan.Modules) "Git nezachytil změnu modulu $module."
        }
        $after = @(Invoke-FixtureGit status --porcelain -uall)
        Assert-WorkflowResult (($before -join "`n") -ceq ($after -join "`n")) 'Plán nebo kontext změnil pracovní kopii.'
    } finally {
        Pop-Location
    }
} finally {
    $actual = Get-Item -LiteralPath $fixture -Force
    if ($actual.Parent.FullName -ne [IO.Path]::TrimEndingDirectorySeparator($tempRoot) -or
        $actual.Name -cne $name -or ($actual.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Nečekané umístění testovacích dat. Ponecháno v $fixture"
    }
    Remove-Item -LiteralPath $actual.FullName -Recurse -Force
}
Write-Host 'Workflow OK — syntaxe, výběr kontrol, moduly, Git a kontext.'

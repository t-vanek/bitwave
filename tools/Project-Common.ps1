# Shared by the context and verification entry points. Paths are repository-relative.
$BitWaveModules = [ordered]@{
    audio      = @{ Paths='^(src/(audio|app_sound|app/voice)([./]|$)|vendor/cpal/|tools/AudioReceiver)'; Filters='audio:: app_sound:: app::voice::' }
    video      = @{ Paths='^(media/|vendor/wgc/|src/(screen|av1|video|graphics|app/(recording|viewer|presenter)|net/recording|network_tests/recording)[./]|tools/(Video-|Test-4K|Compare-Video))'; Filters='video:: screen:: av1:: graphics:: recording' }
    networking = @{ Paths='^src/(net|network_tests)[./]'; Filters='net:: network_tests::' }
    rooms      = @{ Paths='^src/(room|app/(rooms?|membership|moderation|succession|room_settings)|net/(member_gate|moderation_gate|membership|succession|witnesses|room_settings)|network_tests/membership)[./]'; Filters='room:: rooms:: membership member_gate moderation_gate succession witnesses' }
    storage    = @{ Paths='^src/(files|vault|journal|event_log|net/(archive|durable)|network_tests/(files|downloads))[./]'; Filters='vault:: files:: journal:: event_log:: archive:: durable:: downloads::' }
    updates    = @{ Paths='^(src/(updates|bue_|bin/bitwave-(engine|publisher))|tools/(msix/|.*(Publish|Msix|Release)))'; Filters='' }
    ui         = @{ Paths='^src/(app|design|desktop|display|emoji|picture|preview)[./_]'; Filters='app:: design:: display:: emoji:: picture::' }
    web        = @{ Paths='^web/'; Filters='' }
}

function Get-BitWaveChanges {
    $status = git -c core.quotepath=false status --porcelain=v1 -uall --no-renames -z
    if ($LASTEXITCODE) { throw 'Nelze přečíst stav Gitu.' }
    foreach ($entry in ($status -split "\0")) {
        if ($entry.Length -gt 3) { $entry.Substring(3) }
    }
}

function Get-BitWaveModules([string]$Path) {
    if ($Path -match '^docs/modules/(\w+)\.md$') { return $Matches[1] }
    foreach ($name in $BitWaveModules.Keys) {
        if ($Path -match $BitWaveModules[$name].Paths) { $name }
    }
}

function Get-BitWaveTestCommand([string[]]$Names, [switch]$Full) {
    $filters = foreach ($name in $Names) {
        if ($name -ne 'web') { $BitWaveModules[$name].Filters }
    }
    $base = 'cargo test --release --locked --no-fail-fast'
    if ($Full -or $Names -contains 'updates') { $base }
    elseif ($filters) { "$base -- $($filters -join ' ')" }
    if ($Names -contains 'web') { 'cargo test --locked --manifest-path web/Cargo.toml' }
}

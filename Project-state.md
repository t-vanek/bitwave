# Stav projektu BitWave

Snímek z 31. 12. 2026 · větev `main` · výchozí commit `7879940`

## Co platí pro 0.97.0

[Cargo.toml](Cargo.toml) uvádí verzi **0.97.0**. Poznámky v [README](README.md#novinky) popisují společný denní protokol, filtrování a export událostí. Shodují se s poznámkami v místním archivu `Releases/0.97.0/BitWave-Windows-x64.zip`. Dostupnost balíčku na veřejném webu tím není ověřená.

## Co se liší v pracovní kopii

Číslo v manifestu se zatím nezměnilo. Následující rozdíly vycházejí ze zdrojů včetně nesledovaných souborů. Cesty v tabulce bez odkazů označují dosud nezařazené soubory. Do poznámek k 0.97.0 tyto změny nepřidávej.

| Oblast | Pozorování | Podklady |
| --- | --- | --- |
| Místnosti | Ve výchozím commitu je limit 10. Pracovní `RoomCapacity::valid` přijímá 2 až 128. To samo nedokládá výkon při plné kapacitě. | [Model místnosti](src/room.rs) · testy členství (`src/network_tests/membership.rs`) |
| Hlas | Přibylo rozpoznání stavu výstupu a řízení návratu sluchátek. | Připojení (`src/app/voice/connection.rs`) · automatické přepínání (`src/app/voice/automatic.rs`) |
| Sdílení | Klient řeší oprávnění k záznamu, souběh žádostí a ukončení zápisu. | Rozhraní (`src/app/recording.rs`) · síťové testy (`src/network_tests/recording.rs`) |
| Správa | Přibylo schvalování vstupu, obnova správy a samostatní ověřovatelé. | Členství (`src/net/membership.rs`) · obnova (`src/net/succession.rs`) · ověřovatelé (`src/net/witnesses.rs`) |
| Windows a web | Změny zahrnují nabídku hlavního panelu a popis funkcí na webu. | Jump List (`src/app/jump_list.rs`) · [web](web/src/features.rs) |

## Co zůstává otevřené

Samostatný běh `cargo test --release --locked --no-fail-fast` v pracovní kopii s odděleným profilem prošel s 1 089 testy a 80 přeskočenými. Na webu prošlo 12 testů. Při [kontrole vydání](docs/testing/README.md) klient jednou selhal. Opakování prošlo, příčina rozdílu zůstává neznámá. Vydání blokují rozdíly formátování a nálezy Clippy v desktopovém kódu.

Zkoušky na skutečných zařízeních a nezávislý audit distribuované správy zůstávají nedoložené. Starší měření platí pro uvedené verze a podmínky. Konkrétní ověření sleduj v [úkolových kartách](Tasks.md).

Při změně výchozí revize oprav datum a porovnání. Potvrzené funkce přesuň do příslušného [návodu](docs/README.md). Podrobnou historii změn uchovává Git.

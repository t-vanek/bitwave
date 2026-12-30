# Aktualizace a spuštění

[Architektura](../../Architecture.md) · [ADR-003](../decisions/ADR-003-update-engine.md)

## Odpovědnost

U samostatné distribuce oddělit příjem balíčku v klientovi od aktivace nové verze spouštěčem. [Edice Microsoft Store](../MSIX.md) používá jiný způsob aktualizace.

## Vstupní body

- [Klient](../../src/updates.rs) řídí nabídku a načítá poznámky. [Formát balíčku](../../src/bue_package.rs) vymezuje ověřovaný obsah.
- [Spouštěč](../../src/bin/bitwave-engine/main.rs) připravuje a dohlíží na spuštění. [State](../../src/bin/bitwave-engine/layout.rs) řeší přechody mezi verzemi.
- [Balení](../../tools/Publish.ps1) a [kontrola výsledku](../../tools/Verify-Release.ps1) musí souhlasit se seznamem souborů spouštěče.

## Rizika

Přerušená změna adresářů a pád před potvrzením startu jsou odlišné situace. Při změně README zkontroluj také [limity poznámek](../Vydani.md). Při změně obsahu balíčku projdi i [web](web.md).

## Ověření

V [testech spouštěče](../../src/bin/bitwave-engine/tests.rs) spusť filtry `interrupted_directory_moves_recover_before_during_and_after_switch` a `crash_before_confirmation_restarts_previous_binary` pro binárku `bitwave-engine`. Pro edici Store ověř `msix_has_no_external_update_channel` se zapnutou funkcí `microsoft-store`.

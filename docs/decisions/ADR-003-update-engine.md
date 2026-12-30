# ADR-003 – Aktivace aktualizace samostatným spouštěčem

[Architektura](../../Architecture.md) · Stav doložený implementací

## Kontext

Po přípravě aktualizace nemusí nová verze úspěšně nastartovat. K přerušení může dojít i během změny adresářů. Toto rozhodnutí se týká samostatné distribuce. [Microsoft Store](../MSIX.md) má vlastní postup.

## Rozhodnutí

[Klient](../../src/updates.rs) obstarává aktualizaci a potvrzuje běh. [Spouštěč](../../src/bin/bitwave-engine/main.rs) ověří balíček, připraví novou verzi a dohlíží na spuštění. [State](../../src/bin/bitwave-engine/layout.rs) uchovává údaje pro dokončení přechodu nebo návrat.

## Alternativy

Přímé přepsání běžící instalace by vyžadovalo samostatně řešit soubory používané procesem i obnovu po chybě. Výhradní distribuce přes Store by změnila podporu přenosného ZIPu.

## Důvody

[Testy spouštěče](../../src/bin/bitwave-engine/tests.rs) pokrývají pád před potvrzením startu, obnovu přerušených přesunů i opravu bez přepsání cizích dat. Samostatný proces může jednat také při neúspěšném startu klienta.

## Dopady

Změna seznamu souborů vyžaduje sladění spouštěče, [balení](../../tools/Publish.ps1) a [ověření ZIPu](../../tools/Verify-Release.ps1). README je součástí balíčku a zdrojem poznámek pro klienta.

## Moduly

[Aktualizace](../modules/updates.md) · [Web](../modules/web.md)

## Přehodnocení

Znovu posoudit při změně rozložení instalace, počtu uchovávaných verzí nebo požadavku na podporu dalšího distribučního kanálu.

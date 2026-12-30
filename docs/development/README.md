# Jak pokračovat v práci

[Pravidla](../../AGENTS.md) · [Workflow](../../Workflow.md) · [Sestavení](../Vyvoj.md) · [Kontroly](../testing/README.md)

## Načtení kontextu

Z kořene spusť `./tools/Get-ProjectContext.ps1 -Module Audio`. Získáš verzi, revizi, relevantní změny a aktivní karty, odkazy a návrh testů. Pro strojové čtení přidej `-AsJson`. Výpis omezuje `-Limit` (výchozí hodnota 12). Bez modulu dostaneš přehled všech oblastí.

Vyber název podle [mapy modulů](../../Architecture.md#mapa-modulů). Podporované hodnoty jsou `audio`, `video`, `networking`, `rooms`, `storage`, `updates`, `ui` a `web`. U změny více oblastí ověř i sousední rozhraní. Přehled názvů souborů nenahrazuje přečtení příslušného rozdílu.

Rozpočty pro kontext jsou orientační. Pro AGENTS počítej s 800 tokeny, aktuální stav 1 200, workflow 1 000, modul 1 500 a aktivní kartu 500. Validátor upozorňuje při překročení tří znaků na token. Podrobnosti přesuň do tematického návodu.

## Životní cyklus úkolu

1. **Návrh.** Zkopíruj [šablonu](../../tasks/Task.md) do `tasks/backlog/BW-06/Task.md` s dalším volným ID. Uprav nadpis, metadata, rozsah a kritéria. ID neměň ani po uzavření. Moduly odděl čárkou. Do závislostí zapisuj ID nebo konkrétní podmínku.
2. **Připraveno.** Zkontroluj závislosti a předpoklady scénářů. Malé jednorázové opravy nemusí mít vlastní kartu.
3. **Probíhá.** Přesuň celou složku do `tasks/active/`. Vedle karty zkopíruj [Handoff.md](../../tasks/Handoff.md). Před přerušením zapiš poslední revizi, změněné cesty, výsledky, překážky a jediný další krok. Při stavu **Blokováno** popiš způsob odblokování.
4. **Ke kontrole.** Předej rozsah a podklady podle [workflow](../../Workflow.md). Po vrácení přepni stav na **Probíhá**.
5. **Hotovo.** Zaškrtni doložená kritéria, doplň výsledek, datum, revizi, příkazy a odkazy na aktualizované návody. Sekci review začni řádkem `PŘIJMOUT — kdo ověřil jaký rozsah`. Pouze pokud postup pro daný rozsah review nevyžaduje, použij `NEVYŽADUJE SE — důvod`. Přesuň složku i s předáním do `tasks/completed/`.

Po změně karet spusť `./tools/Update-Tasks.ps1` a `./tools/Verify-Docs.ps1`. Zapisuje se pouze obsah mezi značkami v [indexu](../../Tasks.md). Odkazuj na stálou kotvu, například [BW-01](../../Tasks.md#bw-01). Kontrola formátu nenahrazuje posouzení výsledků člověkem nebo reviewerem.

## Priority

| Priorita | Použití |
| --- | --- |
| P0 | Ztráta dat, nefunkční aplikace nebo jiná kritická chyba |
| P1 | Závažná chyba nebo zásadní funkce |
| P2 | Standardní vývoj |
| P3 | Optimalizace a menší vylepšení |
| P4 | Budoucí námět |

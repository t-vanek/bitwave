# Automatické kontroly

Z kořene v PowerShellu 7.2+ použij Git a Python 3.11+ dostupný jako `python`. Ověření dokumentace používá standardní knihovnu Pythonu včetně čtečky TOML. Pro klienta a web potřebuješ také [vývojové prostředí](../Vyvoj.md) s Rustfmt a Clippy.

## Co ověřit

```powershell
./tools/Verify-Docs.ps1
./tools/Verify-Project.ps1 -Scope Changed -PlanOnly
./tools/Verify-Project.ps1 -Scope Changed
./tools/Verify-Project.ps1 -Scope Full
./tools/Verify-Project.ps1 -Scope Release
```

Zvol jeden odpovídající rozsah. Chybná kontrola ukončí běh neúspěchem. Výpis u Cargo ponechává souhrny a při chybě konec výstupu. Pro podrobnosti zopakuj vypsaný příkaz.

| Rozsah | Co zahrnuje |
| --- | --- |
| Dokumentace | Relativní odkazy a kotvy, povinné sekce, karty a index, profily agentů, verze klienta a poznámky. Velikost je upozornění. |
| Changed | Dokumentaci a vlastní testy nástrojů. Podle stavu Gitu navíc formát, překlad, testy a Clippy dotčeného projektu. |
| Full | Obě aplikace včetně všech běžných testů. |
| Release | Full, sestavení binárek, ověření připravené mediální knihovny a volitelně [kontrolu existujícího balíčku](../Vydani.md). |

Changed zohledňuje index, místní úpravy, odstraněné i nesledované soubory. Při neznámé změně nebo změně sdíleného sestavení použije plný rozsah. Modulový filtr je první kontrola. Před vydáním nebo při přesahu modulů zvol širší rozsah. Parametr `-PlanOnly` nic nespouští kromě načtení plánu. Výběr lze simulovat přes `-Scope Changed -PlanOnly -Paths @('src/audio.rs')`.

## Omezení

- Kontrola Markdownu pokrývá kořenové soubory, `docs/` a `tasks/`, běžné odkazy ve tvaru `[text](cesta)` a nadpisy s mřížkou. Externí URL neotevírá. Historické podklady přidá `./tools/Verify-Docs.ps1 -IncludeHistory`.
- Výsledek se vztahuje ke konkrétní pracovní kopii. Nespouští se testy označené `#[ignore]`. Reálný hardware, veřejnou síť a [měření přes internet](../Video-Trial.md) ověř samostatně.
- Kontroly nic nepodepisují ani nezveřejňují. Pouhá přítomnost souborů v Releases nedokládá shodu s pracovní kopií.

## Testy nástrojů

```powershell
./tools/Test-Workflow.ps1
python -B -X utf8 tools/test_project_docs.py
```

První sada vytvoří dočasný Git a zkontroluje plánování i kontext. Druhá používá dočasné vstupy pro chybové stavy a hraniční hodnoty.

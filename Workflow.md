# Pracovní postup

[Kontext](AGENTS.md) · [Karty](Tasks.md) · [Kontroly](docs/testing/README.md) · [Předání](docs/development/README.md)

## Volba rolí

| Rozsah | Koho zapojí hlavní agent |
| --- | --- |
| Překlep, odkaz | Vyřeší přímo a ověří výsledek |
| Malá oprava chování | Reviewer |
| Nová funkce | Analytik, tester, reviewer, zapisovatel |
| Velký refaktoring, změna rozhraní či architektury | Navíc architekt před implementací |

Samostatnou žádost o analýzu, review či zápis ukonči výstupem požadované role. Každé roli dej vlastní vlákno, původní zadání, rozsah, kritéria a jen potřebné podklady. Eviduj předchozí změny včetně nesledovaných souborů. Zápis do jedné cesty svěř vždy jedinému autorovi.

## Postup

1. **Vymezení.** Identifikuj verzi, revizi, dotčené moduly a očekávaný výsledek. U větší práce založ nebo převezmi kartu.
2. **Analýza.** Analytik doloží výchozí chování, alternativy a mezní případ. Architekt posoudí kompatibilitu, náklady, návrat a potřebu [ADR](Architecture.md). Odliš hypotézy od zjištění.
3. **Implementace.** Autor provede nejmenší ucelenou změnu. Tester připraví reprodukovatelný scénář. Zapisovatel před review upraví dotčené návody.
4. **Ověření.** Nejprve cílené kontroly, pak odpovídající rozsah `Verify-Project.ps1`. Zapiš prostředí, příkaz, výsledek a přeskočené scénáře. Nula spuštěných testů není úspěch.
5. **Nezávislé review.** Reviewer dostane výchozí revizi, kritéria, seznam změn i nové soubory. Nejprve posoudí změnu sám, potom porovná své závěry s dodanými výsledky. Nálezy řadí podle dopadu a uvádí místo a způsob ověření.
6. **Předání.** Zapisovatel doplní výsledky a odkazy, hlavní agent zkontroluje výsledný rozsah, uzavře doložený úkol nebo předá další krok.

Při **VRÁTIT** oprav problém, zopakuj dotčené testy a předej opravu k novému review. Při **NELZE OVĚŘIT** doplň důkaz nebo zaznamenej překážku. **PŘIJMOUT** platí pro zkontrolovaný rozsah. Změny chování po review vyžadují novou kontrolu.

## Jediný zdroj informace

| Obsah | Kde ho udržovat |
| --- | --- |
| První spuštění a blok pro aktualizátor | [README](README.md) |
| Dostupnost funkcí a rozpracované rozdíly | [Stav](Project-state.md) |
| Uživatelský postup a technické podklady | [Dokumentace](docs/README.md) |
| Důvody rozhodnutí, hranice modulů | [Architektura a ADR](Architecture.md) |
| Stav, kritéria a důkazy | Karta v [indexu](Tasks.md) |
| Pořadí výsledků | [Roadmapa](Roadmap.md) |
| Historie vydání a změn | [CHANGELOG](CHANGELOG.md) a Git |

Jinde pouze odkazuj. Nepřepisuj zdrojový kód do návodů. Při rozporu ověř chování konkrétní revize nebo balíčku.

## Kdy je hotovo

Doložená kritéria, vyřešené blokující nálezy, odpovídající dokumentace a známé výsledky požadovaných kontrol. Částečně ověřený úkol ponech otevřený s konkrétním dalším krokem.

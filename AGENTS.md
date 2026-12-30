# Práce na BitWave

Komunikuj česky. Spouštěj příkazy z kořene repozitáře. Uživatel určuje cíl a rozsah.

## Kontext

1. **L0** Vždy přečti tento soubor. Před zápisem ověř stav Gitu včetně indexu a nových souborů. Zachovej práci ostatních.
2. **L1** Při vývoji načti [aktuální stav](Project-state.md). Přehled pro konkrétní modul získáš přes `./tools/Get-ProjectContext.ps1 -Module Audio`.
3. **L2** Podle [indexu](Tasks.md) otevři jen dotčenou kartu a její předání.
4. **L3–L4** Při zásahu do rozhraní čti [architekturu](Architecture.md) a relevantní rozhodnutí. Pro lokální úpravu stačí [příslušný modul](docs/modules/) a související symboly.
5. **L5** Historii a archiv otevírej pouze při cíleném průzkumu.

## Provedení

Hlavní agent koordinuje a implementuje. Podle [rozsahu úkolu](Workflow.md) zapoj samostatné role [analytik](.codex/agents/analytik.toml), [architekt](.codex/agents/architekt.toml), [tester](.codex/agents/tester.toml), [reviewer](.codex/agents/reviewer.toml) a [zapisovatel](.codex/agents/zapisovatel.toml). Autor ani analytik nesmí schválit vlastní práci. Nedostupné nezávislé review výslovně uveď.

Pro kód preferuj Serenu. Přečti její úvodní pokyny a ověř aktivní projekt. Při chybějící podpoře jazyka hledej cíleně v repozitáři. Aktuální API ověřuj přes Context7 po vyhledání knihovny. Ptej se jen na potřebné téma bez soukromých dat.

- Refaktoring má mít měřitelný přínos. Novou závislost zdůvodni.
- Zachovej samostatné manifesty a zámky klienta a webu. Generované výstupy neupravuj ručně. Změny ve `vendor/` omez na zadání.
- Nesdílej privátní data, pozvánky ani klíče. Podepisuj a publikuj pouze na výslovné zadání.

## Předání

Spusť relevantní [kontroly](docs/testing/README.md). Ověř konečný diff i nové soubory. Aktualizuj dotčené návody spolu s funkcí. Označ nevydané změny a uveď výsledky, vynechané kontroly a překážky. Neověřený výsledek není úspěch.

# BitWave

BitWave propojí lidi v místnosti přes chat, hlasový hovor a sdílení obrazovky. Aplikace je určená pro **Windows 11 x64 od verze 24H2** (sestavení 26100). Zachycení a zobrazení sdíleného obrazu vyžaduje DirectX 12.

## První spuštění

- **Instalace pro účet Windows** — spusť `BitWave-win-Setup.exe` a vyber **Pro můj účet**.
- **Přenosná kopie** — rozbal celý `BitWave-Windows-x64.zip` do nové složky. Spouštěj `BitWave.exe` v hlavní složce. Podsložku `current` ponech na místě. Přenesením programu na jiný počítač se nepřenese tvoje identita ani historie.

## První hovor

1. Vyber **Mám pozvánku**, vlož celý kód, zadej přezdívku a klikni na **Připojit se**. Pokud skupinu zakládáš, zvol **Vytvořit místnost** a pozvánku předej soukromě.
2. V záhlaví místnosti klikni na telefon. Nejdřív uslyšíš ostatní. Až budeš chtít mluvit, zapni mikrofon.
3. Pro sdílení vyber okno nebo monitor a ponech profil **Auto**. Chceš-li ukázat jen jednu aplikaci, vyber její okno. Před spuštěním zkontroluj náhled.
4. Zprávu odešleš ve výchozím nastavení klávesou **Enter**. Nový řádek vložíš přes **Ctrl+Enter**. Soubor přidej tlačítkem **+** nebo přetažením do chatu.

## Novinky

<!-- release -->
BitWave 0.97.0 · Logování a správa protokolů

- V **Nastavení → Logování → Události** můžeš vybrat oblast, hledat v záznamech a filtrovat podle závažnosti, období a spuštění.
- Všechny oblasti sdílejí jeden denní soubor. Výchozí limity jsou 7 souborů, 7 dní a 5 MiB denně. Před změnou limitů, která by odstranila záznamy, uvidíš její dopad.
- V **Úložišti** najdeš využité místo, seznam denních souborů a export vybraných událostí do ZIP.
<!-- /release -->

## Když něco nefunguje

| Potíž | První krok |
| --- | --- |
| Po spuštění nevidím okno | Zkontroluj oznamovací oblast Windows. U přenosné kopie ověř, že jsi rozbalil celý ZIP. |
| Neslyším hovor | Ověř připojení k hovoru a v **Nastavení → Zvuk → Hovor** vyber výstupní zařízení. Zkontroluj také ztlumení poslechu. |
| Potřebuji dohledat chybu | V **Nastavení → Logování → Události** najdi čas potíží. Pokud aplikace nenaběhne, otevři přes **Win+R** složku `%LOCALAPPDATA%\BitWave\Logs`. Před sdílením záznamy zkontroluj. |
| Mám soubor aktualizace | U samostatné instalace přetáhni `BitWave.bwupdate` do aplikace. Po skončení hovoru a sdílení zvol **Nainstalovat a restartovat**. |

## Dokumentace v repozitáři

Následující odkazy patří ke zdrojovým souborům. Instalační balíček obsahuje tento stručný návod.

- [Příručky a technické podklady](docs/README.md) · [Sestavení a testy](docs/Vyvoj.md) · [Vydání](docs/Vydani.md) · [Web](web/README.md)
- [Stav projektu](Project-state.md) · [Úkoly](Tasks.md) · [Roadmapa](Roadmap.md)
- [Pracovní postup](Workflow.md) · [Instrukce pro agenty](AGENTS.md)
- [Architektura](Architecture.md) · [Automatické kontroly](docs/testing/README.md) · [Historie vydání](CHANGELOG.md)

## Použité zdroje

Informace o mediálních knihovnách najdeš v [media/NOTICE.md](media/NOTICE.md). Česká kontrola pravopisu využívá [slovník Hunspell z LibreOffice](https://github.com/LibreOffice/dictionaries/tree/b3a1c0be50d1ad0b404070124463fb4af90bbe39/cs_CZ) ([GNU GPL](vendor/cs_CZ/README_cs.txt)) a [četnosti FrequencyWords](vendor/cs_CZ/FREQUENCY.md) od Hermita Davea (OpenSubtitles 2018, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)). Slovník a licenci najdeš také v aplikaci v části **O českém slovníku a licenci**.

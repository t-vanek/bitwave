# BitWave · měření sdílení 4K při zátěži

26. prosince 2026 · pracovní sestavení nad verzí 0.65.0 · Windows x64 · Radeon RX 7900 XTX · obrazovka 3440 × 1440 při 60 Hz

**Zrychlil se převod HDR a lokální náhled. Stabilních 60 FPS za všech testovaných podmínek se nepodařilo dosáhnout.** Při běžícím regresním testu předal příjemce v obou barevných režimech 1 800 snímků za 30 sekund. Při přidané zátěži se vyskytly i mezery přes 25 ms.

### Výsledná implementace při zátěži

| Režim | Průměrná frekvence po dekódování ve dvou bězích | Nejméně předaných snímků za sekundu | Nejdelší mezera u příjemce |
|---|---:|---:|---:|
| HDR 10 bitů | 59,87 a 59,63 FPS | 57 | 34,25 ms |
| SDR 8 bitů | 59,70 a 59,77 FPS | 58 | 43,87 ms |

Ve všech čtyřech bězích se šesti výpočetními vlákny a souběžnou testovací sadou bylo za 30 sekund předáno enkodéru právě tolik nových snímků, kolik vstoupilo z WGC. Nebyly hlášeny opakované snímky, přeskočení ani blokující čekání CPU na GPU. Přesto ani jeden z těchto běhů nesplnil přísná časová kritéria.

## Kde se ztratily snímky

Původní běh 0.65.0 s minimem 41 FPS zachytil za 30 sekund celkem 1 728 vstupů z Windows Graphics Capture (WGC). Stejný počet prošel převodem a vstoupil do enkodéru. Minimum 41 bylo patrné už na vstupu. Původní protokol obsahuje jen časy doručení do aplikace. Nelze z něj zpětně určit, co přesně v těch dvou sekundách zpomalilo vstup ani zda to byl souběh s archivem. Při opakování se stejnou zátěží 100 000 podepsaných událostí se minimum 41 FPS neopakovalo.

Nové měření odděluje [čas vykreslení podle Windows](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframe.systemrelativetime) od vstupu do obsluhy snímku, předání ke kódování a zveřejnění dekódovaného obrazu. Sleduje rozdíly časů ve stejné časové základně. Interval od přijetí snímku do předání enkodéru nezahrnuje čekání na dokončení práce GPU.

- Při samostatném snímání bez převodu, náhledu, kodeku, místnosti i sítě se vyskytlo 7 mezer delších než 25 ms už v časových značkách WGC. Dorazilo 1 793 snímků. Následující měření kompletního přenosu ve stejném okně ukázalo 1 798 vstupů a dvě takové mezery. Jde o dva po sobě jdoucí úseky.
- V pokusu se dvěma vstupními texturami (`dualSDR`) měla nejdelší mezera v dodaných časových značkách 50,003 ms. Obsluha v aplikaci předala snímek do 0,961 ms. V nejpomalejší sekundě bylo na vstupu i na výstupu 51 snímků. Přidaná textura problém nevyřešila.
- Objevilo se i opožděné doručení. Například v `shaderOldHDR` měla mezera mezi časy pořízení 16,667 ms a mezi voláními obsluhy 26,819 ms. V některých bězích vznikaly další delší mezery po odeslání práce na GPU.
- Záznamy prokazují nepravidelnost dostupných vstupních snímků i bez videozpracování. Nerozlišují, zda každý chybějící snímek způsobil zdroj, kompozitor plochy, doručení z WGC nebo jejich vzájemné časování. Nulový počet hlášených přeskočení BitWave sám o sobě neznamená plynulý přenos.

## Co zůstalo v aplikaci

1. DirectX 12 při nativním rozlišení využívá specializovanou variantu výpočtu podle barevného režimu. Při změně velikosti se dál používá plošný filtr. Pro převod 3840 × 2160 na 640 × 360 počítá GPU přesný průměr bloku 6 × 6 pixelů.
2. Enkodér dostane nový obraz před publikováním lokálního náhledu. Přetížené uživatelské rozhraní může vynechat aktualizaci náhledu. Zámek náhledu se uvolní před vykreslováním.
3. Při 60 FPS může enkodér přijmout nový snímek až 4 ms před plánovaným okamžikem, pokud uplynuly alespoň dvě třetiny periody. Cílový čas zůstává ukotvený. Testy pokrývají zpoždění prvního snímku i limit všech nabízených frekvencí při zdroji 144 Hz.
4. Při porušení časového limitu se před vyhodnocením testu zaznamenají oba konce přenosu a ověří se i barva, náhled a změna rozlišení. Limity se nezměnily. Diagnostika i generátor zátěže jsou mimo běžící aplikaci.

Druhou texturu WGC, vyšší prioritu vláken a vynucený interval WGC 1 ms jsem po porovnání odstranil. Přínos nebyl opakovatelný. Při nečinnosti aplikace se nepřidělují žádné nové trvalé prostředky.

## Doba práce na GPU

Porovnání při šesti výpočetních vláknech používá stejnou testovací binárku a mění knihovnu videa. V každém třicetisekundovém úseku se přibližně po 100 ms čte poslední dokončený čas GPU. Hodnoty jsou mediány z 300 vzorků na běh. Zahrnují režii dané fáze. Nevyjadřují zpoždění celého přenosu.

| Režim | Převod dříve | Převod nyní | Náhled dříve | Náhled nyní |
|---|---:|---:|---:|---:|
| SDR 8 bitů | 331 µs | 325 µs | 402 µs | 40 µs |
| HDR 10 bitů | 353 µs | 165 µs | 407 µs | 97 µs |

V obou bězích s původní knihovnou bylo předáno 1 799 snímků, s upravenou 1 796. Rozdíly odpovídají počtu dostupných vstupů. Změna snížila dobu práce GPU, ale toto porovnání neprokázalo vyšší počet snímků u příjemce.

## Jak test zopakovat

Test snímá vlastní animované okno po kontrole názvu a PID. Dva místní klienti používají AV1, 3840 × 2160 při nastavených 45 Mb/s a pak 2560 × 1440 při 22 Mb/s. Měří se 30 sekund po dvou sekundách zahřátí, po změně rozlišení další tři sekundy po zahřátí. Přenos po internetu, jiný hardware, výkon při plném vytížení grafiky hrou ani skutečný čas zobrazení na HDR panelu tyto testy neměří.

Po sestavení knihovny videa spusť v kořeni projektu v PowerShellu každý příkaz zvlášť. Generátor zatěžuje nejvýše polovinu logických procesorů, maximálně osm. Na testovaném počítači bylo 16 logických procesorů. Parametr `-ProbeCapture` přidá samostatné měření vstupu před přenosem.

```powershell
./media/Build-Media.ps1 -Destination target/release/media -TestParser
./tools/Video-Fixture.ps1 -Strict60 -CpuWorkers 6 -ProbeCapture
./tools/Video-Fixture.ps1 -Strict60 -CpuWorkers 6 -Hdr
```

Přísná zkouška požaduje alespoň 1 799 čerstvých i zveřejněných snímků, minimálně 59 v každé sekundě, P99 nejvýše 20 ms, žádnou mezeru nad 25 ms a žádný opakovaný vstup. P99 označuje 99. percentil délky mezer. Běžný režim ověřuje funkci videa a má jiný časovač zdrojové animace. Proto jeho průchod nenahrazuje přísné ověření.

## Přehled běhů

- `base` znamená původní binárku se zátěží archivu. `dual` používá dvě vstupní textury. `oneEndSDR` používal jednu během závěrečné fáze archivu.
- `cpuOld`, `cpuDual`, `cpuPriority` a `cpuInterval` porovnávají původní aplikaci, dvě vstupní textury, zvýšenou prioritu vláken a přidaný interval 1 ms. Každý běh zatěžuje šest vláken. `noLoad` používá jednu vstupní texturu bez cílené zátěže.
- `sourceProbe` uvádí fázi s kompletním přenosem. `gpu` je první pokus se specializovaným shaderem. `shaderOld` a `final` jsou porovnání výkonu knihoven uvedené výše. Tyto běhy měly šest výpočetních vláken.
- `mixed` a `confirm` používají výslednou implementaci a šest výpočetních vláken. Obě dvojice běžely souběžně s běžnou testovací sadou. `live` jsou běžné funkční zkoušky bez přidaných výpočetních vláken. Vedle nich je běžným testem jen `baseCoarse`. Ostatní běhy hodnotí i přísná časová kritéria.

Sloupec **Zdroj** udává počet mezer přes 25 ms v časových značkách WGC. **Nové** počítá čerstvé vstupy enkodéru. Poslední čtyři číselné sloupce se týkají předání u příjemce. Fáze mohou na hranici měření započítat jiný snímek. Pomlčka označuje údaj, který původní test nezaznamenal.

| Běh 4K | Zdroj | WGC | Nové | Předáno | FPS min–max | P99 ms | Max ms | Nad 25 ms | Výsledek |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `baseSDR` | – | 1792 | 1791 | – | – | – | – | – | Nesplněno |
| `baseHDR` | – | 1796 | 1796 | – | – | – | – | – | Nesplněno |
| `baseCoarse` | – | 1796 | 1796 | 1796 | 59–60 | 17,828 | 33,38 | 4 | Prošlo |
| `dualSDR` | 15 | 1784 | 1784 | 1784 | 51–60 | 25,468 | 43,048 | 18 | Nesplněno |
| `dualHDR` | 0 | 1800 | 1800 | 1800 | 60–60 | 17,664 | 18,755 | 0 | Prošlo |
| `oneEndSDR` | 3 | 1796 | 1796 | 1797 | 59–60 | 17,727 | 33,087 | 3 | Nesplněno |
| `cpuOldSDR` | – | 1799 | 1799 | – | – | – | – | – | Nesplněno |
| `cpuOldHDR` | – | 1793 | 1793 | – | – | – | – | – | Nesplněno |
| `cpuDualHDR` | 7 | 1793 | 1793 | 1793 | 58–61 | 18,084 | 43,893 | 9 | Nesplněno |
| `cpuDualSDR` | 18 | 1781 | 1781 | 1781 | 56–60 | 25,417 | 65,894 | 19 | Nesplněno |
| `cpuPrioritySDR` | 12 | 1788 | 1788 | 1788 | 57–60 | 18,09 | 33,192 | 12 | Nesplněno |
| `cpuPriorityHDR` | 37 | 1763 | 1762 | 1762 | 55–60 | 33,215 | 61,782 | 59 | Nesplněno |
| `cpuIntervalHDR` | 4 | 1802 | 1793 | 1794 | 57–60 | 22,416 | 96,67 | 16 | Nesplněno |
| `cpuIntervalSDR` | 2 | 1800 | 1796 | 1796 | 58–60 | 23,178 | 43,392 | 17 | Nesplněno |
| `noLoadSDR` | 37 | 1763 | 1763 | 1763 | 53–61 | 32,56 | 36,04 | 38 | Nesplněno |
| `noLoadHDR` | 10 | 1789 | 1788 | 1788 | 57–60 | 18,497 | 89,609 | 11 | Nesplněno |
| `sourceProbe` | 2 | 1798 | 1798 | 1797 | 59–60 | 17,873 | 40,592 | 3 | Nesplněno |
| `gpuSDR` | 6 | 1794 | 1794 | 1794 | 55–60 | 17,941 | 33,791 | 7 | Nesplněno |
| `gpuHDR` | 11 | 1789 | 1789 | 1789 | 57–60 | 18,113 | 43,119 | 13 | Nesplněno |
| `shaderOldSDR` | 1 | 1799 | 1799 | 1799 | 59–60 | 17,81 | 32,147 | 1 | Nesplněno |
| `finalSDR` | 4 | 1796 | 1796 | 1796 | 59–60 | 17,878 | 32,381 | 5 | Nesplněno |
| `finalHDR` | 4 | 1796 | 1796 | 1796 | 59–60 | 17,737 | 43,778 | 5 | Nesplněno |
| `shaderOldHDR` | 0 | 1799 | 1799 | 1799 | 59–60 | 17,827 | 30,498 | 2 | Nesplněno |
| `mixedHDR` | 4 | 1796 | 1796 | 1796 | 59–60 | 17,681 | 33,134 | 5 | Nesplněno |
| `mixedSDR` | 9 | 1790 | 1790 | 1791 | 59–60 | 18,115 | 33,0 | 10 | Nesplněno |
| `liveSDR` | 0 | 1800 | 1800 | 1800 | 59–61 | 17,887 | 23,86 | 0 | Prošlo |
| `liveHDR` | 0 | 1799 | 1799 | 1800 | 60–60 | 17,617 | 18,296 | 0 | Prošlo |
| `confirmSDR` | 7 | 1793 | 1793 | 1793 | 58–60 | 18,12 | 43,87 | 9 | Nesplněno |
| `confirmHDR` | 11 | 1789 | 1789 | 1789 | 57–60 | 18,443 | 34,249 | 13 | Nesplněno |

## Další kontroly

Prošlo 277 běžných testů, sedm hardwarových zkoušek AV1 a funkční zkoušky živého okna v 1080p i ve 4K HDR a SDR s přepnutím na 1440p. Při 1080p se otestoval také přenos tichých stereo paketů. Prošly kontrola formátování, Clippy se zákazem varování, sestavení release a testy nativního parseru AV1. Vydané balíčky 0.65.0 se nezměnily.

Testovací ZIP obsahuje pracovní sestavení aplikace a její knihovnu videa. Nemá instalátor ani podpis aktualizace. Spuštěná aplikace používá běžný profil BitWave daného účtu Windows. Pro oddělené zkoušky použij samostatný testovací účet.

- SHA-256 souboru `BitWave-4K-test-x64.zip` je `71848013d8a8242de99fd890cce3e677c3c138273382a62d7e4d41ffb2b5f928`.
- SHA-256 souboru `Protokoly-4K.zip` je `d7f27ff158a7526aba24548ea9de8b05e213410f3ea33db45b0c98c88c159d32`. Archiv obsahuje 90 textových výpisů, bez snímků obrazovky a zvuku.

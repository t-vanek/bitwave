# Ověření BitWave 0.71.0 pro Windows x64

Měření proběhla 27. prosince 2026 na AMD Radeon RX 7900 XTX. Testovací klient a vydání používají shodnou knihovnu BitWave.Media.dll se SHA-256 `17f662d8314b49907d8f0277227b19023fac5d7477e4434910f9492fe82f1602`.

## Sdílení okna přes Windows Graphics Capture

Každý průchod sledoval 30 sekund pohybu v řízeném okně 3840 × 2160. Odesílatel a příjemce běželi na stejném počítači. P99 označuje interval, který nepřekročilo 99 % dvojic po sobě jdoucích zveřejněných snímků na straně příjemce.

| Režim AV1 | Snímky | Kódování i dekódování | P99 | Nejdelší interval | Mezery nad 25 ms už na vstupu | Lokální paměť dle DXGI |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SDR 8 bitů | 1 799 | 59,97 FPS | 17,78 ms | 32,11 ms | 1 | 614 MiB |
| HDR 10 bitů | 1 798 | 59,93 FPS | 17,80 ms | 33,25 ms | 2 | 1 065 MiB |

V obou průchodech dorazily všechny snímky předané zachytáváním. Čítače vynechání na odesílateli a příjemci i blokujícího čekání vlákna na GPU zůstaly na nule. Mezery kolem 33 ms jsou vidět už v časových značkách zachytávání. Průměrná frekvence se blíží 60 FPS, jednotlivé sekundy měly 59 až 60 snímků. Ve [verzi 0.70.0](overeni-0.70.0.md) byl výsledek 59,97 FPS pro oba režimy. Z těchto krátkých běhů nelze vyvodit zlepšení ustálené frekvence.

Po zmenšení okna na 2560 × 1440 prošlo v obou režimech 179 snímků za tři sekundy. Samostatný test 1080p se zvukem okna dekódoval všech 441 snímků a přenesl 1 984 stereofonních paketů. Ověřil také přechod z 60 na 24 FPS. Přizpůsobení přehrávání zvuku vychází z místního zpoždění videa. Přesnost synchronizace na dvou počítačích se neměřila.

## Přepínání kvality při přenosu

Syntetický scénář měnil cílový tok a rozlišení ve čtyřech krocích. Zahrnuje přechod ze 4K na 1080p a zpět. Uvádíme největší interval mezi dokončenými výstupy v celém scénáři. Výchozí měření pochází z rozpracované verze 0.71.0.

| Sestavení | SDR maximum | HDR maximum | SDR / HDR průměr |
| --- | ---: | ---: | ---: |
| Kompilace shaderů při běhu | 696,08 ms | 855,24 ms | 52,20 / 51,30 FPS |
| Předkompilované shadery, samostatný test | 57,52 ms | 62,35 ms | 60,00 / 59,90 FPS |
| Předkompilované shadery, výsledná sada | 54,43 ms | 65,90 ms | 60,00 / 59,90 FPS |

Ve výsledné sadě proběhly všechny čtyři změny v obou režimech. Při změnách rozlišení dál vznikají krátké prodlevy. Samostatný test změn toku 45 → 12 → 45 Mb/s v HDR vystačil s jedním enkodérem a dekódoval 130 snímků.

## Souběžná práce na GPU

Krátké syntetické scénáře měří deset sekund po zahřátí pro každý barevný režim. Latence končí dostupností dekódované textury. Nezahrnuje cestu přes internet ani fyzické zobrazení na monitoru. Zátěž přidává 600 dalších převodů na GPU.

| Průchod | SDR / HDR FPS | SDR / HDR latence P95 | SDR / HDR intervaly nad 25 ms |
| --- | ---: | ---: | ---: |
| Základní | 60,00 / 60,00 | 11,98 / 12,41 ms | 0 / 2 |
| Další převod při souběžných testech klienta | 59,90 / 60,00 | 12,04 / 25,94 ms | 1 / 27 |
| Další převod při samostatném opakování | 60,00 / 60,00 | 10,63 / 10,61 ms | 0 / 0 |

Nejdelší interval v HDR při souběžných testech byl 38,80 ms. Při samostatném opakování dosáhl 17,96 ms. Samotný průměr FPS tedy nevystihuje rovnoměrnost přenosu. Tyto průchody neurčují příčinu všech výkyvů na zatíženém počítači.

## Paměť, synchronizace a obnova

- Z 96 snímků HDR se 72 zpracovalo pouze pro výstup SDR. Během změn požadavku vzniklo a uvolnilo se osm textur HDR. Čtyři lineární textury 3840 × 2160 při osmi bajtech na pixel představují přibližně 253 MiB obrazových dat. To je teoretická velikost při vynechání celé čtveřice. Při aktivním výstupu HDR se paměť dále používá.
- Při stejném testu vznikly dva synchronizační objekty a 190 dalších použití využilo existující objekty. Syntetický tlak na paměť snížil limit kodéru na jeden rozpracovaný snímek ve všech šesti sledovaných sekundách v SDR i HDR. Test používá řízený signál bez vyčerpání paměti počítače.
- Test výměny zařízení vytvořil dvě po sobě jdoucí zařízení DirectX 12. V obou případech zpracoval klíčový snímek 4K HDR a texturu pro rozhraní. Systémový ovladač nebyl násilně restartován. Skutečný pád ovladače uprostřed hovoru zůstává k ověření.
- Výchozí nastavení používá profil Auto a pevné rozlišení a FPS. V Nastavení → Výkon videa lze zvolit prioritu Plynulost. Reakce na přetížení, pozastavení, postupné obnovení kvality, zachování referencí AV1 a vyžádání klíčového snímku pokrývají cílené testy.

## Rozsah kontrol a vydání

Prošlo 382 běžných testů klienta a 15 testů aktualizačního enginu. Dále prošlo 12 specializovaných testů AV1, samostatný test výměny zařízení a tři průchody zachytávání okna. Test okna ve 4K běžel jednou pro každý barevný režim. Prošly také nativní testy parseru, kontrola formátování a Clippy s varováními jako chybami.

Čtyři samostatné testy vydání ověřily podpis aktualizace, přechod z 0.70.0 s opravou instalace, místní P2P přenos balíčku a obnovu z přenosné verze v odděleném profilu. Kontrola porovnala obsah instalátoru, aktualizace a ZIP s výsledkem kompilace. Aktualizaci chrání místní podpisy BUE2 Ed25519 a ML-DSA-65. Instalátor nemá podpis Windows Authenticode. Soubory zůstaly místní.

Z pěti scénářů benchmarku proběhly na GPU čtyři krátké scénáře. U volitelné 30minutové zkoušky je ověřen plán měření a datový formát, celý dlouhý běh neproběhl. Výsledky nepokrývají skutečnou hru, přenos přes internet, fyzický výstup HDR ani jiné modely GPU. V aplikaci lze vlastní průchod uložit tlačítkem Uložit JSON.

# BitWave 0.93.0 · Sdílení obrazu ve 4K

## Jak číst výsledky

Lokální benchmark FFmpeg AV1 a DirectX 12 vytváří pohyblivý obraz 3840 × 2160, kóduje ho a dekóduje na jednom počítači. Po dvou sekundách zahřívání měří deset sekund každého režimu s cílem 60 FPS a 45 Mb/s. Zátěž přidává druhý převod 4K na GPU. Počítač hlásí AMD Radeon RX 7900 XTX s ovladačem 32.0.32029.2010 a integrovanou grafiku AMD. Výstup benchmarku neuvádí identifikátor použitého adaptéru.

Počet dekódovaných snímků za 10 s neříká, jestli byly rozestupy mezi nimi rovnoměrné. Při 60 FPS připadá na snímek 16,67 ms. Sloupec P95 uvádí 95. percentil délky lokálního zpracování. P99 a maximum popisují interval mezi dvěma dokončenými snímky. VRAM je nejvyšší zaznamenaný vzorek v procesu se současným kodérem i dekodérem.

## Stejná zátěž před úpravou a po ní

| Verze a běh | Barvy | Snímky | FPS | P95 (ms) | P99 (ms) | Max. mezera (ms) | Nad 25 ms | VRAM (MiB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0.92.0 běžný | SDR | 600 | 60,00 | 11,90 | 18,71 | 54,08 | 1 | 761 |
| 0.92.0 běžný | HDR | 597 | 59,70 | 10,57 | 17,84 | 62,01 | 3 | 1538 |
| 0.93.0 běžný | SDR | 600 | 60,00 | 11,95 | 18,49 | 27,47 | 1 | 1206 |
| 0.93.0 běžný | HDR | 600 | 60,00 | 10,92 | 18,44 | 38,71 | 3 | 2401 |
| 0.92.0 zátěž | SDR | 600 | 60,00 | 11,74 | 18,78 | 50,60 | 2 | 789 |
| 0.92.0 zátěž | HDR | 597 | 59,70 | 10,49 | 17,99 | 62,89 | 3 | 1613 |
| 0.93.0 zátěž 1 | SDR | 600 | 60,00 | 10,44 | 18,52 | 22,43 | 0 | 1234 |
| 0.93.0 zátěž 1 | HDR | 600 | 60,00 | 10,50 | 18,31 | 36,74 | 3 | 2475 |
| 0.93.0 zátěž 2 | SDR | 600 | 60,00 | 10,19 | 18,41 | 25,59 | 2 | 1234 |
| 0.93.0 zátěž 2 | HDR | 600 | 60,00 | 10,46 | 17,72 | 36,37 | 3 | 2501 |
| 0.93.0 zátěž 3 | SDR | 600 | 60,00 | 11,57 | 18,93 | 25,60 | 2 | 1234 |
| 0.93.0 zátěž 3 | HDR | 600 | 60,00 | 10,38 | 17,84 | 36,97 | 3 | 2501 |

## Vedlejší scénáře ve verzi 0.93.0

| Scénář | Barvy | Snímky | FPS | P95 (ms) | P99 (ms) | Max. mezera (ms) | Nad 25 ms | VRAM (MiB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| VRAM při souběhu | SDR | 600 | 60,00 | 12,17 | 18,71 | 28,44 | 2 | 1206 |
| VRAM při souběhu | HDR | 585 | 58,50 | 24,77 | 48,31 | 80,61 | 23 | 1538 |
| VRAM samostatně | SDR | 600 | 60,00 | 11,63 | 18,56 | 25,55 | 1 | 1206 |
| VRAM samostatně | HDR | 600 | 60,00 | 10,37 | 17,86 | 36,66 | 2 | 2425 |
| Změny při souběhu | SDR | 544 | 54,40 | 35,31 | 72,02 | 152,98 | 69 | 1206 |
| Změny při souběhu | HDR | 580 | 58,00 | 19,76 | 43,48 | 93,91 | 16 | 2377 |
| Změny samostatně | SDR | 599 | 59,90 | 11,59 | 31,93 | 72,39 | 9 | 1206 |
| Změny samostatně | HDR | 595 | 59,50 | 10,91 | 36,52 | 82,76 | 11 | 2425 |

Simulace tlaku na VRAM předává enkodéru signál nedostatku paměti od 2. do 8. sekundy. Fyzicky videopaměť nezaplňuje. Scénář se změnami kvality střídá datový tok a přechází ze 4K na 1080p a zpět. Oba scénáře proběhly nejdřív souběžně s dalšími testy a sestavováním, poté odděleně.

## Co se změnilo

- Při plynulém přenosu od 1440p a 45 FPS může BitWave před změnou komprese připravit další enkodér. Potřebuje alespoň 2 GiB volné rezervy v rozpočtu GPU. Při změně se ověří skutečně požadovaná úroveň komprese. Nepoužitý připravený enkodér se uvolní nejpozději po přibližně 300 ms od dokončení přípravy. V profilu Úsporný a s volbou **Šetřit videopaměť při sdílení** je tato cesta vypnutá.
- Při souběhu se hrou je vhodné porovnat oba režimy se stejnou scénou a sledovat také výkon hry. Krátkodobě vyšší spotřeba VRAM je cenou za kratší prodlevy při změně komprese.
- Ve skutečné místnosti se při shodě klientů přenáší čas převzetí snímku. Odhad doby do předání uživatelskému rozhraní vychází z relativního posunu hodin. Uváděná nejistota odpovídá polovině doby obousměrného přenosu bez obsluhy požadavku. Zpoždění fyzického displeje ani reproduktorů se takto nezměří.
- Místní test dvou klientů ověřil přenos časové značky až k dekodéru a obnovu po vynechaném snímku. V devadesátisekundovém testu s omezením propustnosti a dvěma diváky se rozlišení vrátilo z 1080p na 4K HDR. Samostatný test ověřil i příjem různých kvalit dvěma diváky.
- Testy v tomto přehledu používají generovaný obraz. Skutečné snímání hry a přenos mezi dvěma počítači přes internet vyžadují [samostatné měření](Video-Trial.md).

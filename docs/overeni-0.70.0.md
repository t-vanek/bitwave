# Ověření BitWave 0.70.0 pro Windows x64

## Změna datového toku

Při kódování ve 4K HDR test přepnul cíl z 45 na 12 a zpět na 45 Mb/s s rozpracovanými snímky. Vznikl jediný hardwarový enkodér a dvě změny za běhu. QP se změnilo z 23 na 32 a pak na 27. Dekodér přijal všech 130 po sobě jdoucích snímků. Klíčové snímky měly čísla 0, 5, 65 a 125. Snímek 5 si test výslovně vyžádal. Cíl udává rozpočet, který řídí průběžnou úpravu QP. Test nevyžaduje, aby jednoduchý obraz vyčerpal celý rozpočet.

Výsledek platí pro zde vyzkoušenou kombinaci GPU a ovladače. Pokud ovladač nepodporuje změnu řízení datového toku za běhu, aplikace po dokončení rozpracovaných snímků obnoví nativní kodér. Zůstane zachované číslování paketů. Tato varianta nebyla změřena na druhém typu GPU.

## Syntetický pohyb v lokálním testu

V **Nastavení → Výkon videa** lze spustit stejný postup. GPU připraví vstup 3840 × 2160, komprimuje jej do AV1 a opět dekóduje na texturu. Každý režim má 2 sekundy zahřátí a 10 sekund měření při cíli 60 FPS a 45 Mb/s. Latence se počítá od začátku přípravy snímku do převzetí dekódované textury.

| Režim | Dekódováno | FPS | Latence P50 / P95 | Interval P99 / max. | Mezery nad 25 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| SDR 8 bitů | 600 | 60,00 | 10,48 / 11,80 ms | 18,61 / 18,83 ms | 0 |
| HDR 10 bitů | 600 | 60,00 | 10,16 / 10,58 ms | 17,68 / 17,94 ms | 0 |

## Přenos testovacího okna mezi dvěma lokálními klienty

Test běžel na jednom počítači s řízeným oknem Windows. Po dvousekundovém zahřátí měřil 30 sekund ve 4K. Následně ověřil přepnutí na 2560 × 1440. Do výsledku vstupuje zachycení okna, převod barev, AV1, přenos mezi klienty a dekódování. Test nezahrnuje dobu vykreslení na fyzickém displeji ani internetové připojení.

| Režim 4K | Zdroj / kódováno / dekódováno | Příjem FPS | Interval P99 / max. při příjmu | Vynecháno odesílání / příjem | Lokální paměť procesu na konci měření |
| --- | ---: | ---: | ---: | ---: | ---: |
| SDR | 1 799 / 1 799 / 1 799 | 59,97 | 17,83 / 38,37 ms | 0 / 0 | 614 MiB |
| HDR | 1 799 / 1 799 / 1 799 | 59,97 | 17,68 / 33,01 ms | 0 / 0 | 1 065 MiB |

V každém běhu zachytily časové značky Windows jednu prodlevu přibližně 33,33 ms. V SDR byly na příjmu dvě prodlevy nad 25 ms, v HDR jedna. Telemetrie v obou případech vykázala nula blokujících čekání CPU na GPU a nula plných GPU front. Přesných 60 FPS v každé sekundě proto nelze slíbit. Test kontroloval funkčnost a zaznamenával prodlevy. Volba pro vynucení přísné hranice 60 FPS v aplikaci byla vypnutá.

Rozpočet DXGI činil 23 748 MiB. Hodnoty v tabulce zahrnují oba klienty v jednom procesu. Jde o jednotlivé odečty, ze kterých nelze určit procento úspory. Limit 90 % při běhu nenastal. Přechody mezi 90 % a 80 %, odložené zmenšování bufferů a návrat z omezeného režimu ověřují testy na modelových datech. Běh neověřuje výkon při souběžné náročné 3D hře.

## Kontroly vydání

- Běžné testy Rustu prošly pro klienta (366) i aktualizační engine (15). Test nastavení po změně rozložení nově vybírá záložky podle zobrazených názvů a ověřuje i uložení režimu GPU.
- Samostatně prošlo osm hardwarových testů AV1 a dvě varianty testu 4K s přepnutím na 1440p. Další test ověřil náhledy, přenos okna 1080p s jeho zvukem a změnu na 24 FPS.
- Prošly nativní testy parseru a správy paměti, kontrola formátování Rustu, Clippy se zákazem varování a kontrola mezer v rozdílu Git.
- Na izolovaném profilu prošly čtyři kontroly vydání včetně podpisů, instalace přes 0.69.0 a opravy, místního P2P přenosu a obnovy. Ostatní specializované testy mimo rozsah videa a vydání nebyly součástí tohoto běhu.
- Balíček BitWave.bwupdate používá místní hybridní podpis BUE2. Instalační soubor nemá podpis Windows Authenticode. Soubory zůstaly lokálně.

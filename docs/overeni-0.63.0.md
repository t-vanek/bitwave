# BitWave 0.63.0 – plynulost 4K HDR

## Měření přenosu

Dva místní klienti na jednom počítači s AMD Radeon RX 7900 XTX přenášeli animované okno 3840 × 2160 přes AV1 HDR PQ, 10 bitů, s cílem 60 FPS a nastaveným tokem 45 Mb/s. Měření začalo po dvou sekundách zahřátí a trvalo 30 sekund. Potom se přenos přepnul na 2560 × 1440 při 22 Mb/s. Test snímal pouze vlastní okno s ověřeným PID. V okně se pohyboval světlý text na tmavém pozadí.

`WGC` znamená počet snímků od Windows Graphics Capture. Sloupce **Nové** a **Opakované** rozlišují, zda enkodér převzal nový snímek z WGC, nebo znovu použil uloženou texturu. Test nesrovnává jednotlivé pixely sousedních snímků. **Předáno** udává počet snímků předaných rozhraní příjemce po dekódování. Minimum a maximum FPS vycházejí z přesných sekundových intervalů. P99 je rozestup, pod kterým leží alespoň 99 % měřených mezer mezi předáními. Měření neobsahuje skutečný čas zobrazení na panelu.

| Běh 4K HDR | WGC | Nové | Opakované | Předáno | FPS za sekundu | P99 | Max. mezera | Nad 25 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Původní časování s diagnostikou | 1 798 | 1 789 | 9 | 1 798 | 59–60 | 17,963 ms | 33,783 ms | 8 |
| Nové časování, běžný test 1 | 1 800 | 1 800 | 0 | 1 800 | 60 | 17,803 ms | 18,100 ms | 0 |
| Nové časování, běžný test 2 | 1 798 | 1 798 | 0 | 1 798 | 59–61 | 17,731 ms | 33,709 ms | 2 |
| Přísný test 1 | 1 800 | 1 800 | 0 | 1 800 | 60 | 17,732 ms | 18,100 ms | 0 |
| Přísný test 2 | 1 800 | 1 800 | 0 | 1 800 | 60 | 17,608 ms | 18,221 ms | 0 |
| Přísný test 3 | 1 800 | 1 800 | 0 | 1 800 | 60 | 17,617 ms | 18,213 ms | 0 |

U běžného testu se stejným počtem 1 798 vstupů se podařilo předat enkodéru všech 1 798 nových snímků. Původní verze při tomto měření devětkrát opakovala snímek. P99 mezi novými vstupy enkodéru klesl z 22,284 na 17,351 ms. U příjemce klesl počet mezer nad 25 ms z osmi na dvě. Dvě takto dlouhé mezery byly už na vstupu z Windows. Běhy nejsou přehráním identického záznamu. Jednotlivé snímky mohou přecházet mezi sekundami.

První běžný test proběhl před závěrečnou úpravou hlášení chyby při selhání synchronizace GPU. Druhý běžný test a všechny přísné běhy používaly výsledný modul.

V dřívější zprávě 0.62.1 byl průměr 59,23 FPS s minimem 54 FPS. Při novém spuštění původní verze se propad na 54 FPS neopakoval. Původní test bez rozšířené diagnostiky dokonce spočítal 60 dekódovaných snímků v každé sekundě. Výsledek proto nedokládá odstranění všech možných příčin propadů.

## Co ovlivňuje výsledek

- Běžné měření zachovává původní animaci s uspáním vlákna na 4 ms. V běhu se dvěma chybějícími vstupy bylo v celém běhu testovacího okna 336 aktualizací s intervalem nad 16,67 ms a nejdelší interval byl 26,62 ms. Počítadlo okna zahrnuje i zahřívání a změnu rozlišení.
- Přísný režim používá pouze v testovacím okně místní přesný časovač. Cílem je dostatek změn pro každé obnovení obrazu. Vlastní přenos BitWave používá v obou režimech stejný kód. Test selže při opakovaném vstupu, méně než 1 799 nových či předaných snímcích, minimu pod 59 FPS, P99 nad 20 ms nebo mezeře nad 25 ms.
- V přísných bězích prošlo 5 400 nových snímků za 3 × 30 sekund, žádná prodleva nepřesáhla 25 ms. Po přepnutí do 1440p HDR bylo v každém běhu předáno 180 snímků za tři sekundy. Počítadlo blokujícího čekání CPU na GPU bylo v měřených úsecích nulové.
- Při pokusu se dvěma vstupními texturami dodalo WGC jen 1 791 snímků. Přínos se neprokázal, takže při 4K nezabíráme dalších 63,3 MiB pro druhou texturu FP16.
- Testované prostředí mělo na hlavním monitoru HDR vypnuté. Samostatná diagnostika se skrytým oknem ověřila 10bitový AV1, obraz scRGB, náhled SDR a šest opakovaných překreslení bez další kopie na GPU. Přenos po internetu, jiné GPU, fyzický HDR panel a souběh s náročnou hrou vyžadují samostatné měření.

## Změny

1. Nový snímek lze při malém předstihu zpracovat až dvě milisekundy před plánovaným termínem. Pevný časový plán brání postupnému zrychlování. Po delší pauze se staré snímky nedohánějí.
2. Enkodér započítává podané snímky včetně těch, které GPU ještě nedokončilo. Žádost o opravu přetrvá při vytížení GPU. Nehybná plocha se pravidelně obnovuje, pohybující se plocha dává přednost čerstvému snímku.
3. Převodník DX12 synchronizuje jen skutečné čtenáře sdílené textury. Při selhání synchronizace nevrátí neplatný náhled. HDR okno při překreslení kontroluje pořadové číslo posledního úspěšně zobrazeného snímku a při obsazeném výstupu naplánuje nový pokus.
4. Podrobný záznam časů běží jen v testovacím sestavení. Nezapisuje obsah sdíleného obrazu.

## Další kontroly

- Prošlo 243 běžných testů. Z 24 samostatně spouštěných testů se toto ověření zaměřilo na sedm hardwarových testů AV1, dvě zkoušky živého okna a tři kontroly vydání. Opakování stejného testu se do počtu nezapočítávají.
- Test `hardware_av1_keyframe_cadence` podal GPU 130 snímků 4K HDR. Po vynucení obnovy u snímku číslo 5 byly při číslování od nuly klíčové snímky 0, 5, 65 a 125. Ověření zahrnulo i skutečné příznaky v přenášených paketech.
- Ve 4K SDR bylo předáno 1 798 snímků za 30 sekund, tedy 59,93 FPS. Po změně na 1440p bylo předáno 179 snímků za tři sekundy. V obou případech odpovídal počet předaných snímků počtu vstupů z Windows.
- Test 1080p dosáhl 60 FPS a po změně nastavení 24 FPS. Ověřil též dva náhledy 640 × 360, 1 984 paketů tichého stereofonního zvuku aplikace a přeposílání dalším dvěma účastníkům.
- Prošel nativní test parseru AV1, formátování Rustu a Clippy s varováními jako chybami.
- Ověřil jsem podpis a přípravu aktualizace z 0.62.1 do 0.63.0 v izolované instalaci, shodu s přenosným balíčkem, místní přenos aktualizace mezi dvěma klienty a obnovu zálohy. Soubor BitWave.bwupdate má podpis vydavatele aplikace. Instalátor nemá podpis Authenticode.

## Opakování měření

Po sestavení nativního modulu podle README spusť z kořene projektu v PowerShellu 7.2 nebo novějším následující příkazy jednotlivě. Každý dočasně otevře vlastní okno.

```powershell
./tools/Video-Fixture.ps1 -Hdr
./tools/Video-Fixture.ps1 -Hdr -Strict60
./tools/Video-Fixture.ps1 -Uhd
./tools/Video-Fixture.ps1
```

# BitWave 0.77.0 pro Windows x64

## Stahování z přehledu místnosti

Testy využily dočasné profily a místní spojení QUIC mezi více klienty na jednom počítači. Testy egui simulovaly kliknutí a předaly cestu k souboru bez otevření nativního dialogu Windows.

| Scénář | Ověřený výsledek |
| --- | --- |
| Starší nabídka | Test odebral zprávu z aktuálně vykreslovaného chatu, otevřel přehled a zrušil první výběr umístění. Druhý pokus zahájil přenos. |
| Přehled a chat | U souboru o velikosti 2 MiB test pozastavil přenos v polovině, zavřel přehled a pokračoval z chatu. Po návratu do přehledu se ukázalo 100 %. Uložený soubor se shodoval s originálem. Přepnutí na Moje a následné ukončení nabídky zachovalo rozepsanou zprávu. |
| Velikost ovládání | Kliknutí na pauzu a pokračování fungovalo v liště chatu široké 320 a 548 bodů a v přehledu širokém 744 bodů. |
| Výpočet rychlosti | Při simulaci 90 GiB uložených dat a 4 MiB nových dat za 1,25 sekundy vyšla rychlost 3,2 MiB/s. Pro zbývajících 240 MiB byl odhad 1 minuta a 15 sekund. Po obnovení se měření spustilo znovu. Po pěti sekundách bez nových bloků se odhad skryl. |
| Změna zdrojů | Příjemce pozastavil stahování po dvou blocích. Později se připojený člen stal dalším zdrojem. Po odchodu autora příjemce dokončil přenos z této kopie, i když její první blok už neodpovídal originálu. Výsledek se shodoval se všemi původními bajty. |
| Přerušení během pauzy | Zrušení uživatelem, odvolání nabídky autorem, vypršení platnosti i ukončení síťového běhu místnosti zastavily úlohu bez dalšího kliknutí. Nedokončený soubor se neobjevil pod cílovým názvem. |

## Kontroly vydání

- Prošlo 448 běžných testů klienta a 15 testů aktualizačního enginu. Žádný neselhal.
- Samostatně prošel přepínač automatického sdílení bloků a čtyři testy vydání. Ověřily podpis, přechod z 0.76.0 a opravu instalace, předání aktualizace a obnovu historie.
- Čtyři scénáře zahrnující ovládání v egui, změnu zdroje, zrušení a odvolání nabídky i ukončení místnosti prošly desetkrát za sebou.
- Kontroly formátování, Clippy pro všechny cíle a sestavení vydání prošly. Obsah přenosného ZIPu odpovídá aktualizaci. Aktualizaci ověřil BitWave Update Engine. Instalátor nemá podpis Authenticode.

## Rozsah ověření

Pauza uchová přenos po dobu stávající relace. Po restartu nebo přerušení zvol stejnou nabídku, složku a jméno souboru, aby BitWave zkontroloval a použil rozpracovaná data. Pokud máš zapnuté automatické sdílení bloků, pauza stahování ho nevypíná.

Zbývajících 37 volitelných testů se v této verzi nespouštělo. Testování nezahrnovalo dlouhý přenos 20 GiB ani měření rychlosti přes internet mezi dvěma fyzickými počítači.

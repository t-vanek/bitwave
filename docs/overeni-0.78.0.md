# BitWave 0.78.0 pro Windows x64

## Souběžné přenosy a obnovení fronty

Testy využily dočasné profily a klienty připojené místně přes QUIC. Ovládání v egui ověřila simulovaná kliknutí bez nativního dialogu pro výběr cílového souboru.

| Scénář | Ověřený výsledek |
| --- | --- |
| Tři stahování a čtvrtá položka | První tři soubory se začaly stahovat souběžně. Pauza prvního uvolnila místo čtvrtému. Po zrušení druhého a dokončení třetího zůstaly v uložené frontě první a čtvrtý. |
| Opětovné načtení fronty | Čtvrtá položka se dokončila automaticky, první až po ručním obnovení. Autor už nemohl poskytnout správný první blok. Obě výsledné kopie se přesto shodovaly s původními daty díky ověřeným blokům na disku. |
| Ukončení procesu | První proces přijal 1 MiB a skončil bez úklidu otevřených souborů. Druhý proces ve stejném dočasném profilu přečetl šifrovanou frontu, obnovil cestu a ověřil první blok. Test použil stálé testovací identifikátory místnosti a vlastníka. |
| Nedostupný zdroj | Po odchodu autora byla dostupná pouze dočasně zamčená replika. Po jejím odemčení klient přenos dokončil bez kliknutí. |
| Výpadek připojení | Test při rozpracovaném přenosu přepnul frontu do režimu offline a pak zpět. Přenos navázal a vytvořil shodný soubor. |
| Střídání požadavků | Tři soubory po 12 MiB a 13 bajtech se stahovaly od stejného odesílatele. Všechny prošly při střídání požadavků po blocích. |
| Přehled a soukromé zprávy | Test egui otevřel frontu a pozastavil stahování. Po zavření přehledu pokračoval z chatu. Dvě souběžná soukromá stahování zachovala rozepsaný popisek i připravenou přílohu. |
| Ochrana dat | Testy ověřily odmítnutí duplicitní nabídky a stejné cílové cesty, zachování existujícího cíle, oddělení front podle identity a místnosti, rozpoznání poškozeného záznamu a zachování předchozího zápisu při selhání výměny souboru. |

## Kontroly vydání

- Běžnou sadu tvořilo 459 testů klienta a 15 testů aktualizačního enginu. Žádný neselhal.
- Šest scénářů souběhu, obnovení a obsluhy fronty prošlo desetkrát za sebou. Samostatně prošel přepínač automatického sdílení bloků.
- Kontroly formátování a Clippy pro všechny cíle prošly. U místního vydání prošla kontrola podpisu, přechod z 0.77.0, oprava instalace, předání aktualizace a obnova historie. Kontrolní součty jsou v souboru SHA256SUMS.txt.
- Aktualizaci ověřil BitWave Update Engine. Instalátor nemá podpis Authenticode.

## Rozsah ověření

Zbývajících 37 volitelných testů se nespouštělo. Testování nezahrnovalo dlouhý přenos 20 GiB ani skutečné přerušení internetového spojení mezi dvěma fyzickými počítači. Obnovení fronty a dokončení P2P přenosu ověřily samostatné scénáře. Automatické načtení po restartu vyžaduje uloženou místnost nebo soukromý chat a přenos založený od verze 0.78.0.

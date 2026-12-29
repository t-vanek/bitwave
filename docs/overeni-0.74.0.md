# BitWave 0.74.0 pro Windows x64

## Platnost souborů

Testy přenosů použily několik klientů s různými identitami na jednom počítači. Komunikovali po místních spojeních QUIC. Testovací profily byly oddělené od osobního profilu.

| Scénář | Výsledek |
| --- | --- |
| Výchozí volba | Nabídka platí 24 hodin od dokončení výpočtu otisků. Úprava popisku i stažení historie zachovaly původní konec platnosti. |
| Vypršení při stahování | Po odchodu autora začal třetí klient stahovat od druhého. Po prvním bloku test vyčkal na konec čtyřsekundové testovací nabídky. Přenos se nedokončil, opakovaný pokus byl odmítnut a už uložená kopie zůstala zachována. |
| Přesun před dokončením | Test přesunul originál po přijetí posledního bloku, ještě před zveřejněním souboru pod zvoleným názvem. Bez závěrečného potvrzení od autora se soubor nedokončil. Po zjištěném přesunu neobnovilo nabídku ani vrácení originálu na stejné místo. |
| Autor offline | V režimu „Do přesunutí“ další člen neposkytl soubor ani s úplnou kopií. V časovém režimu mohla kopie sloužit ostatním do konce platnosti. |
| Náhrada originálu | Jiný soubor se shodným obsahem na původní cestě kontrolou neprošel. |
| Starší nabídky | Test formátu ověřil původní zápis i oba nové režimy. Starým nabídkám se zpětně nepřiřazuje časový limit. |

Při prvním souběžném běhu se projevila chyba v testu přesunu. Test čekal na dva celé bloky po 1 MiB, přestože druhý měl jen 7 bajtů. Pozastavení se nyní nastavuje před předáním úlohy a zohledňuje skutečnou délku posledního bloku. Po opravě prošlo deset samostatných opakování i celá běžná sada.

## Rozsah kontrol

- Prošlo 429 běžných testů klienta a 15 testů aktualizačního enginu. Samostatně prošel přepínač automatického sdílení.
- Ověření balíčků zahrnovalo podpis, aktualizaci z 0.73.0, opravu instalace, přenos aktualizace mezi klienty a obnovu historie. Kontrola formátu a Clippy pro všechny cíle prošly bez varování.
- Při tomto ověření neproběhl nový přenos 20 GiB ani test mezi fyzickými počítači přes internet. Výsledky předchozího zátěžového testu jsou v [ověření verze 0.73.0](overeni-0.73.0.md).
- Čas závisí na systémových hodinách účastníků. Aplikace kontroluje původní soubor při požadavcích na přenos včetně závěrečného potvrzení. Přesun a návrat téhož souboru mezi kontrolami může uniknout pozornosti. Ukončení nabídky nemaže data uložená u příjemce.

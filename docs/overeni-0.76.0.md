# BitWave 0.76.0 pro Windows x64

## Přehled souborů místnosti

Testy použily dočasné profily a několik identit na jednom počítači. Přenosy mezi klienty probíhaly přes místní spojení QUIC.

| Scénář | Ověřený výsledek |
| --- | --- |
| Starší nabídky | Po načtení archivu z disku přehled našel soubory mimo právě načtenou část chatu. Stránkování rozlišilo různé nabídky se stejným názvem i časem. |
| Platnost | Odpočet vychází z podepsaného času konce platnosti. Samostatně se zobrazují starší nabídky bez limitu, nabídky do přesunutí a vypršené nabídky. |
| Dostupnost | V místnosti se třemi účastníky měl zpočátku celý soubor jen autor. Později byl vedle dvou úplných zdrojů dostupný i třetí s ověřeným prvním blokem. |
| Po odpojení autora | Zůstala jedna celá a jedna částečná kopie. Po přesunu poslední úplné kopie se započítal už jen částečný zdroj. |
| Omezení | V režimu „Do přesunutí“ se kopie u příjemce nezapočítala. Samostatný test přepínače sdílení ověřil, že po vypnutí přestaly být dostupné přijaté kopie. |
| Ukončení | Test v egui otevřel přehled, přešel na „Moje“, zrušil první potvrzení a poté ukončil vlastní nabídku mimo aktuální okno chatu. Rozepsaná zpráva a původní soubor zůstaly zachované. |
| Synchronizace | Zrušená nabídka zmizela i po přenosu historie bez autora. Záznam o ukončení v Merkle DAG zabránil zobrazení staré nabídky ještě před doručením nové podoby zprávy. |

## Kontroly vydání

- Běžná sada zahrnovala 441 testů klienta a 15 testů aktualizačního enginu. Samostatně prošel přepínač automatického sdílení.
- Ověření počtu kopií, režimu „Do přesunutí“ a ovládání přes přehled prošlo v deseti opakováních.
- Kontroly formátu a Clippy pro všechny cíle prošly bez chyb. U balíčků proběhlo ověření podpisu, přechodu z verze 0.75.0, opravy instalace, předání aktualizace a obnovy historie.

## Co počty znamenají

Přehled obsahuje podepsané nabídky z historie, kterou má tento klient k dispozici. Otevření přehledu nevyžaduje stahování samotných souborů. BitWave ověřuje dostupnost viditelných nabídek přibližně po 15 sekundách. Počet zahrnuje i vlastní zařízení, pokud právě poskytuje data. Při chybějících odpovědích jde o dolní mez. Úplná kopie značí, že zdroj ohlásil všechny bloky. Jejich obsah se ověřuje až při přenosu.

Testy neověřovaly rychlost přes internet ani mezi různými fyzickými počítači. Pro tuto verzi se neopakoval dlouhý přenos 20 GiB.
